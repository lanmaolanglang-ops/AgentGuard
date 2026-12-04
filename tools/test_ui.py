"""UI contract checks plus optional actual Windows/Tauri/Core fixture integration."""
import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sqlite3
import tempfile
import uuid
import sys
import time

ROOT = Path(__file__).resolve().parents[1]

CANARIES = tuple(f"AG_I08_E2E_{field}_FAKE_KEY_20261204" for field in
                 ("COMMAND", "ARGS", "URL", "DIAGNOSTIC", "TOOL_RESULT"))
COVERAGE = ["command", "arguments", "url", "diagnostic", "tool_result"]
FLAGS = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
MARKER = b"AgentGuard P1-A local control session v1\n"


def require(condition, code):
    if not condition:
        raise RuntimeError(code)


def scan_bytes(data):
    hits = sum(data.count(text.encode(encoding)) for text in CANARIES
               for encoding in ("utf-8", "utf-16-le", "utf-16-be"))
    # Never put matched data in an assertion or a failure artifact.
    require(hits == 0, "synthetic_canary_detected")
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(), "canary_hits": 0}


def safe_session(session, *, fresh=False):
    session = session.absolute()
    require(session.parent.resolve() == Path(tempfile.gettempdir()).resolve(), "session_outside_temp")
    prefix = "agentguard-session-"
    require(session.name.startswith(prefix), "session_name")
    try:
        uuid.UUID(session.name[len(prefix):])
    except ValueError:
        raise RuntimeError("session_name") from None
    if fresh:
        require(not session.exists(), "seed_session_already_exists")
    else:
        require(session.is_dir() and not session.is_symlink(), "session_missing_or_link")
        require(not getattr(session.stat(), "st_file_attributes", 0) & 0x400, "session_reparse")
        require((session / "fixture.marker").read_bytes() == MARKER, "session_marker")
    return session


def database(path):
    connection = sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True)
    connection.execute("PRAGMA query_only=ON")
    connection.execute("BEGIN")
    return connection


def scan_audit(session, ingest_seq, *, require_wal=False):
    session = safe_session(session)
    audit = session / "audit"
    require(audit.is_dir() and not audit.is_symlink(), "audit_directory")
    require(not getattr(audit.stat(), "st_file_attributes", 0) & 0x400, "audit_reparse")
    audit_db = audit / "audit.sqlite3"
    with closing(database(audit_db)) as db:
        require(db.execute("PRAGMA integrity_check").fetchone()[0] == "ok", "audit_integrity")
        row = db.execute("SELECT event_json,source_seq FROM records WHERE ingest=?", (ingest_seq,)).fetchone()
        require(row is not None, "canary_record_missing")
        event = json.loads(row[0])
        require(event["redaction"]["raw_retained"] is False
                and event["redaction"]["profile"] == "audit-safe-v2", "audit_redaction_profile")
        require(event["command"] is None and event["arguments"] is None, "raw_audit_fields_retained")
        record = scan_bytes(row[0].encode("utf-8"))
        record.update({"ingest_seq": ingest_seq, "source_sequence": row[1]})
    files = []
    for path in sorted(audit.iterdir()):
        if path.name == "writer.lock":
            continue
        require(path.is_file() and not path.is_symlink()
                and not getattr(path.stat(), "st_file_attributes", 0) & 0x400, "audit_nonregular_file")
        facts = scan_bytes(path.read_bytes())
        files.append({"name": path.name, **facts})
    names = {row["name"] for row in files}
    require("audit.sqlite3" in names, "audit_database_not_scanned")
    wal_present = "audit.sqlite3-wal" in names
    require(not require_wal or wal_present, "active_wal_not_scanned")
    return {"files": files, "files_scanned": len(files), "wal_present": wal_present,
            "wal_bytes": sum(row["bytes"] for row in files if row["name"] == "audit.sqlite3-wal"),
            "wal_observation": "post_append_checkpoint",
            "record": record, "canary_hits": 0, "excluded": ["writer.lock"]}


