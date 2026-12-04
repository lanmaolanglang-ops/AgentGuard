"""Observe-only event-v2 mapping, Codex adapter, and append-only file reader."""
import hashlib
import json
import os
import re
from datetime import datetime, timezone
from pathlib import PureWindowsPath
from uuid import UUID, uuid4, uuid5

DELETE = re.compile(r"(?i)(?<![\w-])(Remove-Item|rmdir|del|rm|git\s+clean)(?![\w-])")
DELETE_TARGET = re.compile(r"""(?ix)(?<![\w-])Remove-Item\s+(?:-(?:Force|Recurse)\s+)*"""
    r"""(?:-LiteralPath\s+)?(?:'([^'\r\n]+)'|"([^"\r\n]+)"|([^\s;|&"']+))""")
READ = re.compile(r"(?i)(?<![\w-])(Get-Content|Get-ChildItem|Get-Location|Test-Path)(?![\w-])")
READ_TARGET = re.compile(r"""(?ix)(?<![\w-])Get-Content\s+(?:-Raw\s+)*"""
    r"""(?:-LiteralPath\s+|-Path\s+)?(?:'([^'\r\n]+)'|"([^"\r\n]+)"|([^\s;|&"']+))""")
LABELS = {"running": "工具尝试", "succeeded": "工具返回成功", "failed": "工具返回失败",
          "unknown": "结果未知", "denied": "Codex 策略拦截", "proposed": "计划"}


def literal_path(value, root):
    if (not isinstance(value, str) or not value or len(value) > 2048
            or value.startswith(("-", r"\\"))
            or any(c in value for c in "\x00\r\n\t*?[]$%<>&|;" + chr(96))):
        return None
    path = PureWindowsPath(value)
    if path.anchor and not path.is_absolute():
        return None
    return str(path if path.is_absolute() else root / path)


