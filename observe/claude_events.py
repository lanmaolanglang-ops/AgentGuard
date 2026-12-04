"""Read Claude Code's print-mode stream-json without touching its session/config files."""
import json
from uuid import UUID

from codex_events import EventFeed


def key_in(data):
    if data.get("type") == "system" and data.get("subtype") == "init":
        return data.get("session_id")
    return None


class ClaudeFeed(EventFeed):
    agent_id = "A02"
    agent_name = "Claude Code"

    def __init__(self, cwd):
        super().__init__(cwd)
        self.requests = {}

    def rows_for(self, raw, kind, block_id, **fields):
        if not isinstance(block_id, str) or not block_id or len(block_id) > 100:
            return []
        key = (block_id, kind)
        if key in self.seen:
            return []
        self.seen.add(key)
        self.seq += 1
        return [self.convert(raw, kind, {"id": block_id, **fields})]

    def events(self, raw):
        row = json.loads(raw)
        if not isinstance(row, dict):
            return []
        kind = row.get("type")
        value = row.get("session_id")
        if value is None:
            return []
        try:
            candidate = UUID(value)
        except (ValueError, TypeError, AttributeError):
            raise ValueError("Invalid Claude Code session ID") from None

        bound = self.session or self.expected_session
        if bound and candidate != bound:
            self.conflict = True
        if self.conflict:
            return []
        if key_in(row):
            self.session = candidate
            return []
        if not self.session or self.terminal:
            return []

        rows = []
        if kind == "result":
            self.terminal = "turn.completed" if row.get("subtype") == "success" and row.get("is_error") is False else "turn.failed"
            denied = row.get("permission_denials")
            for denial in denied if isinstance(denied, list) else []:
                if not isinstance(denial, dict):
                    continue
                tool_id = denial.get("tool_use_id")
                if isinstance(tool_id, str) and tool_id in self.requests:
                    rows.extend(self.rows_for(raw, "native.denied", tool_id, **self.requests[tool_id]))
            return rows

        message = row.get("message")
        if kind not in ("assistant", "user") or not isinstance(message, dict):
            return []
        blocks = message.get("content")
        if not isinstance(blocks, list) or message.get("role") != kind:
            return []
        self.turn_started = True
        for block in blocks:
            if not isinstance(block, dict):
                continue
            block_kind = block.get("type")
            if kind == "assistant" and block_kind == "tool_use" and block.get("name") == "Read":
                tool_id = block.get("id")
                if not isinstance(tool_id, str) or not tool_id or len(tool_id) > 100 or tool_id in self.requests:
                    continue
                payload = block.get("input")
                path = payload.get("file_path") if isinstance(payload, dict) else None
                self.requests[tool_id] = {"type": "file_read", "name": "Read", "path": path}
                rows.extend(self.rows_for(raw, "tool.requested", tool_id, **self.requests[tool_id]))
            elif kind == "user" and block_kind == "tool_result":
                tool_id = block.get("tool_use_id")
                if not isinstance(tool_id, str) or tool_id not in self.requests:
                    continue
                flag = block.get("is_error")
                status = ("failed" if flag is True else "completed"
                          if flag is False or ("is_error" not in block and isinstance(block.get("content"), (list, str)))
                          else None)
                rows.extend(self.rows_for(raw, "item.completed", tool_id, status=status, **self.requests[tool_id]))
            elif kind == "assistant" and block_kind == "text":
                rows.extend(self.rows_for(raw, "agent.report", row.get("uuid") or message.get("id"), type="agent_message"))
        return rows
