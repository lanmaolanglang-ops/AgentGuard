"""Start one read-only CLI session or reopen selected AgentGuard Observe sessions."""
import argparse
from collections import deque
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
from queue import Queue, Full
from threading import Thread, Event

from session import FEEDS, active_process_birth
from storage import SafeCapture, StoragePolicy, cleanup

HERE = Path(__file__).resolve().parent


def show(folders):
    pythonw = Path(sys.base_prefix) / "pythonw.exe"
    python = pythonw if pythonw.is_file() else sys.executable
    selected = [part for folder in folders for part in ("--run", str(folder))]
    subprocess.Popen([str(python), "-B", str(HERE / "app.py"), *selected],
                     cwd=HERE, creationflags=subprocess.CREATE_NO_WINDOW)


def cli_args(agent, workspace, cli):
    if agent == "claude":
        return [str(cli), "--print", "--verbose", "--output-format", "stream-json", "--strict-mcp-config",
                "--no-session-persistence", "--permission-mode", "dontAsk", "--tools", "Read", "--allowedTools", "Read"]
    return [str(cli), "exec", "--json", "--ephemeral", "--color", "never", "--sandbox", "read-only",
            "--skip-git-repo-check", "-C", str(workspace), "-"]


def bounded_lines(stream, queue, channel, stop, limit=1024 * 1024):
    """Drain both pipes concurrently without storing unbounded native records."""
    def enqueue(raw):
        while not stop.is_set():
            try:
                queue.put((channel, raw), timeout=0.1)
                return
            except Full:
                continue
    try:
        while not stop.is_set() and (raw := stream.readline(limit + 1)):
            if len(raw) > limit or not raw.endswith(b"\n"):
                while raw and not raw.endswith(b"\n"):
                    raw = stream.readline(limit + 1)
                enqueue(None)
            else:
                enqueue(raw)
    finally:
        stream.close()
        enqueue(False)


def capture_command(store, workspace, prompt, command, agent):
    """Capture an explicit child; also used by isolated synthetic process tests."""
    feed = FEEDS[agent](workspace)
    queue = Queue(maxsize=32)
    pending_diagnostics = deque(maxlen=8)
    stop = Event()
    readers = []
    child = None
    outcome = "interrupted"
    code = None
    reason = None
    try:
        encoded = prompt.encode("utf-8")
        if len(encoded) > 65536:
            raise ValueError("prompt_too_large")
        child = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=subprocess.PIPE, cwd=workspace, creationflags=subprocess.CREATE_NO_WINDOW)
        for stream, channel in ((child.stdout, "stdout"), (child.stderr, "stderr")):
            thread = Thread(target=bounded_lines, args=(stream, queue, channel, stop), daemon=True)
            thread.start()
            readers.append(thread)
        child.stdin.write(encoded)
        child.stdin.close()
        ended = set()
        while len(ended) < 2:
            channel, raw = queue.get()
            if raw is False:
                ended.add(channel)
                continue
            if raw is None:
                store.state(feed, invalid=1)
                continue
            try:
                if channel == "stderr":
                    store.state(feed, diagnostics=1)
                    if not feed.session:
                        pending_diagnostics.append(raw)
                        continue
                    mapped = [row] if (row := feed.decode_diagnostic(raw)) else []
                else:
                    mapped = feed.events(raw)
                if feed.conflict:
                    raise RuntimeError("source_conflict")
                if feed.session:
                    while pending_diagnostics:
                        if row := feed.decode_diagnostic(pending_diagnostics.popleft()):
                            mapped.append(row)
            except (ValueError, UnicodeError, KeyError, TypeError, AttributeError):
                store.state(feed, invalid=1)
                continue
            for event, detail in mapped:
                store.append(event, detail)
            store.state(feed)
        code = child.wait()
        outcome = "exited"
    except KeyboardInterrupt:
        reason = "keyboard_interrupt"
    except (OSError, ValueError, RuntimeError) as error:
        outcome = "error"
        reason = str(error) if str(error) in {"storage_capacity_reached", "source_conflict"} else "capture_error"
    finally:
        stop.set()
        if child is not None and child.poll() is None:
            child.terminate()
            child.wait(timeout=5)
        for thread in readers:
            thread.join(timeout=1)
        pending_diagnostics.clear()
        store.finish(outcome, code, reason)
    return code if code is not None else 1


def capture(root, workspace, prompt, cli, agent, policy, no_window=False):
    store = SafeCapture(root, agent, policy, pid=os.getpid(), birth=active_process_birth(os.getpid()))
    if not no_window:
        show([store.folder])
    print(f"Observe session: {store.folder}", flush=True)
    return capture_command(store, workspace, prompt, cli_args(agent, workspace, cli), agent)