def no_authorization_counts(session):
    manifest = json.loads((session / "core.json").read_text(encoding="utf-8"))
    ledger = Path(manifest["ledger_root"])
    require(ledger.parent.resolve() == Path(tempfile.gettempdir()).resolve()
            and ledger.name.startswith("agentguard-ledger-"), "ledger_scope")
    require(ledger.is_dir() and not ledger.is_symlink()
            and not getattr(ledger.stat(), "st_file_attributes", 0) & 0x400, "ledger_reparse")
    require((ledger / "fixture").read_bytes() == b"AgentGuard I05 synthetic ledger\n", "ledger_marker")
    tables = ("grants", "s_grants", "s_approval_claims", "s_reservations", "s_launch_once",
              "execution", "s_execution_facts", "p1a_preparations", "p1a_results")
    with closing(database(ledger / "ledger.sqlite3")) as db:
        counts = {name: db.execute(f"SELECT count(*) FROM {name}").fetchone()[0] for name in tables}
    require(all(count == 0 for count in counts.values()), "canary_fixture_created_authority")
    return counts


def authority_summary(counts):
    return {"grants": counts["s_grants"], "reservations": counts["s_reservations"],
            "launches": counts["s_launch_once"]}


def request(core, session, body):
    reply = subprocess.run([str(core), "completion-client", "--session", str(session),
                            "--request", json.dumps(body)], capture_output=True, timeout=45,
                           creationflags=FLAGS)
    scan_bytes(reply.stdout)
    scan_bytes(reply.stderr)
    require(reply.returncode == 0, "core_client_exit")
    try:
        envelope = json.loads(reply.stdout)
    except (ValueError, UnicodeError):
        raise RuntimeError("core_client_json") from None
    require(envelope.get("ok") is True, "core_request_rejected")
    return envelope["result"]