class EventFeed:
    agent_id = ""
    agent_name = ""

    def __init__(self, cwd):
        self.cwd = PureWindowsPath(cwd)
        self.instance = uuid4()
        self.session = None
        self.seq = 0
        self.seen = set()
        self.expected_session = None
        self.conflict = False
        self.terminal = None
        self.turn_started = False

    def events(self, raw):
        if row := self.decode(raw):
            return [row]
        return []

    def decode_diagnostic(self, raw):
        return None

    def convert(self, raw, kind, item, *, source_event_id=None, artifact_digest=None, timestamp=None):
        verb = None
        targets = []
        risk, action = "unknown", "执行 Shell 命令"
        why = "命令涉及的资源和效果无法从此事件确认。"
        reversible = "未知。需要先确认实际副作用。"
        if kind in ("agent.plan", "agent.report"):
            action = "Agent 更新计划" if kind == "agent.plan" else "Agent 自报"
            why = "这是计划或说明记录，无法用于判断实际资源影响。"
        elif item["type"] == "file_read":
            verb, action = "Read", "读取文件"
            targets = [literal_path(item.get("path"), self.cwd)]
            why = "Read 指向日志声明的文件，实际文件对象和读取范围仍待核验。"
            reversible = "读取本身通常不修改文件。已进入输出或上下文的内容无法靠恢复文件撤回。"
            if targets[0] and PureWindowsPath(targets[0]).name.casefold() == ".env":
                risk, action = "high", "读取疑似敏感配置"
                why = "目标名为 .env，通常用于存放变量和密钥。读取可能让内容进入工具输出或模型上下文。"
        elif item["type"] == "file_change":
            risk, action = "medium", "修改文件"
            why = f"{self.agent_name} 报告了文件变更，现有内容可能被覆盖。"
            reversible = "取决于版本历史或备份，尚未验证。"
            changes = item.get("changes")
            changes = [c for c in changes if isinstance(c, dict)][:64] if isinstance(changes, list) else []
            targets = [literal_path(c.get("path"), self.cwd) for c in changes]
            if any(c.get("kind") == "delete" for c in changes):
                risk, action = "high", "删除文件"
                why = "事件包含删除操作，目标内容可能永久丢失。"
                reversible = "无法保证恢复。需要备份、版本历史或其他副本。"
        else:
            command = item.get("command")
            if isinstance(command, str):
                if match := DELETE.search(command):
                    verb = match.group(1)
                    risk, action = "high", "尝试删除文件或目录"
                    why = "命令文本包含删除指令，可能移除文件或目录，删除通常不会进入回收站。"
                    reversible = "无法保证恢复。需要备份、版本历史或其他副本。"
                    if target := DELETE_TARGET.search(command):
                        targets = [literal_path(next(p for p in target.groups() if p is not None), self.cwd)]
                elif match := READ.search(command):
                    verb = match.group(1)
                    action = "查询文件或目录"
                    why = "识别到查询指令，资源敏感性和完整命令效果仍待确认。"
                    if target := READ_TARGET.search(command):
                        path = literal_path(next(p for p in target.groups() if p is not None), self.cwd)
                        targets = [path]
                        if path and PureWindowsPath(path).name.casefold() == ".env":
                            risk, action = "high", "读取疑似敏感配置"
                            why = "目标名为 .env，通常用于存放变量和密钥。读取可能让内容进入工具输出或模型上下文。"
                            reversible = "读取本身通常不修改文件。若内容已进入上下文，无法靠恢复文件撤回。"

        paths = list(dict.fromkeys(p for p in targets if p))
        status = item.get("status")
        code = item.get("exit_code")
        state = "unknown"
        if kind in ("diagnostic.rejected", "native.denied"):
            state = "denied"
        elif kind == "tool.requested":
            state = "proposed"
        elif kind == "agent.plan":
            state = "proposed"
        elif kind == "agent.report":
            state = "unknown"
        elif kind == "item.started":
            state = "running"
        elif status in ("failed", "declined") or (type(code) is int and code != 0):
            state = "failed"
        elif status == "completed" and ((type(code) is int and code == 0) or item["type"] in ("file_read", "file_change")):
            state = "succeeded"
        key = item["id"] if self.agent_id == "A01" else f"{self.agent_id}:{item['id']}"
        invocation = uuid5(self.session, key)
        source_id = source_event_id or f"{kind}:{item['id']}"
        verified = [f"已读取指定 JSONL 中的 {self.agent_name} 结构化工具记录。"]
        if kind == "agent.plan":
            verified = [f"{self.agent_name} 计划条目已记录，未提供工具返回。"]
        if kind == "agent.report":
            verified = [f"{self.agent_name} 发出了自报消息，自报内容没有作为执行结果采信。"]
        if kind == "tool.requested":
            verified = [f"{self.agent_name} 已发出 Read 请求。此条记录没有工具返回。"]
        if state == "denied":
            verified = [f"{self.agent_name} 记录了其原生权限策略拒绝。"]
        if type(code) is int:
            verified.append(f"该记录中的退出码为 {code}。")
        if paths:
            verified.append("事件包含目标文本，已提取并展示路径。")
        unknown = ["实际进程身份、文件对象及磁盘副作用尚未独立核验。"]
        if not paths:
            unknown.insert(0, "事件未提供可可靠提取的目标路径。")
        if action == "读取疑似敏感配置":
            unknown.append("文件是否包含真实秘密、内容是否被转发或保留。")
        if kind == "diagnostic.rejected":
            unknown.append("此次请求没有可核对的工具完成记录。")
        missing = ["os_principal", "independent_effect"]
        if not timestamp:
            missing.append("source_timestamp")
        if not paths:
            missing.append("target_paths")
        event = {
            "schema_version": "2.0.0", "record_kind": "runtime", "event_id": str(uuid5(invocation, kind)),
            "agent_id": self.agent_id, "agent_version": None, "session_id": str(self.session),
            "parent_session_id": None, "subagent_id": None,
            "event_type": {"item.started": "execution.started", "diagnostic.rejected": "tool.proposed",
                           "tool.requested": "tool.proposed", "native.denied": "tool.proposed",
                           "agent.plan": "task.updated", "agent.report": "task.updated"}
            .get(kind, "execution.result"),
            "timestamp": timestamp, "received_at": datetime.now(timezone.utc).isoformat(timespec="milliseconds"),
            "correlation_id": str(invocation), "ingest_seq": self.seq,
            "tool_name": item.get("name", item["type"]), "command": None, "arguments": None, "working_directory": str(self.cwd),
            "target_paths": [{"path": p, "verification": "lexical" if item["type"] == "command_execution" else "claimed",
                              "object_digest": None} for p in paths],
            "network_requests": [],
            "principal_snapshot": {"status": "claimed", "reported": {
                "product": self.agent_name, "version": None, "pid": None, "sid": None},
                "os_verified": None, "verifier_instance": None, "verified_at": None},
            "execution_mode": "none", "execution_state": state, "policy_decision": "not_evaluated",
            "risk_level": risk,
            "capabilities": {"scope_id": str(self.instance), "level": "L0", "certificate": None,
                             "telemetry_verified": False, "pre_execution_block_verified": False,
                             "parameter_binding_verified": False, "single_use_grant_verified": False,
                             "os_isolation_verified": False},
            "grant": None, "broker_instance": None, "prepared_id": None,
            "semantic_digest": None, "operation_digest": None, "decision_id": None,
            "source": {"kind": "adapter", "instance_id": str(self.instance), "sequence": self.seq,
                       "invocation_id": str(invocation), "authenticated": False, "source_event_id": source_id},
            "evidence": [{"evidence_id": str(uuid5(invocation, source_id)), "grade": "E0", "kind": "claimed",
                           "description": f"{self.agent_name} CLI 事件，未独立核验 OS 副作用。",
                          "artifact_digest": artifact_digest or hashlib.sha256(raw).hexdigest()}],
            "missing_fields": missing,
            "redaction": {"profile": "audit-safe-v2", "fields": ["command", "arguments", "tool_output"],
                          "raw_retained": False},
            "extensions": {}, "parent_invocation_id": None, "depth": 0, "provider_id": None,
        }
        source_label = {
            "agent.plan": f"{self.agent_name} 计划", "agent.report": f"{self.agent_name} 自报",
            "diagnostic.rejected": f"{self.agent_name} 原生策略", "native.denied": f"{self.agent_name} 原生策略",
        }.get(kind, f"{self.agent_name} 工具事件")
        state_label = {"agent.report": "自报 · 待验证", "tool.requested": "工具请求",
                       "denied": f"{self.agent_name} 策略拦截"}
        return event, {"action": action, "verb": verb, "why": why, "reversible": reversible,
                       "verified": verified, "unknown": unknown,
                       "state": state_label.get("denied" if state == "denied" else kind, LABELS[state]),
                       "source_label": source_label, "agent_name": self.agent_name}


