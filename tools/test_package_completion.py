"""In-memory packaging boundary checks; never create a release package."""
import io
import json
from copy import deepcopy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from tools import package_completion as package


def archive_bytes(files):
    target = io.BytesIO()
    with ZipFile(target, "w") as archive:
        for name, data in files.items():
            archive.writestr(name, data)
        archive.writestr("SHA256SUMS", "".join(f"{package.digest(data)}  {name}\n" for name, data in files.items()))
    return target.getvalue()


def archive_of(files):
    return ZipFile(io.BytesIO(archive_bytes(files)))


def binary_evidence(core_hash, ui_hash):
    denial = {"ok": False, "result": None, "error": {"code": "ui_image_mismatch"}}
    attempt = {"request": {"op": "status"}, "elapsed_ms": 5, "status": 0,
               "signal": None, "error": None, "stdout": json.dumps(denial), "stderr": ""}
    authority = {name: 0 for name in package.AUTHORITY_TABLES}
    direct_status = {"pid": 100, "core_epoch": "11111111-1111-4111-8111-111111111111", "control_mode": "ui_bridge",
                     "pending_count": 0, "execution_count": 0, "real_agents_l0": 7, "false_capability_flags": 35,
                     "authority_table_counts": authority, "status_cache_invalidated_by_readonly_history": True}
    export_page = {"format": "agentguard-redacted-audit-page-v1", "authorization_available": False,
                   "read_only": True, "partial_page": True,
                   "entries": [{"ingest_seq": 2, "verification": "historical_structure_only",
                                "event": {"event_type": "task.updated", "execution_state": "unknown"},
                                "explanation": {"verified_facts": [], "unknown": []}}]}
    export_sha = package.digest(json.dumps(export_page).encode())
    ui_page = {
        "format": "agentguard-synthetic-audit-ui-v1", "session": "synthetic-session",
        "text": "synthetic redacted page", "ingest_seq": 2, "presented_same_ingest": True,
        "verification": "historical_structure_only",
        "record": {"receipt": {"ingest_seq": 2}, "verification": "historical_structure_only",
                   "event": {"event_type": "task.updated", "execution_state": "unknown", "source": {"sequence": 2}},
                   "explanation": {"verified_facts": [], "unknown": []}},
    }
    ui_sha256 = package.digest(json.dumps(ui_page).encode())
    return {
        "core-processes/summary.json": {
            "status": "PASS", "exe_sha256": core_hash,
            "checks": [{"id": name, "status": "PASS"} for name in sorted(package.PROCESS_CHECKS)],
            "real_agents_tested": False, "os_isolation_verified": False,
        },
        "product-gui/tests.json": {"result": "PASS", "contract_only": False},
        "product-gui/native.json": {"result": "PASS", "checks": sorted(package.NATIVE_CHECKS), "errors": [], "session": "synthetic-session"},
        "product-gui/native-untrusted-parent-attempt.json": deepcopy(attempt),
        "product-gui/native-untrusted-parent.json": deepcopy(denial),
        "product-gui/native-direct-boundary.json": {
            "scope": "actual_ui_session_direct_node_client", "counts_as_parent_predicate_pass": False,
            "classification": "ui_parent_predicate_rejected", "reply": deepcopy(denial),
            "before": deepcopy(direct_status), "after": deepcopy(direct_status),
        },
        "product-gui/native-parent-predicate.json": {
            "result": "PASS", "scope": "independent_ui_parent_predicate_fixture", "session": "independent-session",
            "core_sha256": core_hash, "ui_sha256": ui_hash,
            "manifest": {"pid": 200, "core_epoch": "22222222-2222-4222-8222-222222222222",
                         "control_mode": "ui_bridge", "ui_image_sha256": ui_hash},
            "attempt": deepcopy(attempt), "reply": deepcopy(denial), "authenticated_core_client_principal": True,
            "authority_table_counts_before": deepcopy(authority), "authority_table_counts_after": deepcopy(authority),
            "cleanup": {"owned_process_stopped": True, "exit_code": 1, "forced": True},
        },
        "product-gui/native-audit-canary.json": {
            "result": "PASS", "same_session": True, "session": "synthetic-session", "core_sha256": core_hash,
            "coverage": ["command", "arguments", "url", "diagnostic", "tool_result"], "canary_count": 5, "canary_hits": 0, "ingest_seq": 2, "source_sequence": 2,
            "live": {"files_scanned": 3, "wal_present": True, "canary_hits": 0},
            "post_shutdown": {"files_scanned": 1, "canary_hits": 0}, "reopened": {"files_scanned": 3, "canary_hits": 0},
            "ui": {"checked": True, "canary_hits": 0, "sha256": ui_sha256, "presented_same_ingest": True},
            "export": {"checked": True, "canary_hits": 0, "sha256": export_sha, "includes_same_ingest": True},
            "historical_verification": "historical_structure_only",
            "authority_counts_before": {"grants": 0, "reservations": 0, "launches": 0},
            "authority_counts_after": {"grants": 0, "reservations": 0, "launches": 0},
        },
        "product-gui/native-exported-audit-page.json": export_page,
        "product-gui/native-export-verification.json": {"sha256": export_sha},
        "product-gui/native-audit-canary-ui.json": ui_page,
        "product-gui/native-binaries.json": [
            {"path": "C:\\test\\agentguard-core.exe", "sha256": core_hash},
            {"path": "C:\\test\\agentguard-desktop.exe", "sha256": ui_hash},
        ],
    }


