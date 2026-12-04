"""Start one read-only CLI session or reopen selected AgentGuard Observe sessions."""
import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from uuid import UUID, uuid4

from claude_events import key_in as claude_session_key
from session import FEEDS, active_process_birth

HERE = Path(__file__).resolve().parent


def utc():
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds")


def record(folder, name, value):
    target = folder / name
    staging = target.with_suffix(".tmp")
    staging.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    staging.replace(target)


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


def capture(folder, workspace, prompt, cli, agent):
    stdout, stderr = folder / "events.jsonl", folder / "codex.stderr.log"
    stdout.touch()
    stderr.touch()
    record(folder, "session.json", {"version": 1, "agent": agent, "workspace": str(workspace), "created_at": utc(),
        "capture_pid": os.getpid(), "capture_birth": active_process_birth(os.getpid())})
    show([folder])
    print(f"Observe session: {folder}", flush=True)
    child = None
    outcome = "interrupted"
    code = None
    reason = None
    try:
        with stdout.open("ab", buffering=0) as events, stderr.open("ab", buffering=0) as errors:
            with subprocess.Popen(
                cli_args(agent, workspace, cli),
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errors, cwd=workspace,
            ) as child:
                try:
                    child.stdin.write(prompt.encode("utf-8"))
                    child.stdin.close()
                    thread_id = None
                    for raw in child.stdout:
                        if thread_id is None:
                            try:
                                item = json.loads(raw)
                                candidate = (claude_session_key(item) if agent == "claude" else
                                             item.get("thread_id") if item.get("type") == "thread.started" else None)
                                if candidate:
                                    thread_id = str(UUID(candidate))
                                    record(folder, "thread.json", {"thread_id": thread_id})
                            except (ValueError, KeyError, TypeError, AttributeError):
                                pass
                        events.write(raw)
                    code = child.wait()
                    outcome = "exited"
                except BaseException:
                    if child.poll() is None:
                        child.terminate()
                    raise
    except KeyboardInterrupt:
        reason = "keyboard_interrupt"
    except OSError as error:
        outcome = "error"
        reason = str(error)
    finally:
        record(folder, "exit.json", {"status": outcome, "exit_code": code, "reason": reason,
                                     "ended_at": utc()})
    return code if code is not None else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cwd", type=Path, default=Path.cwd(), help="Workspace for a new session")
    parser.add_argument("--prompt", help="If omitted, prompt interactively")
    parser.add_argument("--open", dest="existing", action="append", type=Path,
                        help="Select a captured session; repeat to combine sessions")
    parser.add_argument("--agent", choices=("codex", "claude"), default="codex")
    parser.add_argument("--claude-exe", type=Path, help="Optional path to the installed Claude Code executable")
    parser.add_argument("--codex-exe", type=Path, help="Optional path to the installed Codex executable")
    parser.add_argument("--capture-root", type=Path, help="Override the local session storage directory")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("Observe requires Windows")
    if args.existing:
        folders = list(dict.fromkeys(p.resolve() for p in args.existing))
        if not all((folder / "session.json").is_file() for folder in folders):
            parser.error("Select existing Observe session folders")
        show(folders)
        return 0
    workspace = args.cwd.resolve()
    if not workspace.is_dir():
        parser.error("Workspace must be an existing directory")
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
    root = args.capture_root or Path(os.environ["LOCALAPPDATA"]) / "AgentGuard" / "Observe" / "sessions"
    folder = (root / uuid4().hex).resolve()
    folder.mkdir(parents=True, exist_ok=False)
    return capture(folder, workspace, prompt, Path(cli).resolve(), args.agent)


if __name__ == "__main__":
    sys.exit(main())
