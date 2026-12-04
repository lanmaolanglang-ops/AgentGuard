"""Bounded local storage for Observe. Native messages never belong in this format."""
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import time
from uuid import UUID, uuid4

FORMAT = "observe-normalized-v2"
NAMES = {"A01": "Codex", "A02": "Claude Code", "A05": "Reasonix Studio"}
AGENTS = {"codex": "A01", "claude": "A02", "reasonix": "A05"}
TOOLS = {"Read", "file_read", "file_change", "read_file", "write_file", "edit_file",
         "bash", "command_execution", "todo_list", "plan", "agent_message", "update_plan"}
STATES = {"proposed", "running", "succeeded", "failed", "unknown", "denied"}
TYPES = {"tool.proposed", "execution.started", "execution.result", "task.updated"}
ACTIONS = {
    "读取文件": ("日志声明文件读取；文件内容及独立副作用未知。", "读取内容进入上下文后无法靠恢复文件撤回。"),
    "读取疑似敏感配置": ("目标名称具有敏感配置特征，内容没有保存。", "已读取内容无法靠恢复文件撤回。"),
    "修改疑似敏感配置": ("工具声明修改可能包含敏感配置的目标。", "恢复能力取决于备份或版本历史。"),
    "修改文件": ("工具声明文件变更，原有内容可能被覆盖。", "恢复能力取决于备份或版本历史。"),
    "删除文件": ("删除可能移除目标，实际磁盘变化未独立核验。", "无法保证恢复。"),
    "尝试删除文件或目录": ("识别到删除指令，实际磁盘变化未独立核验。", "无法保证恢复。"),
    "请求删除文件或目录": ("识别到删除指令，实际磁盘变化未独立核验。", "无法保证恢复。"),
    "请求预览删除范围": ("识别到预览标志，实际运行范围尚未独立确认。", "实际副作用未知。"),
    "查询文件或目录": ("识别到查询指令，完整调用效果尚未独立确认。", "实际副作用未知。"),
    "Agent 更新计划": ("计划不是执行结果。", "实际副作用未知。"),
    "Agent 自报": ("自报正文不保存，自报不作为独立执行证据。", "实际副作用未知。"),
    "执行 Shell 命令": ("Shell 可能包含多个操作；原始命令不保存。", "实际副作用未知。"),
}
VERBS = {"Read", "Get-Content", "Get-ChildItem", "Get-Location", "Test-Path",
         "Remove-Item", "rm", "rmdir", "del", "git clean"}
LABELS = {"proposed": "工具请求", "running": "工具尝试", "succeeded": "工具返回成功",
          "failed": "工具返回失败", "unknown": "结果未知", "denied": "原生策略拒绝"}
SESSION_NAME = re.compile(r"[0-9a-f]{32}\Z")
SEGMENT_NAME = re.compile(r"events-[0-9]{8}\.jsonl\Z")
MAX_METADATA_BYTES = 64 * 1024
MAX_REPLAY_ROWS = 512
MAX_REPLAY_BYTES = 4 * 1024 * 1024


def utc():
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds")


def timestamp(value):
    if value is None:
        return None
    try:
        parsed = datetime.fromisoformat(value)
        return parsed.astimezone(timezone.utc).isoformat(timespec="milliseconds") if parsed.tzinfo else None
    except (ValueError, TypeError):
        return None


def identity(value):
    return str(UUID(str(value)))


def opaque(value):
    if isinstance(value, str) and re.fullmatch(r"sha256:[0-9a-f]{64}", value):
        return value
    return "sha256:" + hashlib.sha256(str(value).encode("utf-8")).hexdigest()