def seed(core, session):
    session = safe_session(session, fresh=True)
    child = subprocess.Popen([str(core), "completion-core", "--session", str(session), "--test-control"],
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=FLAGS)
    output = None
    try:
        deadline = time.monotonic() + 40
        while True:
            require(child.poll() is None, "seed_core_early_exit")
            try:
                ready = json.loads((session / "core.json").read_text(encoding="utf-8"))
                if ready["pid"] == child.pid:
                    break
            except (FileNotFoundError, ValueError):
                pass
            require(time.monotonic() < deadline, "seed_core_startup_timeout")
            time.sleep(.1)
        before = request(core, session, {"op": "status"})
        require(before["control_mode"] == "test_control"
                and not before["pending"] and not before["executions"], "seed_control_scope")
        before_counts = no_authorization_counts(session)
        receipt = request(core, session, {"op": "audit-canary"})
        require(set(receipt) == {"events_written", "coverage", "ingest_seq", "source_sequence"}, "canary_receipt_fields")
        require(receipt["events_written"] == 1 and receipt["coverage"] == COVERAGE
                and type(receipt["ingest_seq"]) is int and receipt["ingest_seq"] > 0
                and type(receipt["source_sequence"]) is int, "canary_receipt")
        live = scan_audit(session, receipt["ingest_seq"], require_wal=True)
        require(live["record"]["source_sequence"] == receipt["source_sequence"], "canary_source_sequence")
        after = request(core, session, {"op": "status"})
        require(not after["pending"] and not after["executions"], "canary_pending_or_execution")
        after_counts = no_authorization_counts(session)
        history = request(core, session, {"op": "history", "after": 0})
        require(history["read_only"] is True and history["authorization_available"] is False, "canary_history_authority")
        require(any(row["receipt"]["ingest_seq"] == receipt["ingest_seq"] for row in history["entries"]), "canary_history_record_missing")
        history_facts = scan_bytes(json.dumps(history, ensure_ascii=False).encode("utf-8"))
        request(core, session, {"op": "shutdown"})
        stdout, stderr = child.communicate(timeout=20)
        require(child.returncode == 0, "seed_core_shutdown_exit")
        output = {"stdout": scan_bytes(stdout), "stderr": scan_bytes(stderr)}
        stopped = scan_audit(session, receipt["ingest_seq"])
        return {"result": "PASS", "coverage": COVERAGE, "canary_count": len(CANARIES),
                "ingest_seq": receipt["ingest_seq"], "source_sequence": receipt["source_sequence"],
                "authority_counts_before": authority_summary(before_counts),
                "authority_counts_after": authority_summary(after_counts),
                "authority_table_counts_before": before_counts, "authority_table_counts_after": after_counts,
                "live_audit": live, "after_test_core_exit": stopped,
                "live_history": history_facts, "core_output": output, "canary_hits": 0,
                "scope": "Fixed synthetic Core audit input; no proposal, approval or launch; raw input exists only in memory"}
    finally:
        if child.poll() is None:
            try:
                request(core, session, {"op": "shutdown"})
                child.wait(timeout=20)
            except Exception:
                child.kill()
                child.wait(timeout=10)
        if output is None:
            stdout, stderr = child.communicate(timeout=10)
            scan_bytes(stdout)
            scan_bytes(stderr)



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--contract-only", action="store_true", help="Do not open native windows or start Core")
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--output", type=Path, default=ROOT / ".work/completion/ui")
    parser.add_argument("--audit-canary-mode", choices=("seed", "scan"), help="Internal fixed synthetic privacy verification")
    parser.add_argument("--session", type=Path)
    parser.add_argument("--core", type=Path)
    parser.add_argument("--ingest-seq", type=int)
    args = parser.parse_args()
    if args.audit_canary_mode:
        try:
            require(args.session is not None, "session_required")
            if args.audit_canary_mode == "seed":
                require(args.core is not None and args.core.is_file(), "core_required")
                result = seed(args.core.resolve(), args.session)
            else:
                require(args.ingest_seq is not None and args.ingest_seq > 0, "ingest_sequence_required")
                result = {"result": "PASS", **scan_audit(args.session, args.ingest_seq)}
            print(json.dumps(result, ensure_ascii=True))
            return 0
        except Exception as cause:
            code = str(cause) if type(cause) is RuntimeError else type(cause).__name__
            print(json.dumps({"result": "FAIL", "error_code": code, "raw_error_retained": False}))
            return 1
    args.output.mkdir(parents=True, exist_ok=True)
    commands = []
    if not args.skip_build:
        commands.append(("frontend-build", ["npm.cmd", "run", "build"], ROOT / "ui"))
    commands.append(("contract", ["npm.cmd", "test"], ROOT / "ui"))
    if not args.contract_only:
        commands.append(("native-unit", ["cargo", "test", "--locked", "--manifest-path", "ui/src-tauri/Cargo.toml"], ROOT))
        if not args.skip_build:
            commands.append(("native-build", ["cargo", "build", "--locked", "--manifest-path", "ui/src-tauri/Cargo.toml"], ROOT))
        commands.append(("native", ["node", "ui/tools/native-test.mjs", str(args.output.resolve())], ROOT))
    results = []
    environment = dict(os.environ, AG_UI_EVIDENCE_DIR=str(args.output.resolve()), AG_UI_TEST_PYTHON=sys.executable)
    for name, command, cwd in commands:
        started = time.monotonic()
        with (args.output / f"{name}.log").open("w", encoding="utf-8") as log:
            run = subprocess.run(command, cwd=cwd, stdout=log, stderr=subprocess.STDOUT, timeout=900, env=environment,
                                 creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
        results.append({"name": name, "exit_code": run.returncode, "seconds": round(time.monotonic() - started, 2)})
        print(f"{name}: {'PASS' if run.returncode == 0 else 'FAIL'}", flush=True)
        if run.returncode:
            break
    result = {"result": "PASS" if all(r["exit_code"] == 0 for r in results) else "FAIL",
              "contract_only": args.contract_only, "steps": results,
              "scope": "Browser contract mocks" if args.contract_only else "Browser contracts, native Core fixture integration and fixed synthetic audit canary through DB/WAL, history and export"}
    (args.output / "tests.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    return int(result["result"] != "PASS")


if __name__ == "__main__":
    sys.exit(main())