def import_source(root, source, workspace, agent, policy, *, follow=False, no_window=False):
    """Only an explicitly supplied path is read; the original is never copied."""
    from session import Session
    source = source.resolve(strict=True)
    if not source.is_file():
        raise ValueError("source_is_not_file")
    session = Session(source, workspace, agent=agent)
    store = SafeCapture(root, agent, policy, pid=os.getpid(), birth=active_process_birth(os.getpid()))
    if not no_window:
        show([store.folder])
    print(f"Observe session: {store.folder}", flush=True)
    status, code, reason = "exited", 0, None
    try:
        while True:
            for event, detail in session.poll():
                store.append(event, detail)
            store.state(session.feed, invalid=max(0, session.errors - store.manifest["invalid_records"]))
            if session.problem:
                raise ValueError("source_error")
            if not follow and session.tail.caught_up:
                break
            if follow and session.closed:
                break
            time.sleep(0.2)
    except KeyboardInterrupt:
        status, code, reason = "interrupted", 1, "keyboard_interrupt"
    except (OSError, ValueError):
        status, code, reason = "error", 1, "source_error"
    finally:
        store.finish(status, code, reason)
    return code


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cwd", type=Path, help="Workspace for a new session; known source cwd for import")
    parser.add_argument("--prompt", help="If omitted, prompt interactively")
    parser.add_argument("--open", dest="existing", action="append", type=Path,
                        help="Select a captured session; repeat to combine sessions")
    parser.add_argument("--agent", choices=("codex", "claude", "reasonix"), default="codex")
    parser.add_argument("--source", type=Path, help="Explicit native log path to import as safe events")
    parser.add_argument("--follow", action="store_true", help="Keep following the explicitly selected source")
    parser.add_argument("--claude-exe", type=Path, help="Optional path to the installed Claude Code executable")
    parser.add_argument("--codex-exe", type=Path, help="Optional path to the installed Codex executable")
    parser.add_argument("--capture-root", type=Path, help="Override the local session storage directory")
    parser.add_argument("--retention-days", type=int, default=7, help="Safe capture retention, 1–3650 days")
    parser.add_argument("--max-session-mb", type=int, default=16, help="Per-session capacity in MiB")
    parser.add_argument("--max-total-mb", type=int, default=256, help="All safe captures capacity in MiB")
    parser.add_argument("--segment-kb", type=int, default=256, help="Rotation segment size in KiB")
    parser.add_argument("--no-window", action="store_true", help="Capture without opening the monitor")
    parser.add_argument("--cleanup", action="store_true", help="Apply retention and capacity to inactive safe captures")
    parser.add_argument("--delete-session", type=Path, help="Delete this inactive safe capture within --capture-root")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("Observe requires Windows")
    try:
        policy = StoragePolicy(args.retention_days, args.max_session_mb * 1024 ** 2,
                               args.segment_kb * 1024, args.max_total_mb * 1024 ** 2)
    except ValueError:
        parser.error("Invalid retention or capacity; require segment < session <= total capacity")
    root = args.capture_root or Path(os.environ["LOCALAPPDATA"]) / "AgentGuard" / "Observe" / "sessions"
    if args.cleanup or args.delete_session:
        import json
        try:
            result = cleanup(root, policy, selected=args.delete_session)
        except (OSError, ValueError):
            parser.error("Cleanup refused: select an inactive safe capture under the storage root")
        if args.delete_session and not result["removed"]:
            parser.error("Session was not deleted: active, missing or not an owned safe capture")
        print(json.dumps(result))
        return 0
    if args.existing:
        folders = list(dict.fromkeys(p.resolve() for p in args.existing))
        if not all((folder / "session.json").is_file() for folder in folders):
            parser.error("Select existing Observe session folders")
        show(folders)
        return 0
    workspace = (args.cwd or Path.cwd()).resolve()
    if not workspace.is_dir():
        parser.error("Workspace must be an existing directory")
    if args.source:
        try:
            source_cwd = workspace if args.cwd or args.agent != "reasonix" else None
            return import_source(root, args.source, source_cwd, args.agent, policy,
                                 follow=args.follow, no_window=args.no_window)
        except (OSError, ValueError):
            parser.error("Cannot open the explicitly selected source")
    if args.agent == "reasonix" or args.follow:
        parser.error("Reasonix and --follow require --source pointing to an explicit log")
    if args.agent == "claude":
        npm = Path(os.environ["APPDATA"]) / "npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe"
        cli = args.claude_exe or shutil.which("claude.exe") or npm
    else:
        cli = args.codex_exe or shutil.which("codex.exe")
    if not cli or not Path(cli).is_file() or Path(cli).suffix.lower() != ".exe":
        parser.error(f"{FEEDS[args.agent].agent_name} executable missing. Use --{args.agent}-exe.")
    try:
        prompt = args.prompt or input(f"{FEEDS[args.agent].agent_name} 任务 > ")
    except (KeyboardInterrupt, EOFError):
        return 1
    if not prompt.strip():
        parser.error("A prompt is required")
    return capture(root, workspace, prompt, Path(cli).resolve(), args.agent, policy, args.no_window)


if __name__ == "__main__":
    sys.exit(main())