def safe_record(event, detail):
    """Reconstruct a closed allowlist: arbitrary nested text never survives."""
    agent_id = event["agent_id"]
    if agent_id not in NAMES or event["execution_state"] not in STATES or event["event_type"] not in TYPES:
        raise ValueError("unsupported_observe_event")
    name = NAMES[agent_id]
    event_id, session_id, correlation = (identity(event[k]) for k in ("event_id", "session_id", "correlation_id"))
    source = event["source"]
    instance = identity(source["instance_id"])
    seq = event["ingest_seq"]
    if type(seq) is not int or not 0 <= seq <= 9007199254740991:
        raise ValueError("invalid_observe_sequence")
    risk = event["risk_level"] if event["risk_level"] in {"high", "medium", "unknown"} else "unknown"
    tool = event.get("tool_name") if event.get("tool_name") in TOOLS else "unknown_tool"
    state = event["execution_state"]
    source_id = opaque(source.get("source_event_id"))
    digest = event.get("evidence", [{}])[0].get("artifact_digest") if event.get("evidence") else None
    digest = digest if isinstance(digest, str) and re.fullmatch(r"[0-9a-f]{64}", digest) else None
    safe = {
        "schema_version": "2.0.0", "record_kind": "runtime", "event_id": event_id,
        "agent_id": agent_id, "agent_version": None, "session_id": session_id,
        "parent_session_id": None, "subagent_id": None, "event_type": event["event_type"],
        "timestamp": timestamp(event.get("timestamp")), "received_at": timestamp(event.get("received_at")) or utc(),
        "correlation_id": correlation, "ingest_seq": seq, "tool_name": tool,
        "command": None, "arguments": None, "working_directory": None,
        "target_paths": [], "network_requests": [],
        "principal_snapshot": {"status": "claimed", "reported": {"product": name, "version": None,
            "pid": None, "sid": None}, "os_verified": None, "verifier_instance": None, "verified_at": None},
        "execution_mode": "none", "execution_state": state, "policy_decision": "not_evaluated", "risk_level": risk,
        "capabilities": {"scope_id": instance, "level": "L0", "certificate": None,
            "telemetry_verified": False, "pre_execution_block_verified": False,
            "parameter_binding_verified": False, "single_use_grant_verified": False, "os_isolation_verified": False},
        "grant": None, "broker_instance": None, "prepared_id": None, "semantic_digest": None,
        "operation_digest": None, "decision_id": None,
        "source": {"kind": "adapter", "instance_id": instance, "sequence": seq,
            "invocation_id": correlation, "authenticated": False, "source_event_id": source_id},
        "evidence": [{"evidence_id": event_id, "grade": "E0", "kind": "claimed",
            "description": "客户端日志声明；OS 副作用未独立核验。", "artifact_digest": digest}],
        "missing_fields": ["os_principal", "independent_effect", "target_paths"],
        "redaction": {"profile": "audit-safe-v2", "fields": ["command", "arguments", "tool_output",
            "agent_message", "working_directory", "target_paths", "source_event_id"], "raw_retained": False},
        "extensions": {}, "parent_invocation_id": None, "depth": 0, "provider_id": None,
    }
    action = detail.get("action") if detail.get("action") in ACTIONS else "执行 Shell 命令"
    why, reversible = ACTIONS[action]
    verb = detail.get("verb") if detail.get("verb") in VERBS else None
    explanation = {"action": action, "verb": verb, "why": why, "reversible": reversible,
        "verified": ["选定客户端的结构化记录已解析；这是日志声明。"],
        "unknown": ["进程身份、实际文件对象、磁盘和网络副作用未独立核验。", "路径和自由文本未留存。"],
        "state": LABELS[state], "source_label": name + " 脱敏事件", "agent_name": name}
    return safe, explanation


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n").encode("utf-8")


def atomic_json(path, value):
    staging = path.with_suffix(path.suffix + ".tmp")
    with staging.open("wb") as stream:
        stream.write(json_bytes(value))
        stream.flush()
        os.fsync(stream.fileno())
    staging.replace(path)


def bounded_json(path):
    if not plain(path):
        raise ValueError("linked_capture_metadata")
    with path.open("rb") as stream:
        data = stream.read(MAX_METADATA_BYTES + 1)
    if len(data) > MAX_METADATA_BYTES:
        raise ValueError("capture_metadata_too_large")
    value = json.loads(data)
    if not isinstance(value, dict):
        raise ValueError("invalid_capture_metadata")
    return value


def plain(path):
    return not bool(path.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT) if os.name == "nt" else not path.is_symlink()


