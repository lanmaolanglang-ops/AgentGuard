"""Follow one selected append-only capture and derive session status from recorded facts."""
import ctypes
from ctypes import wintypes
import json
from uuid import UUID

from codex_events import CodexFeed, FileTail
from claude_events import ClaudeFeed
from reasonix_events import ReasonixFeed, journal_sidecar
from storage import FORMAT, StoredReader, bounded_json

FEEDS = {"codex": CodexFeed, "claude": ClaudeFeed, "reasonix": ReasonixFeed}


def active_process_birth(pid):
    """Return creation FILETIME, 0 for an exited/absent PID, or None if inaccessible."""
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.argtypes = (wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.GetProcessTimes.argtypes = (wintypes.HANDLE,) + (ctypes.POINTER(wintypes.FILETIME),) * 4
    kernel.GetProcessTimes.restype = wintypes.BOOL
    kernel.CloseHandle.argtypes = (wintypes.HANDLE,)
    handle = kernel.OpenProcess(0x1000, False, pid)
    if not handle:
        return 0 if ctypes.get_last_error() == 87 else None
    try:
        created, exited, used_kernel, used_user = [wintypes.FILETIME() for _ in range(4)]
        if not kernel.GetProcessTimes(handle, *(ctypes.byref(t) for t in (created, exited, used_kernel, used_user))):
            return None
        if exited.dwHighDateTime or exited.dwLowDateTime:
            return 0
        return (created.dwHighDateTime << 32) | created.dwLowDateTime
    finally:
        kernel.CloseHandle(handle)


def optional_json(path):
    try:
        return bounded_json(path)
    except FileNotFoundError:
        return None


class Session:
    def __init__(self, source, cwd, diagnostics=None, folder=None, agent="codex"):
        self.diagnostics = FileTail(diagnostics) if diagnostics else None
        self.folder = folder
        self.metadata = optional_json(folder / "session.json") if folder else None
        if self.metadata:
            agent = self.metadata.get("agent", "codex")
        self.stored = bool(self.metadata and self.metadata.get("storage_format") == FORMAT)
        self.reasonix = agent == "reasonix"
        self.reasonix_identity = None
        if self.stored:
            self.tail = StoredReader(folder)
            self.feed = FEEDS[agent](cwd or ".") if agent != "reasonix" else ReasonixFeed(cwd, source)
            self.diagnostics = None
        elif self.reasonix:
            self.tail = FileTail(source, chunk_size=1024 * 1024, max_record=64 * 1024 * 1024)
            self.feed = ReasonixFeed(cwd, source)
        else:
            self.tail = FileTail(source)
            self.feed = FEEDS[agent](cwd)
        self.errors = 0
        self.problem = None
        self.status = "等待会话事件"
        self.closed = False

    def poll(self):
        if self.problem:
            return []
        mapped = []
        try:
            if self.stored:
                mapped = self.tail.poll()
                manifest = self.tail.manifest
                self.feed.session = UUID(manifest["session_id"]) if manifest.get("session_id") else None
                self.feed.terminal = manifest.get("terminal")
                self.errors = manifest.get("invalid_records", 0)
                self.update_status()
                if lost := manifest.get("dropped_records", 0):
                    self.status += f" · 已轮转 {lost} 条历史"
                return mapped
            if self.folder:
                thread = optional_json(self.folder / "thread.json")
                if thread:
                    self.feed.expected_session = UUID(thread["thread_id"])
                    if self.feed.session and self.feed.expected_session != self.feed.session:
                        raise ValueError("日志会话与采集记录不一致")
            reasonix_metadata = self.reasonix_metadata() if self.reasonix else None
            identity = None
            if reasonix_metadata and isinstance(reasonix_metadata.get("created_at"), str):
                identity = reasonix_metadata["id"], reasonix_metadata["created_at"]
                if self.reasonix_identity and identity != self.reasonix_identity:
                    raise ValueError("Reasonix 会话身份已变更")
            reset, incoming = self.tail.poll()
            if reset:
                if not self.reasonix or not identity or self.reasonix_identity != identity:
                    raise ValueError("源日志被截断或替换")
                self.feed.resume_snapshot()
            if identity:
                self.reasonix_identity = identity
            for raw in incoming:
                try:
                    rows = self.feed.events(raw)
                except (ValueError, UnicodeError):
                    self.errors += 1
                    continue
                if self.feed.conflict:
                    raise ValueError("Reasonix 日志修订不连续" if self.reasonix else "日志中出现其他会话")
                mapped.extend(rows)
            if self.diagnostics and self.feed.session and self.diagnostics.path.is_file():
                reset, messages = self.diagnostics.poll()
                if reset:
                    raise ValueError("诊断日志被截断或替换")
                for raw in messages:
                    if row := self.feed.decode_diagnostic(raw):
                        mapped.append(row)
            self.update_status(reasonix_metadata)
        except FileNotFoundError:
            if self.tail.identity is not None or (self.folder and (self.folder / "exit.json").exists()):
                self.status = "监控中断 · 源日志缺失"
                self.closed = True
            else:
                self.status = "等待日志"
        except (OSError, ValueError, KeyError, TypeError) as error:
            self.problem = str(error)
            self.status = "监控中断 · 日志不可用"
            self.closed = True
        return mapped

    def update_status(self, reasonix_metadata=None):
        if self.stored and not self.tail.caught_up:
            self.closed = False
            self.status = "正在载入会话历史"
            return
        if self.reasonix and not self.stored:
            self.update_reasonix_status(reasonix_metadata)
            return
        exit_record = optional_json(self.folder / "exit.json") if self.folder else None
        terminal = self.feed.terminal
        partial = bool(self.tail.pending or (self.diagnostics and self.diagnostics.pending))
        self.closed = bool(exit_record or terminal)
        if exit_record and exit_record.get("status") != "exited":
            self.status = "采集中断"
        elif terminal == "turn.failed" or (exit_record and exit_record.get("exit_code") != 0):
            self.status = f"会话失败 · {self.feed.agent_name}"
        elif exit_record and terminal != "turn.completed":
            self.status = "会话已退出 · 日志不完整"
        elif terminal == "turn.completed":
            self.status = "会话已结束" if exit_record else "轮次已结束"
        elif self.metadata and self.metadata.get("capture_birth"):
            active = active_process_birth(self.metadata["capture_pid"])
            if active is not None and active != self.metadata["capture_birth"]:
                self.closed = True
                self.status = "采集中断 · 缺少退出记录"
            else:
                self.status = "正在接收" if self.feed.session else "等待会话事件"
        else:
            self.status = "等待后续记录" if self.feed.session else "等待会话事件"

        if self.closed and partial and "日志不完整" not in self.status:
            self.status += " · 末行不完整"
        if self.errors:
            self.status += f" · {self.errors} 行异常"

    def reasonix_metadata(self):
        try:
            metadata = optional_json(journal_sidecar(self.tail.path, ".jsonl.meta"))
        except (OSError, ValueError):
            return None
        if isinstance(metadata, dict) and metadata.get("id") == journal_sidecar(self.tail.path, "").name:
            return metadata
        return None

    def update_reasonix_status(self, metadata):
        self.closed = False
        if not self.tail.caught_up:
            self.status = "正在载入会话历史"
        elif self.tail.pending:
            self.status = "跟踪中 · 等待末行写完"
        else:
            self.status = "跟踪中 · 等待追加"
            if metadata and metadata.get("revision") == self.feed.revision:
                if isinstance(metadata.get("in_flight_turn"), dict):
                    self.status = "轮次进行中 · 跟踪日志"
                elif metadata.get("finished_at"):
                    self.status = "最近轮次已结束 · 跟踪日志"
        if self.errors:
            self.status += f" · {self.errors} 行异常"

    def state_label(self, event, detail):
        if self.closed and event["execution_state"] == "running":
            return "尝试 · 结果未知"
        if self.closed and event["execution_state"] == "proposed" and event["event_type"] == "tool.proposed":
            return "请求 · 结果未知"
        return detail["state"]
