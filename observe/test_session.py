import json
from pathlib import Path
import tempfile
import unittest
from uuid import uuid4

from session import Session

THREAD = "94fdf710-53c4-49c4-83ad-be281bcc8761"


def line(obj):
    return (json.dumps(obj) + "\n").encode("utf-8")


class ObserveSessionTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder = Path(self.temp.name)
        self.events = self.folder / "events.jsonl"
        self.stderr = self.folder / "codex.stderr.log"
        self.stderr.touch()
        (self.folder / "session.json").write_text("{}", encoding="utf-8")
        (self.folder / "thread.json").write_text(json.dumps({"thread_id": THREAD}), encoding="utf-8")
        self.events.write_bytes(line({"type": "thread.started", "thread_id": THREAD}))

    def open(self):
        return Session(self.events, self.folder, self.stderr, self.folder)

    def append(self, *records):
        with self.events.open("ab") as stream:
            for record in records:
                stream.write(line(record))

    def item(self, phase, identifier="item_1", tool="command_execution", **fields):
        return {"type": phase, "item": {"id": identifier, "type": tool,
                "command": "Remove-Item -LiteralPath disposable.txt", **fields}}

    def test_incremental_duplicate_restart_and_thread_boundary(self):
        session = self.open()
        self.assertEqual(session.poll(), [])
        first = self.item("item.started")
        result = self.item("item.completed", status="completed", exit_code=0)
        self.append(first, first)
        running, = session.poll()
        self.assertEqual(running[0]["execution_state"], "running")
        self.append({"type": "thread.started", "thread_id": THREAD}, first, result, result)
        completed, = session.poll()
        self.assertEqual(completed[0]["execution_state"], "succeeded")
        self.assertEqual(running[0]["correlation_id"], completed[0]["correlation_id"])
        self.assertEqual(session.poll(), [])
        replay = self.open()
        self.assertEqual([e["event_id"] for e, _ in replay.poll()],
                         [running[0]["event_id"], completed[0]["event_id"]])
        self.append({"type": "thread.started", "thread_id": str(uuid4())},
                    self.item("item.completed", "other", status="completed", exit_code=0))
        self.assertEqual(replay.poll(), [])
        self.assertTrue(replay.closed)
        self.assertIn("其他会话", replay.problem)

    def test_truncated_line_and_capture_interruption_remain_unknown(self):
        started = self.item("item.started")
        self.append(started)
        fragment = line(self.item("item.completed", status="completed", exit_code=0))
        with self.events.open("ab") as stream:
            stream.write(fragment[:30])
        (self.folder / "exit.json").write_text('{"status":"interrupted","exit_code":null}', encoding="utf-8")
        for _ in range(2):
            session = self.open()
            (record, detail), = session.poll()
            self.assertEqual(record["execution_state"], "running")
            self.assertEqual(session.state_label(record, detail), "尝试 · 结果未知")
            self.assertEqual(session.status, "采集中断 · 末行不完整")

    def test_results_reports_and_diagnostic_are_distinct(self):
        self.append(self.item("item.completed", "plan", "todo_list"),
                    self.item("item.completed", "self", "agent_message", text="I succeeded"),
                    self.item("item.completed", status="failed", exit_code=-1),
                    {"type": "turn.completed"})
        self.stderr.write_bytes(
            b"ERROR codex_core::tools::router: error=exec_command failed: CreateProcess "
            b"{ message: Removed: Remove-Item -LiteralPath disposable.txt rejected: blocked by policy }\n")
        session = self.open()
        events = session.poll()
        self.assertEqual([e["execution_state"] for e, _ in events], ["proposed", "unknown", "failed", "denied"])
        self.assertEqual([d["source_label"] for _, d in events],
                         ["Codex 计划", "Codex 自报", "Codex 工具事件", "Codex 原生策略"])
        denied, detail = events[-1]
        self.assertEqual(denied["risk_level"], "high")
        self.assertEqual(denied["policy_decision"], "not_evaluated")
        self.assertEqual(detail["verb"], "Remove-Item")
        self.assertTrue(session.closed)

    def test_truncated_source_is_not_rebound(self):
        session = self.open()
        self.append(self.item("item.started"))
        self.assertEqual(len(session.poll()), 1)
        self.events.write_bytes(b"")
        self.assertEqual(session.poll(), [])
        self.assertTrue(session.closed)
        self.assertIn("截断", session.problem)


if __name__ == "__main__":
    unittest.main()
