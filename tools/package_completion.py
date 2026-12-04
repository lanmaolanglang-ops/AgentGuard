"""Package a committed, clean P1-A candidate and its exact passing evidence.

No build, installation, service, process, publication, or source mutation occurs.
Use --check for read-only validation; omit it with --output to create a package.
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
GUIDE = "docs/p1-a/completion/START-AND-STOP-ZH.md"
REQUIRED_GATES = {
    "ancestry-s1", "ancestry-i04", "workspace-metadata", "workspace-and-first-batch", "workspace-evidence",
    "sqlite-crate-directory-entry", "six-domains", "frozen-vectors", "c2-adapter-tests", "c2-probe",
    "c2-format", "c2-clippy", "observe-tests", "core-processes", "observe-gui",
    "ui-install", "ui-metadata", "ui-test", "ui-build", "tauri-fmt",
    "tauri-clippy", "tauri-build", "tauri-test", "product-gui",
    "original-s1-d-g0-wrappers", "clean-reproduction", "packaging-tests",
}
REPRODUCTION_GATES = REQUIRED_GATES - {"original-s1-d-g0-wrappers", "clean-reproduction"}
PROCESS_CHECKS = {
    "normal", "control-connection-contention", "denied-and-stale", "protocol", "forged-preparation", "prepare-before-spawn",
    "heartbeat-timeout", "preparation-closure-failure", "approval-ledger-failure",
    "broker-after-reserve", "broker-before-launch", "consume-response-lost", "consume-take-lost",
    "observer-missing", "forged-worker-success", "worker-failure", "duplicate-launch",
    "expired-before-launch", "cancel", "cancel-ack-only", "crash-pending", "crash-running",
    "restart-broker", "restart-worker", "audit-before-approve", "audit-after-reserve", "pending-expiry",
}
NATIVE_CHECKS = {
    "native_windows_uia_identity", "native_least_privilege_capabilities", "actual_core_start_via_uia",
    "untrusted_cli_parent_rejected", "seven_real_agents_l0", "native_approval_default_reject_focus",
    "actual_core_deny_before_launch", "actual_single_use_approval_and_observed_execution",
    "native_floating_window", "approval_window_reopens_after_close", "actual_i08_readonly_replay",
    "actual_redacted_page_export", "actual_core_retention_settings", "actual_disconnect_disables_permission",
    "actual_restart_no_authorization_restoration", "historical_replay_explicit_mac_boundary",
    "ui_close_preserves_core_and_reopen_reconnects",
    "actual_core_audit_canary_redacted_end_to_end",
}
AUTHORITY_TABLES = {"grants", "s_grants", "s_approval_claims", "s_reservations", "s_launch_once",
                    "execution", "s_execution_facts", "p1a_preparations", "p1a_results"}
PRINCIPAL_FIELDS = {name + "_matches" for name in (
    "sid", "logon_sid", "authentication_luid", "integrity_sid", "restricted", "restricting_sids",
    "deny_only_sids", "token_groups", "token_privileges", "token_has_restrictions", "token_elevation",
    "token_app_container", "token_mandatory_policy")}
FORBIDDEN_PARTS = {".git", ".work", ".venv", "node_modules", "target", "__pycache__",
                   "sessions", "session", "captures", "capture", "raw", "raw-logs", "credentials"}
FORBIDDEN_SUFFIXES = {".db", ".sqlite", ".sqlite3", ".pem", ".key", ".pfx", ".p12",
                      ".pyc", ".dmp", ".etl"}
MAX_MEMBER = 256 * 1024 * 1024
MAX_ARCHIVE = 2 * 1024 * 1024 * 1024


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def sha(path):
    value = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            value.update(block)
    return value.hexdigest()


def git(*args, root=ROOT):
    return subprocess.check_output(["git", *args], cwd=root)


def checked_file(path):
    require(path.is_file() and not path.is_symlink(), f"not a regular file: {path}")
    for current in (path, *path.parents):
        info = current.lstat()
        require(not stat.S_ISLNK(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400,
                f"reparse/link path is not package input: {path}")
    return path.resolve()


def safe_name(name):
    require(name and "\\" not in name and "\x00" not in name and ":" not in name,
            "unsafe archive name")
    path = PurePosixPath(name)
    require(not path.is_absolute() and all(p not in ("", ".", "..") for p in path.parts)
            and name == path.as_posix(), f"unsafe archive name: {name}")
    devices = {"CON", "PRN", "AUX", "NUL", *[f"COM{i}" for i in range(1, 10)], *[f"LPT{i}" for i in range(1, 10)]}
    require(all(part == part.rstrip(". ") and part.split(".", 1)[0].upper() not in devices
                and not any(ord(char) < 32 or char in '<>"|?*' for char in part) for part in path.parts),
            f"unsafe Windows archive name: {name}")
    return path


def private_name(name):
    path = safe_name(name)
    lower = [part.lower() for part in path.parts]
    return (any(part in FORBIDDEN_PARTS for part in lower)
            or path.suffix.lower() in FORBIDDEN_SUFFIXES
            or any(part.endswith((".sqlite3-wal", ".sqlite3-shm", ".db-wal", ".db-shm")) for part in lower)
            or path.name.lower() in {"core.json", "session.json", "s-fence", "writer.lock", ".env",
                                    "keys.json", "key-material.json", "credentials.json", "auth.json", "token.json"})


def archive_index(archive):
    entries = {}
    folded = set()
    total = 0
    for entry in archive.infolist():
        if entry.is_dir():
            safe_name(entry.filename.rstrip("/"))
            continue
        name = entry.filename
        safe_name(name)
        require(name.casefold() not in folded, f"duplicate archive name: {name}")
        require(not stat.S_ISLNK(entry.external_attr >> 16), f"symlink archive entry: {name}")
        require(not entry.flag_bits & 1, f"encrypted archive entry: {name}")
        require(0 <= entry.file_size <= MAX_MEMBER, f"oversize archive entry: {name}")
        total += entry.file_size
        require(total <= MAX_ARCHIVE, "archive exceeds package inspection budget")
        entries[name] = entry
        folded.add(name.casefold())
    return entries


def checked_manifest(archive, entries):
    require("SHA256SUMS" in entries, "verification archive has no SHA256SUMS")
    text = archive.read("SHA256SUMS").decode("utf-8")
    manifest = {}
    for line in text.splitlines():
        require(re.fullmatch(r"[0-9a-f]{64}  .+", line), "invalid SHA256SUMS line")
        expected, name = line.split("  ", 1)
        safe_name(name)
        require(name not in manifest, "duplicate SHA256SUMS member")
        manifest[name] = expected
    require(set(manifest) == set(entries) - {"SHA256SUMS"}, "verification manifest is not exhaustive")
    for name, expected in manifest.items():
        require(digest(archive.read(name)) == expected, f"verification member changed: {name}")
    return manifest


def validate_summary(summary, head, *, reproduction=False):
    require(summary.get("result") == "PASS" and summary.get("dirty") is False,
            "only clean, final PASS evidence is eligible")
    require(summary.get("head") == head, "verification HEAD differs from candidate HEAD")
    gates = summary.get("gates", {})
    required = REPRODUCTION_GATES if reproduction else REQUIRED_GATES
    require(required <= set(gates), "a required unified acceptance gate is absent")
    require(all(value.get("result") == "PASS" for value in gates.values()), "an acceptance gate did not pass")
    if reproduction:
        return
    require(isinstance(summary.get("historical_wrappers"), dict)
            and summary["historical_wrappers"].get("result") == "PASS",
            "final packaging requires passing original historical wrappers")
    require(isinstance(summary.get("clean_room"), dict)
            and summary["clean_room"].get("result") == "PASS"
            and summary["clean_room"].get("head") == head,
            "final packaging requires clean-room reproduction of the same HEAD")


def json_member(archive, name):
    return json.loads(archive.read(name).decode("utf-8-sig"))


def validate_clean_reproduction(archive, head):
    require("clean-reproduction.zip" in archive.namelist(), "clean-room reproduction archive is absent")
    with ZipFile(io.BytesIO(archive.read("clean-reproduction.zip"))) as clean:
        entries = archive_index(clean)
        checked_manifest(clean, entries)
        validate_summary(json_member(clean, "summary.json"), head, reproduction=True)


def complete_checks(values, expected, message):
    require(isinstance(values, list) and all(isinstance(value, str) for value in values)
            and len(values) == len(expected) and set(values) == expected, message)


def validate_native_parent_boundaries(archive, native, core_sha, ui_sha):
    def load(name):
        require("product-gui/" + name in archive.namelist(), "native parent boundary evidence is absent: " + name)
        value = json_member(archive, "product-gui/" + name)
        require(isinstance(value, dict), "native parent boundary evidence is not an object")
        return value

    def parsed(text):
        try:
            return json.loads(text)
        except (TypeError, ValueError) as cause:
            raise RuntimeError("native parent boundary process output is not JSON") from cause

    def no_authority(counts):
        return (isinstance(counts, dict) and set(counts) == AUTHORITY_TABLES
                and all(type(value) is int and value == 0 for value in counts.values()))

    def valid_epoch(value):
        return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", value)

    def attempt_valid(attempt):
        return (isinstance(attempt, dict) and attempt.get("request") == {"op": "status"}
                and type(attempt.get("status")) is int and "error" in attempt and attempt["error"] is None
                and "signal" in attempt and attempt["signal"] is None
                and isinstance(attempt.get("stdout"), str) and isinstance(attempt.get("stderr"), str)
                and type(attempt.get("elapsed_ms")) is int and attempt["elapsed_ms"] >= 0)

    def exact_denial(reply):
        return (isinstance(reply, dict) and reply.get("ok") is False
                and "result" in reply and reply["result"] is None
                and isinstance(reply.get("error"), dict) and reply["error"].get("code") == "ui_image_mismatch")

    parent = load("native-parent-predicate.json")
    direct = load("native-direct-boundary.json")
    attempt = load("native-untrusted-parent-attempt.json")
    require(parent.get("result") == "PASS" and parent.get("scope") == "independent_ui_parent_predicate_fixture"
            and parent.get("core_sha256") == core_sha and parent.get("ui_sha256") == ui_sha
            and isinstance(parent.get("session"), str) and bool(parent["session"])
            and isinstance(native.get("session"), str) and bool(native["session"])
            and os.path.normcase(os.path.abspath(parent["session"])) != os.path.normcase(os.path.abspath(native["session"])),
            "independent parent predicate does not bind distinct session and actual binaries")
    manifest = parent.get("manifest", {})
    require(isinstance(manifest, dict) and manifest.get("control_mode") == "ui_bridge"
            and manifest.get("ui_image_sha256") == ui_sha
            and type(manifest.get("pid")) is int and manifest["pid"] > 0
            and valid_epoch(manifest.get("core_epoch")),
            "independent parent predicate manifest is invalid")
    predicate_attempt = parent.get("attempt")
    require(attempt_valid(predicate_attempt) and predicate_attempt["status"] == 0,
            "independent parent predicate requires an actual exit-0 denial")
    reply = parsed(predicate_attempt["stdout"])
    require(exact_denial(reply) and parent.get("reply") == reply
            and load("native-untrusted-parent.json") == reply,
            "independent parent predicate must return exact ui_image_mismatch")
    cleanup = parent.get("cleanup", {})
    require(parent.get("authenticated_core_client_principal") is True
            and no_authority(parent.get("authority_table_counts_before"))
            and no_authority(parent.get("authority_table_counts_after"))
            and isinstance(cleanup, dict) and cleanup.get("owned_process_stopped") is True
            and cleanup.get("forced") is True and type(cleanup.get("exit_code")) is int,
            "independent parent predicate authority or owned cleanup is incomplete")
    require(direct.get("scope") == "actual_ui_session_direct_node_client"
            and direct.get("counts_as_parent_predicate_pass") is False and attempt_valid(attempt),
            "actual UI direct boundary scope or process attempt is invalid")
    for phase in ("before", "after"):
        status = direct.get(phase, {})
        require(isinstance(status, dict) and type(status.get("pid")) is int and status["pid"] > 0
                and valid_epoch(status.get("core_epoch"))
                and status.get("control_mode") == "ui_bridge"
                and all(type(status.get(key)) is int and status[key] == expected for key, expected in
                        (("pending_count", 0), ("execution_count", 0), ("real_agents_l0", 7), ("false_capability_flags", 35)))
                and status.get("status_cache_invalidated_by_readonly_history") is True
                and no_authority(status.get("authority_table_counts")),
                "actual UI direct boundary changed authority or lacks fresh status")
    require(direct["before"]["pid"] == direct["after"]["pid"] != manifest["pid"]
            and direct["before"]["core_epoch"] == direct["after"]["core_epoch"] != manifest["core_epoch"],
            "native parent boundaries reuse a Core or direct Core identity changed")
    if direct.get("classification") == "ui_parent_predicate_rejected":
        require(attempt["status"] == 0, "direct parent refusal must match actual exit status")
        reply = parsed(attempt["stdout"])
        require(exact_denial(reply) and direct.get("reply") == reply, "direct parent refusal differs from actual stdout")
        return
    require(direct.get("classification") == "token_privilege_attributes_rejected_before_parent_predicate"
            and attempt["status"] == 1 and attempt["stdout"] == "",
            "direct connection failure is not an accepted parent predicate or token-only boundary")
    lines = attempt["stderr"].strip().splitlines()
    require(len(lines) == 3 and lines[0].startswith("server_identity_mismatch:"),
            "direct token boundary must retain the actual three stderr lines")
    identity = parsed(lines[0][len("server_identity_mismatch:"):])
    require(isinstance(identity, dict) and set(identity) == {
                "expected_server_pid_matches", "principal_matches", "image_sha256_matches",
                "principal_fields", "privilege_luid_set_matches"}
            and identity["expected_server_pid_matches"] is True and identity["image_sha256_matches"] is True
            and identity["principal_matches"] is False and identity["privilege_luid_set_matches"] is True
            and isinstance(identity["principal_fields"], dict) and set(identity["principal_fields"]) == PRINCIPAL_FIELDS
            and all(value is (name != "token_privileges_matches") for name, value in identity["principal_fields"].items())
            and direct.get("identity") == identity,
            "direct token boundary must prove only privilege attributes differ")
    transport = re.fullmatch(r"control_connect_failed attempts=([1-9]\d*) last_error=(server_identity|connect) elapsed_ms=(\d+)", lines[1])
    require(transport is not None, "direct token boundary transport stderr is invalid")
    reported = direct.get("transport", {})
    require(isinstance(reported, dict) and type(reported.get("attempts")) is int
            and type(reported.get("elapsed_ms")) is int
            and reported == {"attempts": int(transport[1]), "last_error": transport[2], "elapsed_ms": int(transport[3])}
            and parsed(lines[2]) == {"code": "control_connect", "message": "受控测试未满足条件；已停止新的派发。"}
            and direct.get("error_code") == "control_connect",
            "direct token boundary report differs from actual transport failure")


def validate_audit_canary(archive, native, core_sha):
    report = json_member(archive, "product-gui/native-audit-canary.json")
    require(report.get("result") == "PASS" and report.get("same_session") is True
            and report.get("session") == native.get("session") and bool(native.get("session"))
            and report.get("core_sha256") == core_sha,
            "audit canary evidence does not bind the actual Core and UI session")
    complete_checks(report.get("coverage"), {"command", "arguments", "url", "diagnostic", "tool_result"},
                    "audit canary field coverage is incomplete")
    require(report.get("canary_count") == 5 and report.get("canary_hits") == 0,
            "audit canary scan did not pass")
    for phase in ("live", "post_shutdown", "reopened"):
        scan = report.get(phase, {})
        require(isinstance(scan.get("files_scanned"), int) and scan["files_scanned"] > 0
                and scan.get("canary_hits") == 0, f"audit canary {phase} scan is incomplete")
    require(report["live"].get("wal_present") is True, "live audit WAL was not scanned")
    for surface in ("ui", "export"):
        scan = report.get(surface, {})
        require(scan.get("checked") is True and scan.get("canary_hits") == 0
                and re.fullmatch(r"[0-9a-f]{64}", scan.get("sha256", "")),
                f"audit canary {surface} scan is incomplete")
    ui_bytes = archive.read("product-gui/native-audit-canary-ui.json")
    require(digest(ui_bytes) == report["ui"]["sha256"] and b"AG_I08_E2E_" not in ui_bytes,
            "retained UI evidence differs from the canary-checked page")
    ui_evidence = json.loads(ui_bytes)
    require(isinstance(ui_evidence, dict)
            and ui_evidence.get("format") == "agentguard-synthetic-audit-ui-v1"
            and ui_evidence.get("session") == report["session"] == native["session"]
            and type(report.get("ingest_seq")) is int and report["ingest_seq"] > 0
            and type(ui_evidence.get("ingest_seq")) is int
            and ui_evidence["ingest_seq"] == report["ingest_seq"]
            and report["ui"].get("presented_same_ingest") is True
            and ui_evidence.get("presented_same_ingest") is True
            and ui_evidence.get("verification") == "historical_structure_only"
            and isinstance(ui_evidence.get("text"), str) and bool(ui_evidence["text"]),
            "retained UI evidence does not bind the presented canary record")
    ui_record = ui_evidence.get("record")
    require(isinstance(ui_record, dict)
            and isinstance(ui_record.get("receipt"), dict)
            and type(ui_record["receipt"].get("ingest_seq")) is int
            and ui_record["receipt"]["ingest_seq"] == report["ingest_seq"]
            and ui_record.get("verification") == ui_evidence["verification"]
            and isinstance(ui_record.get("event"), dict)
            and ui_record["event"].get("event_type") == "task.updated"
            and ui_record["event"].get("execution_state") == "unknown"
            and isinstance(ui_record["event"].get("source"), dict)
            and type(report.get("source_sequence")) is int and report["source_sequence"] > 0
            and type(ui_record["event"]["source"].get("sequence")) is int
            and ui_record["event"]["source"]["sequence"] == report["source_sequence"]
            and isinstance(ui_record.get("explanation"), dict)
            and isinstance(ui_record["explanation"].get("verified_facts"), list)
            and isinstance(ui_record["explanation"].get("unknown"), list),
            "retained UI record differs from the committed canary audit event")
    require(report["export"].get("includes_same_ingest") is True
            and report.get("historical_verification") == "historical_structure_only",
            "audit canary replay/export did not retain the actual event and verification boundary")
    exported_bytes = archive.read("product-gui/native-exported-audit-page.json")
    require(b"AG_I08_E2E_" not in exported_bytes, "synthetic secret leaked into retained export")
    export_check = json_member(archive, "product-gui/native-export-verification.json")
    require(digest(exported_bytes) == report["export"]["sha256"] == export_check.get("sha256"),
            "retained redacted export differs from the canary-checked export")
    exported = json.loads(exported_bytes)
    require(exported.get("format") == "agentguard-redacted-audit-page-v1"
            and exported.get("read_only") is True and exported.get("partial_page") is True
            and exported.get("authorization_available") is False
            and isinstance(report.get("ingest_seq"), int) and report["ingest_seq"] > 0
            and any(row.get("ingest_seq") == report["ingest_seq"]
                    and row.get("verification") == "historical_structure_only"
                    and row.get("event", {}).get("event_type") == "task.updated"
                    and row.get("event", {}).get("execution_state") == "unknown"
                    and isinstance(row.get("explanation", {}).get("verified_facts"), list)
                    and isinstance(row.get("explanation", {}).get("unknown"), list)
                    for row in exported.get("entries", [])),
            "retained export omits the actual canary audit record")
    counts = {"grants": 0, "reservations": 0, "launches": 0}
    require(report.get("authority_counts_before") == counts and report.get("authority_counts_after") == counts,
            "audit-only canary created execution authority")


def validate_binaries(archive, manifest, core, ui):
    process = json_member(archive, "core-processes/summary.json")
    require(process.get("status") == "PASS" and isinstance(process.get("checks"), list)
            and all(isinstance(row, dict) for row in process["checks"])
            and all(row.get("status") == "PASS" for row in process["checks"]),
            "actual process verification failed or is absent")
    complete_checks([row.get("id") for row in process["checks"]], PROCESS_CHECKS,
                    "actual process verification does not contain every unique required case")
    require(process.get("real_agents_tested") is False and process.get("os_isolation_verified") is False,
            "package scope differs from reviewed synthetic scope")
    core_sha = sha(core)
    ui_sha = sha(ui)
    require(core_sha == process.get("exe_sha256"), "Core differs from actual process-tested binary")
    require(manifest.get("core-processes/bin/agentguard-core.exe") == core_sha,
            "process-tested Core was not retained in the verified evidence")
    tests = json_member(archive, "product-gui/tests.json")
    native = json_member(archive, "product-gui/native.json")
    require(tests.get("result") == native.get("result") == "PASS" and tests.get("contract_only") is False,
            "actual native GUI evidence is missing")
    complete_checks(native.get("checks"), NATIVE_CHECKS,
                    "actual native GUI verification does not contain every unique required check")
    require(native.get("errors") == [], "native GUI evidence contains errors or omits error status")
    validate_native_parent_boundaries(archive, native, core_sha, ui_sha)
    validate_audit_canary(archive, native, core_sha)
    binaries = json_member(archive, "product-gui/native-binaries.json")
    actual = {}
    for row in binaries:
        name = row["path"].replace("\\", "/").rsplit("/", 1)[-1].lower()
        require(name not in actual, "ambiguous GUI binary identity")
        actual[name] = row["sha256"]
    require(actual.get("agentguard-core.exe") == core_sha, "GUI used a different Core binary")
    require(actual.get("agentguard-desktop.exe") == ui_sha, "UI differs from native-tested binary")
    require(manifest.get("product-gui/bin/agentguard-core.exe") == core_sha
            and manifest.get("product-gui/bin/agentguard-desktop.exe") == ui_sha,
            "native-tested binaries were not retained exactly in the verified evidence")
    return {"agentguard-core.exe": core_sha, "agentguard-desktop.exe": ui_sha}


def validate(args):
    require(os.name == "nt", "the candidate is a Windows package")
    root = ROOT.resolve()
    require(not git("status", "--porcelain", "--untracked-files=all").strip(),
            "commit the candidate and leave the checkout clean before packaging")
    head = git("rev-parse", "HEAD").decode().strip()
    require(re.fullmatch(r"[0-9a-f]{40}", head), "invalid candidate commit")
    evidence = checked_file(args.evidence)
    sidecar = checked_file(evidence.with_suffix(evidence.suffix + ".sha256"))
    require(sidecar.read_text(encoding="utf-8").strip() == f"{sha(evidence)}  {evidence.name}",
            "verification archive SHA256 sidecar mismatch")
    core = checked_file(args.core)
    ui = checked_file(args.ui)
    with ZipFile(evidence) as archive:
        entries = archive_index(archive)
        manifest = checked_manifest(archive, entries)
        summary = json_member(archive, "summary.json")
        validate_summary(summary, head)
        validate_clean_reproduction(archive, head)
        binaries = validate_binaries(archive, manifest, core, ui)
    tracked = set(git("ls-tree", "-r", "--name-only", "-z", head).decode("utf-8").rstrip("\0").split("\0"))
    require({GUIDE, "requirements-ci.lock", "observe/README.md", "observe/launch.py",
             "Cargo.lock", "ui/package-lock.json", "ui/src-tauri/Cargo.lock"} <= tracked,
            "the candidate lacks a committed startup guide, Observe source, or locks")
    for name in tracked:
        require(not private_name(name), f"private/runtime data is tracked: {name}")
        require(not name.lower().endswith((".exe", ".dll")), f"unexpected tracked native executable: {name}")
    return {"head": head, "root": root, "evidence": evidence, "evidence_sha256": sha(evidence),
            "core": core, "ui": ui, "binaries": binaries, "summary": summary, "tracked": tracked}


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def filtered_evidence(source, destination, head, source_sha):
    included = []
    excluded = []
    with ZipFile(source) as original, ZipFile(destination, "x", compression=ZIP_DEFLATED) as result:
        entries = archive_index(original)
        manifest = checked_manifest(original, entries)
        require("PACKAGED-EVIDENCE.json" not in entries, "input is already a filtered evidence package")
        for name in sorted(manifest):
            path = safe_name(name)
            keep = (not private_name(name) and path.suffix.lower() in {".json", ".png", ".md", ".txt"}
                    and path.name != "git-status.txt")
            record = {"path": name, "sha256": manifest[name], "bytes": entries[name].file_size}
            if keep:
                result.writestr(name, original.read(name))
                included.append(record)
            else:
                excluded.append(record)
        provenance = {"head": head, "original_evidence_sha256": source_sha,
                      "scope": "Selected synthetic verification artifacts and screenshots; filtered by path and extension, with included and excluded members recorded below",
                      "included": included, "excluded": excluded}
        provenance_bytes = (json.dumps(provenance, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        result.writestr("PACKAGED-EVIDENCE.json", provenance_bytes)
        lines = [f"{row['sha256']}  {row['path']}\n" for row in included]
        lines.append(f"{digest(provenance_bytes)}  PACKAGED-EVIDENCE.json\n")
        result.writestr("SHA256SUMS", "".join(sorted(lines)))
    return {"included": len(included), "excluded": len(excluded), "sha256": sha(destination)}


def package(args, candidate):
    output = args.output.absolute()
    require(not output.exists(), "output already exists; packages are never overwritten")
    require(output.parent.is_dir(), "output parent must already exist")
    for parent in (output.parent, *output.parent.parents):
        require(not parent.is_symlink() and not getattr(parent.lstat(), "st_file_attributes", 0) & 0x400,
                "output parent is a reparse/link path")
    # Build only in a fresh directory; failed attempts remain clearly unpromoted.
    stage = Path(tempfile.mkdtemp(prefix=f"{output.name}.partial-", dir=output.parent))
    source = stage / "source.zip"
    with source.open("xb") as stream:
        subprocess.run(["git", "archive", "--format=zip", candidate["head"]], cwd=ROOT, stdout=stream, check=True)
    with ZipFile(source) as archive:
        entries = archive_index(archive)
        require(set(entries) == candidate["tracked"], "Git archive differs from committed tree")
        for name in entries:
            require(not private_name(name), "Git archive contains private/runtime data")
        runtime = stage / "runtime"
        runtime.mkdir()
        for source_path, name in ((candidate["core"], "agentguard-core.exe"),
                                  (candidate["ui"], "agentguard-desktop.exe")):
            data = source_path.read_bytes()
            require(digest(data) == candidate["binaries"][name], "binary changed while packaging")
            (runtime / name).write_bytes(data)
        for name in sorted(entries):
            if name.startswith("observe/") and PurePosixPath(name).suffix in {".py", ".md"}:
                target = runtime / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(archive.read(name))
        (runtime / "requirements-ci.lock").write_bytes(archive.read("requirements-ci.lock"))
        (stage / "启动与退出说明.md").write_bytes(archive.read(GUIDE))
        (runtime / "启动与退出说明.md").write_bytes(archive.read(GUIDE))
    evidence = filtered_evidence(candidate["evidence"], stage / "verification-evidence.zip",
                                 candidate["head"], candidate["evidence_sha256"])
    write_json(stage / "VERSION.json", {
        "candidate_commit": candidate["head"], "candidate_tree": git("rev-parse", f"{candidate['head']}^{{tree}}").decode().strip(),
        "unified_acceptance": "PASS", "clean_candidate": True, "source_sha256": sha(source),
        "remote_ci": "NOT VERIFIED",
        "original_verification_archive_sha256": candidate["evidence_sha256"],
        "packaged_verification": evidence, "binaries_sha256": candidate["binaries"],
        "scope": "P1-A owned TEMP synthetic fixtures only; seven real agents L0; no real-agent certification or verified OS isolation",
        "reproduction": {"runtime": "runtime/agentguard-desktop.exe with sibling agentguard-core.exe",
                         "source": "source.zip is git archive of candidate_commit, including frozen historical synthetic test evidence",
                         "verification": "Use committed tools/verify_completion.py from a clean checkout of candidate_commit; source.zip alone has no Git history",
                         "dependencies": "See committed .github/workflows/p1-a-completion.yml, lockfiles and docs/p1-a/completion/BUILD-AND-VERIFICATION.md; no dependency installers run during packaging"},
    })
    files = sorted(path for path in stage.rglob("*") if path.is_file())
    manifest = [{"path": path.relative_to(stage).as_posix(), "bytes": path.stat().st_size, "sha256": sha(path)} for path in files]
    write_json(stage / "MANIFEST.json", {"candidate_commit": candidate["head"], "files": manifest})
    manifest.append({"path": "MANIFEST.json", "sha256": sha(stage / "MANIFEST.json")})
    (stage / "SHA256SUMS").write_text("".join(f"{row['sha256']}  {row['path']}\n" for row in sorted(manifest, key=lambda row: row["path"])), encoding="utf-8")
    require(git("rev-parse", "HEAD").decode().strip() == candidate["head"], "HEAD changed while packaging")
    require(not git("status", "--porcelain", "--untracked-files=all").strip(), "candidate changed while packaging")
    require(sha(candidate["evidence"]) == candidate["evidence_sha256"], "original evidence changed while packaging")
    for row in manifest:
        require(sha(stage / row["path"]) == row["sha256"], "package file changed before promotion")
    stage.rename(output)
    return {"package": str(output), "head": candidate["head"], "manifest_sha256": sha(output / "MANIFEST.json")}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", required=True, type=Path, help="Final verify_completion.py archive (.zip)")
    parser.add_argument("--core", type=Path, default=ROOT / "target/debug/agentguard-core.exe")
    parser.add_argument("--ui", type=Path, default=ROOT / "ui/src-tauri/target/debug/agentguard-desktop.exe")
    parser.add_argument("--output", type=Path, help="New package directory, preferably outside the checkout")
    parser.add_argument("--check", action="store_true", help="Validate only; create no package files")
    args = parser.parse_args()
    require(args.check or args.output is not None, "supply --check or a new --output directory")
    candidate = validate(args)
    result = {"validation": "PASS", "head": candidate["head"], "evidence_sha256": candidate["evidence_sha256"], "binaries_sha256": candidate["binaries"]}
    if not args.check:
        result.update(package(args, candidate))
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