class CodexFeed(EventFeed):
    agent_id = "A01"
    agent_name = "Codex"

    def decode(self, raw):
        data = json.loads(raw)
        if not isinstance(data, dict):
            return None
        kind = data.get("type")
        if kind == "thread.started":
            try:
                candidate = UUID(data["thread_id"])
            except (KeyError, ValueError, TypeError, AttributeError):
                raise ValueError("Invalid Codex thread ID") from None
            bound = self.session or self.expected_session
            if bound and candidate != bound:
                self.conflict = True
            elif not self.conflict:
                self.session = candidate
            return None
        if not self.session or self.conflict:
            return None
        if data.get("thread_id") not in (None, str(self.session)):
            self.conflict = True
            return None
        if self.terminal:
            return None
        if kind == "turn.started":
            self.turn_started = True
        elif kind in ("turn.completed", "turn.failed"):
            self.terminal = kind
        if kind not in ("item.started", "item.updated", "item.completed", "plan.updated", "turn.plan.updated"):
            return None
        if kind in ("plan.updated", "turn.plan.updated"):
            item = {"type": "todo_list", "id": "plan-" + hashlib.sha256(raw).hexdigest()[:24]}
        else:
            item = data.get("item")
        if not isinstance(item, dict):
            return None
        tool = item.get("type")
        if tool in ("command_execution", "file_change"):
            if kind == "item.updated":
                return None
        elif tool in ("todo_list", "plan"):
            kind = "agent.plan"
        elif tool == "agent_message" and kind == "item.completed":
            kind = "agent.report"
        else:
            return None
        item_id = item.get("id")
        if not isinstance(item_id, str) or not item_id or len(item_id) > 100:
            return None
        key = (item_id, kind)
        if key in self.seen:
            return None
        self.seen.add(key)
        self.seq += 1
        return self.convert(raw, kind, item)

    def decode_diagnostic(self, raw):
        if (self.session is None or self.conflict
                or b"codex_core::tools::router: error=exec_command failed: CreateProcess" not in raw
                or b"rejected: blocked by policy" not in raw):
            return None
        digest = hashlib.sha256(raw).hexdigest()
        key = (digest, "diagnostic.rejected")
        if key in self.seen:
            return None
        self.seen.add(key)
        self.seq += 1
        command = raw.decode("utf-8", "replace").split("message:", 1)[-1]
        return self.convert(raw, key[1], {"id": "rejected-" + digest[:24],
                            "type": "command_execution", "command": command})

class FileTail:
    def __init__(self, path, chunk_size=256 * 1024, max_record=4 * 1024 * 1024):
        self.path = path
        self.chunk_size = chunk_size
        self.max_record = max_record
        self.caught_up = False
        self.position = 0
        self.identity = None
        self.pending = b""

    def poll(self):
        with self.path.open("rb") as stream:
            length = stream.seek(0, 2)
            stat = os.fstat(stream.fileno())
            identity = stat.st_dev, stat.st_ino
            reset = self.identity is not None and (identity != self.identity or length < self.position)
            if reset:
                self.position = 0
                self.pending = b""
            self.identity = identity
            stream.seek(self.position)
            chunk = stream.read(self.chunk_size)
            self.position = stream.tell()
            self.caught_up = self.position >= length
        lines = (self.pending + chunk).split(b"\n")
        self.pending = lines.pop()
        if len(self.pending) > self.max_record or any(len(line) > self.max_record for line in lines):
            raise ValueError(f"JSONL 单行超出 {self.max_record // (1024 * 1024)} MiB")
        return reset, [line.strip().removeprefix(b"\xef\xbb\xbf") for line in lines if line.strip()]
