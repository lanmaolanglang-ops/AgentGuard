"""Actual UI-parent refusal with a same-parent Core/client fixture.

The native UI session has a separate direct-client boundary check. This fixture
isolates its parent-image gate without altering tokens or product predicates.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import uuid

from test_ui import FLAGS, no_authorization_counts, require, safe_session, scan_bytes


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def probe(core, ui):
    require(os.name == "nt", "windows_required")
    require(core.is_file() and ui.is_file(), "binary_missing")
    require(sha(Path(sys.executable)) != sha(ui), "parent_image_must_differ")
    session = safe_session(Path(tempfile.gettempdir()) / f"agentguard-session-{uuid.uuid4()}", fresh=True)
    child = subprocess.Popen([str(core), "completion-core", "--session", str(session),
                              "--ui-image", str(ui)], stdin=subprocess.DEVNULL,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=FLAGS)
    result = {"result": "FAIL", "scope": "independent_ui_parent_predicate_fixture", "session": str(session)}
    try:
        deadline = time.monotonic() + 40
        while True:
            require(child.poll() is None, "parent_fixture_core_early_exit")
            try:
                manifest = json.loads((session / "core.json").read_text(encoding="utf-8"))
                before = no_authorization_counts(safe_session(session))
                break
            except (FileNotFoundError, json.JSONDecodeError):
                require(time.monotonic() < deadline, "parent_fixture_start_timeout")
                time.sleep(0.05)
        require(manifest["pid"] == child.pid, "parent_fixture_pid")
        require(manifest["control_mode"] == "ui_bridge", "parent_fixture_control_mode")
        require(manifest["ui_image_sha256"] == sha(ui), "parent_fixture_ui_hash")
        epoch = manifest["core_epoch"]
        require(str(uuid.UUID(epoch)) == epoch, "parent_fixture_epoch")
        started = time.monotonic()
        client = subprocess.run([str(core), "completion-client", "--session", str(session),
                                 "--request", '{"op":"status"}'], stdin=subprocess.DEVNULL,
                                capture_output=True, timeout=45, creationflags=FLAGS)
        scan_bytes(client.stdout)
        scan_bytes(client.stderr)
        attempt = {"request": {"op": "status"}, "elapsed_ms": round((time.monotonic()-started)*1000),
                   "status": client.returncode, "signal": None, "error": None,
                   "stdout": client.stdout.decode("utf-8"), "stderr": client.stderr.decode("utf-8")}
        result["attempt"] = attempt
        require(client.returncode == 0, "parent_fixture_client_exit")
        reply = json.loads(client.stdout)
        require(reply.get("ok") is False and reply.get("result") is None
                and reply.get("error", {}).get("code") == "ui_image_mismatch", "parent_fixture_exact_denial")
        require(child.poll() is None, "parent_fixture_core_not_alive")
        current = json.loads((session / "core.json").read_text(encoding="utf-8"))
        require(current["pid"] == child.pid and current["core_epoch"] == epoch,
                "parent_fixture_core_changed")
        after = no_authorization_counts(session)
        require(before == after, "parent_fixture_authority_changed")
        result = {"result": "PASS", "scope": "independent_ui_parent_predicate_fixture",
                  "session": str(session), "core_sha256": sha(core), "ui_sha256": sha(ui),
                  "manifest": {key: manifest[key] for key in
                               ("pid", "core_epoch", "control_mode", "ui_image_sha256")},
                  "attempt": attempt, "reply": reply, "authenticated_core_client_principal": True,
                  "authority_table_counts_before": before, "authority_table_counts_after": after,
                  "boundary": "Same Python parent spawns actual Core and fixed status CLI. Actual authenticated denial proves transport accepted the Core/client principal; distinct from the native UI session."}
    except Exception as cause:
        result["error_code"] = str(cause) if type(cause) is RuntimeError else type(cause).__name__
        result["raw_error_retained"] = False
    finally:
        # The forbidden parent cannot request shutdown. Terminate only the
        # process held by this Popen instance; no PID lookup or process-name kill.
        forced = child.poll() is None
        if forced:
            child.kill()
        stdout, stderr = child.communicate(timeout=15)
        scan_bytes(stdout)
        scan_bytes(stderr)
        require(child.poll() is not None, "parent_fixture_cleanup")
        result["cleanup"] = {"owned_process_stopped": True, "exit_code": child.returncode,
                             "forced": forced}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--core", type=Path)
    parser.add_argument("--ui", type=Path)
    parser.add_argument("--authority-session", type=Path)
    args = parser.parse_args()
    try:
        if args.authority_session:
            require(args.core is None and args.ui is None, "exclusive_authority_mode")
            counts = no_authorization_counts(safe_session(args.authority_session))
            result = {"result": "PASS", "scope": "readonly_fixture_authority", "authority_table_counts": counts}
        else:
            require(args.core is not None and args.ui is not None, "binaries_required")
            result = probe(args.core.resolve(), args.ui.resolve())
        print(json.dumps(result, ensure_ascii=True))
        return int(result["result"] != "PASS")
    except Exception as cause:
        code = str(cause) if type(cause) is RuntimeError else type(cause).__name__
        print(json.dumps({"result": "FAIL", "error_code": code, "raw_error_retained": False}))
        return 1


if __name__ == "__main__":
    sys.exit(main())