class FileLock:
    def __init__(self, path, timeout=3):
        self.stream = path.open("a+b")
        if self.stream.tell() == 0:
            self.stream.write(b"0")
            self.stream.flush()
        deadline = time.monotonic() + timeout
        while True:
            try:
                self.stream.seek(0)
                if os.name == "nt":
                    import msvcrt
                    msvcrt.locking(self.stream.fileno(), msvcrt.LK_NBLCK, 1)
                else:
                    import fcntl
                    fcntl.flock(self.stream.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except OSError:
                if time.monotonic() >= deadline:
                    self.stream.close()
                    raise ValueError("storage_busy") from None
                time.sleep(0.02)

    def close(self):
        if not self.stream.closed:
            self.stream.seek(0)
            if os.name == "nt":
                import msvcrt
                msvcrt.locking(self.stream.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                import fcntl
                fcntl.flock(self.stream.fileno(), fcntl.LOCK_UN)
            self.stream.close()

    def __enter__(self):
        return self

    def __exit__(self, *args):
        self.close()


@dataclass(frozen=True)
class StoragePolicy:
    retention_days: int = 7
    max_session_bytes: int = 16 * 1024 * 1024
    segment_bytes: int = 256 * 1024
    max_root_bytes: int = 256 * 1024 * 1024

    def __post_init__(self):
        if not 1 <= self.retention_days <= 3650:
            raise ValueError("retention_days_out_of_range")
        if not 32768 <= self.max_session_bytes <= 1024 ** 3:
            raise ValueError("session_capacity_out_of_range")
        if not 4096 <= self.segment_bytes <= self.max_session_bytes - 16384:
            raise ValueError("segment_capacity_out_of_range")
        if not self.max_session_bytes <= self.max_root_bytes <= 16 * 1024 ** 3:
            raise ValueError("root_capacity_out_of_range")


def owned_sessions(root):
    for folder in root.iterdir():
        if not SESSION_NAME.fullmatch(folder.name) or not folder.is_dir() or not plain(folder):
            continue
        try:
            metadata_path = folder / "session.json"
            if not plain(metadata_path):
                continue
            metadata = bounded_json(metadata_path)
            if (metadata.get("storage_format") != FORMAT or metadata.get("capture_id") != folder.name
                    or metadata.get("version") != 2):
                continue
            files = list(folder.iterdir())
            allowed = {"session.json", "manifest.json", "exit.json", "writer.lock", "thread.json",
                       "session.json.tmp", "manifest.json.tmp", "exit.json.tmp", "thread.json.tmp"}
            if any(not f.is_file() or not plain(f) or (f.name not in allowed and not SEGMENT_NAME.fullmatch(f.name)) for f in files):
                continue
            created = datetime.fromisoformat(metadata["created_at"]).timestamp()
            yield folder, metadata, files, created
        except (OSError, ValueError, KeyError, TypeError):
            continue


def _cleanup(root, policy, *, reserve=0, selected=None, now=None):
    now = time.time() if now is None else now
    candidates = sorted(owned_sessions(root), key=lambda item: item[3])
    sizes = {p: sum(f.stat().st_size for f in files) for p, _, files, _ in candidates}
    total = sum(sizes.values())
    removed = []
    for folder, _, files, created in candidates:
        expired = now - created > policy.retention_days * 86400
        wanted = selected is not None and folder == selected
        if not (wanted or (selected is None and (expired or total + reserve > policy.max_root_bytes))):
            continue
        try:
            with FileLock(folder / "writer.lock", timeout=0):
                # Live capture holds this lock. Unknown paths or linked files are never removed.
                for path in files:
                    if path.name != "writer.lock":
                        path.unlink()
            (folder / "writer.lock").unlink()
            folder.rmdir()
            total -= sizes[folder]
            removed.append(folder.name)
        except (OSError, ValueError):
            continue
    return {"removed": removed, "remaining_bytes": total}


def cleanup(root, policy, *, selected=None, now=None):
    root = Path(root).absolute()
    if not root.is_dir() or not plain(root):
        raise ValueError("invalid_storage_root")
    root = root.resolve()
    if selected is not None:
        selected = Path(selected).absolute()
        if selected.parent.resolve() != root or not SESSION_NAME.fullmatch(selected.name) or not plain(selected):
            raise ValueError("cleanup_outside_storage_root")
        selected = selected.resolve()
    with FileLock(root / ".observe.lock"):
        return _cleanup(root, policy, selected=selected, now=now)


class SafeCapture:
    def __init__(self, root, agent, policy=None, *, pid=None, birth=None):
        if agent not in AGENTS:
            raise ValueError("unsupported_agent")
        self.policy = policy or StoragePolicy()
        self.root = Path(root).absolute()
        self.root.mkdir(parents=True, exist_ok=True)
        if not plain(self.root):
            raise ValueError("linked_storage_root")
        self.root = self.root.resolve()
        self.folder = self.root / uuid4().hex
        self.closed = False
        with FileLock(self.root / ".observe.lock"):
            _cleanup(self.root, self.policy, reserve=16384)
            if sum(sum(f.stat().st_size for f in fs) for _, _, fs, _ in owned_sessions(self.root)) + 16384 > self.policy.max_root_bytes:
                raise ValueError("storage_capacity_reached")
            self.folder.mkdir()
            self.lock = FileLock(self.folder / "writer.lock")
            self.metadata = {"version": 2, "storage_format": FORMAT, "capture_id": self.folder.name,
                "agent": agent, "workspace": None, "created_at": utc(), "capture_pid": pid,
                "capture_birth": birth, "storage_policy": asdict(self.policy), "raw_retained": False}
            atomic_json(self.folder / "session.json", self.metadata)
            self.manifest = {"format": FORMAT, "capture_id": self.folder.name, "revision": 0,
                "next_sequence": 1, "next_segment": 1, "segments": [], "dropped_records": 0,
                "invalid_records": 0, "diagnostic_records": 0, "session_id": None,
                "terminal": None, "status": "capturing"}
            self.save()

    def save(self):
        self.manifest["revision"] += 1
        atomic_json(self.folder / "manifest.json", self.manifest)

    def state(self, feed, *, invalid=0, diagnostics=0):
        self.manifest["session_id"] = identity(feed.session) if feed.session else None
        self.manifest["terminal"] = feed.terminal if feed.terminal in {"turn.completed", "turn.failed"} else None
        self.manifest["invalid_records"] += invalid
        self.manifest["diagnostic_records"] += diagnostics
        self.save()

    def append(self, event, detail):
        if self.closed:
            raise ValueError("capture_closed")
        event, detail = safe_record(event, detail)
        if event["agent_id"] != AGENTS[self.metadata["agent"]]:
            raise ValueError("capture_agent_mismatch")
        if self.manifest["session_id"] not in (None, event["session_id"]):
            raise ValueError("capture_session_mismatch")
        self.manifest["session_id"] = event["session_id"]
        sequence = self.manifest["next_sequence"]
        data = json_bytes({"format": FORMAT, "sequence": sequence, "event": event, "detail": detail})
        if len(data) > self.policy.segment_bytes:
            raise ValueError("normalized_record_too_large")
        with FileLock(self.root / ".observe.lock"):
            segments = self.manifest["segments"]
            if not segments or segments[-1]["bytes"] + len(data) > self.policy.segment_bytes:
                number = self.manifest["next_segment"]
                self.manifest["next_segment"] += 1
                name = f"events-{number:08}.jsonl"
                (self.folder / name).touch(exist_ok=False)
                segments.append({"name": name, "bytes": 0, "first": sequence, "last": sequence - 1})
            while len(segments) > 1 and (len(segments) > 64 or sum(s["bytes"] for s in segments) + len(data) > self.policy.max_session_bytes - 16384):
                old = segments.pop(0)
                self.manifest["dropped_records"] += old["last"] - old["first"] + 1
                self.save()  # Readers learn the gap before the old segment disappears.
                (self.folder / old["name"]).unlink()
            _cleanup(self.root, self.policy, reserve=len(data) + 8192)
            total = sum(sum(f.stat().st_size for f in fs) for _, _, fs, _ in owned_sessions(self.root))
            if total + len(data) + 8192 > self.policy.max_root_bytes:
                raise ValueError("storage_capacity_reached")
            segment = segments[-1]
            with (self.folder / segment["name"]).open("ab") as stream:
                stream.write(data)
                stream.flush()
                os.fsync(stream.fileno())
            segment["bytes"] += len(data)
            segment["last"] = sequence
            self.manifest["next_sequence"] += 1
            self.save()

    def finish(self, status="exited", exit_code=0, reason=None):
        if self.closed:
            return
        status = status if status in {"exited", "interrupted", "error"} else "error"
        allowed = {None, "keyboard_interrupt", "capture_error", "storage_capacity_reached", "source_conflict", "source_error"}
        reason = reason if reason in allowed else "capture_error"
        try:
            self.manifest["status"] = status
            self.save()
            atomic_json(self.folder / "exit.json", {"status": status,
                "exit_code": exit_code if type(exit_code) is int else None, "reason": reason, "ended_at": utc()})
        finally:
            self.closed = True
            self.lock.close()


class StoredReader:
    def __init__(self, folder):
        self.folder = Path(folder)
        self.path = self.folder / "manifest.json"
        self.manifest = {}
        self.position = 0
        self.offsets = {}
        self.pending = b""
        self.identity = None
        self.caught_up = False

    def poll(self):
        with FileLock(self.folder.parent / ".observe.lock"):
            return self._poll()

    def _poll(self):
        if not plain(self.folder) or not SESSION_NAME.fullmatch(self.folder.name):
            raise ValueError("invalid_capture_folder")
        manifest = bounded_json(self.path)
        if manifest.get("format") != FORMAT or manifest.get("capture_id") != self.folder.name:
            raise ValueError("invalid_capture_manifest")
        for key in ("revision", "next_sequence", "dropped_records"):
            if type(manifest.get(key)) is not int or not 0 <= manifest[key] <= 9007199254740991:
                raise ValueError("invalid_capture_counter")
        if manifest["next_sequence"] < 1 or manifest["dropped_records"] >= manifest["next_sequence"]:
            raise ValueError("invalid_capture_counter")
        segments = manifest.get("segments")
        if not isinstance(segments, list) or len(segments) > 64:
            raise ValueError("invalid_capture_segments")
        if self.manifest and manifest["revision"] < self.manifest["revision"]:
            raise ValueError("capture_manifest_rolled_back")
        segment_names = set()
        expected_first = manifest["dropped_records"] + 1
        for index, segment in enumerate(segments):
            if not isinstance(segment, dict) or set(segment) != {"name", "bytes", "first", "last"}:
                raise ValueError("invalid_capture_segment")
            name = segment["name"]
            if not isinstance(name, str) or not SEGMENT_NAME.fullmatch(name) or name in segment_names:
                raise ValueError("invalid_capture_segment")
            segment_names.add(name)
            if (type(segment["bytes"]) is not int or not 0 <= segment["bytes"] <= 1024 ** 3
                    or type(segment["first"]) is not int or type(segment["last"]) is not int
                    or segment["first"] != expected_first or not segment["first"] - 1 <= segment["last"] < manifest["next_sequence"]
                    or (segment["bytes"] == 0) != (segment["last"] == segment["first"] - 1)
                    or (segment["bytes"] == 0 and index != len(segments) - 1)):
                raise ValueError("invalid_capture_segment_bounds")
            expected_first = segment["last"] + 1
        if expected_first != manifest["next_sequence"]:
            raise ValueError("capture_unexplained_gap")
        rows = []
        read_bytes = 0
        self.caught_up = True
        for segment in segments:
            name = segment["name"]
            path = self.folder / name
            if not plain(path):
                raise ValueError("linked_capture_segment")
            offset = self.offsets.get(name, 0)
            limit = segment["bytes"]
            if type(limit) is not int or not 0 <= limit <= 1024 ** 3 or offset > limit:
                raise ValueError("invalid_segment_length")
            with path.open("rb") as stream:
                stream.seek(offset)
                while stream.tell() < limit:
                    raw = stream.readline(min(1024 * 1024, limit - stream.tell()))
                    if not raw.endswith(b"\n"):
                        raise ValueError("capture_record_incomplete")
                    record = json.loads(raw)
                    seq = record.get("sequence")
                    if (record.get("format") != FORMAT or type(seq) is not int
                            or not segment["first"] <= seq <= segment["last"]):
                        raise ValueError("capture_sequence_invalid")
                    if seq != max(self.position + 1, manifest["dropped_records"] + 1):
                        raise ValueError("capture_unexplained_gap")
                    event, detail = safe_record(record["event"], record["detail"])
                    if event["session_id"] != manifest["session_id"]:
                        raise ValueError("capture_session_mismatch")
                    rows.append((event, detail))
                    self.position = seq
                    read_bytes += len(raw)
                    if len(rows) >= MAX_REPLAY_ROWS or read_bytes >= MAX_REPLAY_BYTES:
                        self.caught_up = self.position == manifest["next_sequence"] - 1
                        break
                self.offsets[name] = stream.tell()
                if stream.tell() == limit and segment["bytes"] and self.position < segment["last"]:
                    raise ValueError("capture_record_missing")
            if not self.caught_up:
                break
        self.offsets = {n: p for n, p in self.offsets.items() if n in segment_names}
        self.manifest = manifest
        self.identity = self.folder.name
        return rows