def binary_manifest(core_hash, ui_hash):
    return {"core-processes/bin/agentguard-core.exe": core_hash,
            "product-gui/bin/agentguard-core.exe": core_hash,
            "product-gui/bin/agentguard-desktop.exe": ui_hash}


def binary_archive(evidence):
    return archive_of({name: json.dumps(value).encode() for name, value in evidence.items()})


class PackagingBoundaries(unittest.TestCase):
    def test_only_clean_exact_head_full_pass_is_eligible(self):
        head = "a" * 40
        good = {"result": "PASS", "dirty": False, "head": head,
                "gates": {name: {"result": "PASS"} for name in package.REQUIRED_GATES},
                "historical_wrappers": {"result": "PASS"}, "clean_room": {"result": "PASS", "head": head}}
        package.validate_summary(good, head)
        for changes in ({"result": "DEVELOPMENT PASS"}, {"dirty": True},
                        {"head": "b" * 40}, {"gates": {}}, {"historical_wrappers": "NOT RUN"},
                        {"clean_room": {"result": "PASS", "head": "b" * 40}}):
            with self.assertRaises(RuntimeError):
                package.validate_summary({**good, **changes}, head)

    def test_archive_traversal_and_windows_aliases_are_rejected(self):
        for name in ("../x", "/x", "C:/x", "a\\x", "a/../x", "a//x", "./x", "x:stream",
                     "AUX.json", "folder/NUL", "a./x", "a /x", "file?.json"):
            with self.subTest(name=name), self.assertRaises(RuntimeError):
                package.safe_name(name)
        data = io.BytesIO()
        with ZipFile(data, "w") as archive:
            archive.writestr("Facts.json", "{}")
            archive.writestr("facts.json", "{}")
        data.seek(0)
        with ZipFile(data) as archive, self.assertRaises(RuntimeError):
            package.archive_index(archive)

    def test_manifest_must_cover_all_bytes(self):
        with archive_of({"summary.json": b"{}"}) as archive:
            self.assertEqual(len(package.checked_manifest(archive, package.archive_index(archive))), 1)
        data = io.BytesIO()
        with ZipFile(data, "w") as archive:
            archive.writestr("summary.json", b"tampered")
            archive.writestr("SHA256SUMS", f"{'a' * 64}  summary.json\n")
        data.seek(0)
        with ZipFile(data) as archive, self.assertRaises(RuntimeError):
            package.checked_manifest(archive, package.archive_index(archive))

    def test_runtime_stores_keys_and_raw_captures_are_excluded(self):
        for name in ("session/core.json", "any/ledger.sqlite3-wal", "keys/private.key",
                     "captures/output.json", "raw/events.json", "target/debug/x.exe", ".env"):
            self.assertTrue(package.private_name(name), name)
        self.assertFalse(package.private_name("observe/storage.py"))
        self.assertFalse(package.private_name("docs/audits/synthetic-tests.log"))

    def test_core_ui_and_gui_core_hashes_must_match(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        evidence = binary_evidence(core_hash, ui_hash)
        manifest = binary_manifest(core_hash, ui_hash)
        with binary_archive(evidence) as archive, patch.object(package, "sha", side_effect=[core_hash, ui_hash]):
            package.validate_binaries(archive, manifest, Path("core"), Path("ui"))
        with binary_archive(evidence) as archive, patch.object(package, "sha", side_effect=["c" * 64, ui_hash]), self.assertRaises(RuntimeError):
            package.validate_binaries(archive, manifest, Path("core"), Path("ui"))

    def test_process_case_coverage_cannot_be_partial_duplicated_or_unnamed(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        evidence = binary_evidence(core_hash, ui_hash)
        checks = evidence["core-processes/summary.json"]["checks"]
        for replacement in (checks[:1], checks[:-1] + [checks[0]], [{"status": "PASS"}],
                            [row for row in checks if row['id'] != 'control-connection-contention'],
                            [{**row, "id": "unknown"} if i == 0 else row for i, row in enumerate(checks)]):
            changed = deepcopy(evidence)
            changed["core-processes/summary.json"]["checks"] = replacement
            with binary_archive(changed) as archive, self.assertRaisesRegex(RuntimeError, "every unique required case"):
                package.validate_binaries(archive, binary_manifest(core_hash, ui_hash), Path("core"), Path("ui"))

    def test_native_coverage_and_error_status_are_required(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        evidence = binary_evidence(core_hash, ui_hash)
        checks = evidence["product-gui/native.json"]["checks"]
        for replacement in ({"result": "PASS"}, {"checks": checks[:1]},
                            {"checks": checks[:-1] + [checks[0]]}, {"errors": ["failed"]}, {"errors": None}):
            changed = deepcopy(evidence)
            changed["product-gui/native.json"].update(replacement)
            if replacement == {"result": "PASS"}:
                changed["product-gui/native.json"] = replacement
            with binary_archive(changed) as archive, patch.object(package, "sha", side_effect=[core_hash, ui_hash]), self.assertRaises(RuntimeError):
                package.validate_binaries(archive, binary_manifest(core_hash, ui_hash), Path("core"), Path("ui"))

    def test_retained_gui_binaries_must_match_tested_hashes(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        evidence = binary_evidence(core_hash, ui_hash)
        for name in ("agentguard-core.exe", "agentguard-desktop.exe"):
            for expected in (None, "c" * 64):
                manifest = binary_manifest(core_hash, ui_hash)
                manifest[f"product-gui/bin/{name}"] = expected
                with binary_archive(evidence) as archive, patch.object(package, "sha", side_effect=[core_hash, ui_hash]), self.assertRaisesRegex(RuntimeError, "retained exactly"):
                    package.validate_binaries(archive, manifest, Path("core"), Path("ui"))

    def test_independent_parent_predicate_cannot_be_replaced_or_rebound(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        evidence = binary_evidence(core_hash, ui_hash)
        mutations = (("session", (), "session", "synthetic-session"),
                     ("core", (), "core_sha256", "c" * 64),
                     ("ui", (), "ui_sha256", "c" * 64),
                     ("mode", ("manifest",), "control_mode", "test_control"),
                     ("same-pid", ("manifest",), "pid", 100),
                     ("invalid-epoch", ("manifest",), "core_epoch", "not-an-epoch"),
                     ("same-epoch", ("manifest",), "core_epoch", "11111111-1111-4111-8111-111111111111"),
                     ("exit", ("attempt",), "status", 1),
                     ("authority", ("authority_table_counts_after",), "s_launch_once", 1),
                     ("missing-table", (), "authority_table_counts_before", {}),
                     ("cleanup", ("cleanup",), "owned_process_stopped", False))
        for name, path, field, value in mutations:
            changed = deepcopy(evidence)
            target = changed["product-gui/native-parent-predicate.json"]
            for key in path:
                target = target[key]
            target[field] = value
            with self.subTest(name=name), binary_archive(changed) as archive, self.assertRaises(RuntimeError):
                package.validate_native_parent_boundaries(archive, changed["product-gui/native.json"], core_hash, ui_hash)
        for code in ("control_connect", "server_identity"):
            changed = deepcopy(evidence)
            report = changed["product-gui/native-parent-predicate.json"]
            report["reply"]["error"]["code"] = code
            report["attempt"]["stdout"] = json.dumps(report["reply"])
            changed["product-gui/native-untrusted-parent.json"] = deepcopy(report["reply"])
            with self.subTest(code=code), binary_archive(changed) as archive, self.assertRaisesRegex(RuntimeError, "exact ui_image_mismatch"):
                package.validate_native_parent_boundaries(archive, changed["product-gui/native.json"], core_hash, ui_hash)

    def test_direct_ui_boundary_requires_fresh_unchanged_state_and_actual_attempt(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        evidence = binary_evidence(core_hash, ui_hash)
        mutations = (("scope", (), "scope", "independent_ui_parent_predicate_fixture"),
                     ("counted-as-parent", (), "counts_as_parent_predicate_pass", True),
                     ("changed-pid", ("after",), "pid", 101),
                     ("changed-epoch", ("after",), "core_epoch", "33333333-3333-4333-8333-333333333333"),
                     ("pending", ("after",), "pending_count", 1),
                     ("executions", ("before",), "execution_count", 1),
                     ("agents", ("after",), "real_agents_l0", 6),
                     ("flags", ("after",), "false_capability_flags", 34),
                     ("stale", ("after",), "status_cache_invalidated_by_readonly_history", False),
                     ("authority", ("after", "authority_table_counts"), "s_grants", 1),
                     ("classification", (), "classification", "control_connect"))
        for name, path, field, value in mutations:
            changed = deepcopy(evidence)
            target = changed["product-gui/native-direct-boundary.json"]
            for key in path:
                target = target[key]
            target[field] = value
            with self.subTest(name=name), binary_archive(changed) as archive, self.assertRaises(RuntimeError):
                package.validate_native_parent_boundaries(archive, changed["product-gui/native.json"], core_hash, ui_hash)
        for field, value in (("status", 1), ("stdout", json.dumps({"ok": True, "result": {}})), ("error", {"code": "ETIMEDOUT"})):
            changed = deepcopy(evidence)
            changed["product-gui/native-untrusted-parent-attempt.json"][field] = value
            with self.subTest(attempt=field), binary_archive(changed) as archive, self.assertRaises(RuntimeError):
                package.validate_native_parent_boundaries(archive, changed["product-gui/native.json"], core_hash, ui_hash)

    def test_token_only_direct_rejection_is_derived_from_actual_stderr(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        evidence = binary_evidence(core_hash, ui_hash)
        identity = {"expected_server_pid_matches": True, "principal_matches": False, "image_sha256_matches": True,
                    "principal_fields": {name: name != "token_privileges_matches" for name in package.PRINCIPAL_FIELDS},
                    "privilege_luid_set_matches": True}
        direct = evidence["product-gui/native-direct-boundary.json"]
        direct.pop("reply")
        direct.update(classification="token_privilege_attributes_rejected_before_parent_predicate", identity=identity,
                      transport={"attempts": 259, "last_error": "server_identity", "elapsed_ms": 10024}, error_code="control_connect")
        attempt = evidence["product-gui/native-untrusted-parent-attempt.json"]
        lines = ["server_identity_mismatch:" + json.dumps(identity),
                 "control_connect_failed attempts=259 last_error=server_identity elapsed_ms=10024",
                 json.dumps({"code": "control_connect", "message": "受控测试未满足条件；已停止新的派发。"})]
        attempt.update(status=1, stdout="", stderr="\n".join(lines) + "\n", elapsed_ms=10047)
        with binary_archive(evidence) as archive:
            package.validate_native_parent_boundaries(archive, evidence["product-gui/native.json"], core_hash, ui_hash)
        terminal_connect = deepcopy(evidence)
        terminal_connect["product-gui/native-direct-boundary.json"]["transport"]["last_error"] = "connect"
        terminal_connect["product-gui/native-untrusted-parent-attempt.json"]["stderr"] = attempt["stderr"].replace("last_error=server_identity", "last_error=connect")
        with binary_archive(terminal_connect) as archive:
            package.validate_native_parent_boundaries(archive, terminal_connect["product-gui/native.json"], core_hash, ui_hash)
        for variant in ("missing-identity", "unknown-final-error", "mismatched-final-error"):
            changed = deepcopy(terminal_connect)
            output = changed["product-gui/native-untrusted-parent-attempt.json"]
            report = changed["product-gui/native-direct-boundary.json"]
            if variant == "missing-identity":
                output["stderr"] = "\n".join(output["stderr"].splitlines()[1:])
            elif variant == "unknown-final-error":
                output["stderr"] = output["stderr"].replace("last_error=connect", "last_error=server_hello")
                report["transport"]["last_error"] = "server_hello"
            else:
                report["transport"]["last_error"] = "server_identity"
            with self.subTest(terminal_connect=variant), binary_archive(changed) as archive, self.assertRaises(RuntimeError):
                package.validate_native_parent_boundaries(archive, changed["product-gui/native.json"], core_hash, ui_hash)
        for variant in ("extra-line", "missing-line", "transport", "report-only", "pid", "image", "luid-set", "sid", "attributes", "missing-independent"):
            changed = deepcopy(evidence)
            report = changed["product-gui/native-direct-boundary.json"]
            output = changed["product-gui/native-untrusted-parent-attempt.json"]
            if variant == "extra-line": output["stderr"] += "unexplained\n"
            elif variant == "missing-line": output["stderr"] = "\n".join(lines[1:])
            elif variant == "transport": output["stderr"] = output["stderr"].replace("attempts=259", "attempts=260")
            elif variant == "report-only": report["transport"]["elapsed_ms"] = 1
            elif variant == "missing-independent": changed.pop("product-gui/native-parent-predicate.json")
            else:
                comparison = report["identity"]
                if variant in ("pid", "image", "luid-set"):
                    comparison[{"pid":"expected_server_pid_matches", "image":"image_sha256_matches", "luid-set":"privilege_luid_set_matches"}[variant]] = False
                else:
                    comparison["principal_fields"]["sid_matches" if variant == "sid" else "token_privileges_matches"] = variant == "attributes"
                output["stderr"] = "\n".join(["server_identity_mismatch:" + json.dumps(comparison), *lines[1:]])
            with self.subTest(variant=variant), binary_archive(changed) as archive, self.assertRaises(RuntimeError):
                package.validate_native_parent_boundaries(archive, changed["product-gui/native.json"], core_hash, ui_hash)

    def test_audit_canary_requires_same_session_full_chain_and_zero_authority(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        evidence = binary_evidence(core_hash, ui_hash)
        for replacement in ({"session": "other"}, {"core_sha256": "c" * 64},
                            {"coverage": ["command"]}, {"canary_hits": 1}, {"live": {"files_scanned": 1, "canary_hits": 0}},
                            {"post_shutdown": {"files_scanned": 0, "canary_hits": 0}},
                            {"ui": {"checked": False}}, {"export": {"checked": False}},
                            {"authority_counts_after": {"grants": 1, "reservations": 0, "launches": 0}},
                            {"historical_verification": "verified_with_current_key"}):
            changed = deepcopy(evidence)
            changed["product-gui/native-audit-canary.json"].update(replacement)
            with binary_archive(changed) as archive, patch.object(package, "sha", side_effect=[core_hash, ui_hash]), self.assertRaises(RuntimeError):
                package.validate_binaries(archive, binary_manifest(core_hash, ui_hash), Path("core"), Path("ui"))

    def test_nested_clean_reproduction_must_be_complete_and_same_head(self):
        head = "a" * 40
        good = {"result": "PASS", "dirty": False, "head": head,
                "gates": {name: {"result": "PASS"} for name in package.REPRODUCTION_GATES}}
        with archive_of({"clean-reproduction.zip": archive_bytes({"summary.json": json.dumps(good).encode()})}) as archive:
            package.validate_clean_reproduction(archive, head)
        for changes in ({"head": "b" * 40}, {"dirty": True}, {"result": "DEVELOPMENT PASS"},
                        {"gates": {}}, {"gates": {**good["gates"], "core-processes": {"result": "FAIL"}}}):
            nested = archive_bytes({"summary.json": json.dumps({**good, **changes}).encode()})
            with archive_of({"clean-reproduction.zip": nested}) as archive, self.assertRaises(RuntimeError):
                package.validate_clean_reproduction(archive, head)
        with archive_of({"summary.json": b"{}"}) as archive, self.assertRaisesRegex(RuntimeError, "archive is absent"):
            package.validate_clean_reproduction(archive, head)
        corrupt = io.BytesIO()
        with ZipFile(corrupt, "w") as archive:
            archive.writestr("summary.json", json.dumps(good))
            archive.writestr("SHA256SUMS", f"{'f' * 64}  summary.json\n")
        with archive_of({"clean-reproduction.zip": corrupt.getvalue()}) as archive, self.assertRaisesRegex(RuntimeError, "member changed"):
            package.validate_clean_reproduction(archive, head)

    def test_retained_canary_surfaces_and_target_event_are_checked(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        evidence = binary_evidence(core_hash, ui_hash)
        for variant in ("export-bytes", "ui-bytes", "reported-hash", "export-check-hash",
                        "wrong-ingest", "wrong-event", "wrong-format", "writable", "missing-explanation"):
            changed = deepcopy(evidence)
            report = changed["product-gui/native-audit-canary.json"]
            exported = changed["product-gui/native-exported-audit-page.json"]
            if variant == "ui-bytes":
                changed["product-gui/native-audit-canary-ui.json"]["text"] = "different"
            elif variant == "reported-hash":
                report["export"]["sha256"] = "e" * 64
            elif variant == "export-check-hash":
                changed["product-gui/native-export-verification.json"]["sha256"] = "e" * 64
            elif variant == "wrong-ingest":
                report["ingest_seq"] = 3
            else:
                if variant == "export-bytes": exported["extra"] = True
                if variant == "wrong-event": exported["entries"][0]["event"]["event_type"] = "session.started"
                if variant == "wrong-format": exported["format"] = "not-an-audit-export"
                if variant == "writable": exported["read_only"] = False
                if variant == "missing-explanation": exported["entries"][0].pop("explanation")
                if variant != "export-bytes":
                    new_hash = package.digest(json.dumps(exported).encode())
                    report["export"]["sha256"] = new_hash
                    changed["product-gui/native-export-verification.json"]["sha256"] = new_hash
            with self.subTest(variant=variant), binary_archive(changed) as archive, patch.object(package, "sha", side_effect=[core_hash, ui_hash]), self.assertRaises(RuntimeError):
                package.validate_binaries(archive, binary_manifest(core_hash, ui_hash), Path("core"), Path("ui"))

    def test_retained_ui_metadata_and_record_cannot_rebind_canary_evidence(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        evidence = binary_evidence(core_hash, ui_hash)
        variants = (
            ("format", ("format",), "unrelated-ui"),
            ("session", ("session",), "another-session"),
            ("ingest", ("ingest_seq",), 999),
            ("boolean-ingest", ("ingest_seq",), True),
            ("presented", ("presented_same_ingest",), False),
            ("verification", ("verification",), "current_activation_mac"),
            ("text", ("text",), ""),
            ("record", ("record",), None),
            ("record-receipt", ("record", "receipt"), {}),
            ("record-ingest", ("record", "receipt", "ingest_seq"), 999),
            ("record-verification", ("record", "verification"), "current_activation_mac"),
            ("record-event", ("record", "event", "event_type"), "session.started"),
            ("record-execution", ("record", "event", "execution_state"), "succeeded"),
            ("record-source", ("record", "event", "source", "sequence"), 999),
            ("record-explanation", ("record", "explanation"), {}),
        )
        for name, path, replacement in variants:
            changed = deepcopy(evidence)
            ui = changed["product-gui/native-audit-canary-ui.json"]
            target = ui
            for field in path[:-1]:
                target = target[field]
            target[path[-1]] = replacement
            changed["product-gui/native-audit-canary.json"]["ui"]["sha256"] = package.digest(json.dumps(ui).encode())
            with self.subTest(variant=name), binary_archive(changed) as archive, self.assertRaises(RuntimeError):
                package.validate_audit_canary(archive, changed["product-gui/native.json"], core_hash)
        for name in ("presented_same_ingest", "source_sequence"):
            changed = deepcopy(evidence)
            report = changed["product-gui/native-audit-canary.json"]
            if name == "presented_same_ingest":
                report["ui"][name] = False
            else:
                report[name] = 999
            with self.subTest(report_field=name), binary_archive(changed) as archive, self.assertRaises(RuntimeError):
                package.validate_audit_canary(archive, changed["product-gui/native.json"], core_hash)

    def test_filtered_evidence_retains_original_and_derived_digests(self):
        with tempfile.TemporaryDirectory(prefix="agentguard-package-test-") as temp:
            root = Path(temp)
            source, output = root / "original.zip", root / "selected.zip"
            files = {"summary.json": b'{"result":"PASS"}', "facts.json": b"{}",
                     "session/core.json": b"private", "agent-stdout.log": b"raw",
                     "core-processes/bin/agentguard-core.exe": b"binary"}
            with ZipFile(source, "w") as archive:
                for name, data in files.items():
                    archive.writestr(name, data)
                archive.writestr("SHA256SUMS", "".join(f"{package.digest(data)}  {name}\n" for name, data in files.items()))
            original_sha = package.sha(source)
            report = package.filtered_evidence(source, output, "a" * 40, original_sha)
            self.assertEqual(report["included"], 2)
            self.assertEqual(report["excluded"], 3)
            self.assertNotEqual(original_sha, report["sha256"])
            with ZipFile(output) as archive:
                facts = json.loads(archive.read("PACKAGED-EVIDENCE.json"))
                self.assertEqual(facts["original_evidence_sha256"], original_sha)
                package.checked_manifest(archive, package.archive_index(archive))


if __name__ == "__main__":
    unittest.main()
