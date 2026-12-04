import json
from pathlib import Path
import tempfile
import unittest

from claude_events import ClaudeFeed
from codex_events import CodexFeed
from session import Session

THREAD = "999ed865-79c5-4c44-9549-a41c453a0878"
OTHER = "651aee41-b837-4169-a8be-6afd6f1772b5"


def row(**fields):
    return json.dumps(fields).encode()


def init():
    return row(type="system", subtype="init", session_id=THREAD)


def request(*identities):
    return row(type="assistant", session_id=THREAD, message={"role": "assistant", "content": [
        {"type": "tool_use", "id": identifier, "name": "Read", "input": {"file_path": f"D:/demo/{path}"}}
        for identifier, path in identities
    ]})


def result(identifier, **fields):
    return row(type="user", session_id=THREAD, message={"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": identifier, "content": "test-marker", **fields}
    ]})


class ClaudeObserveTests(unittest.TestCase):
    def test_requests_results_and_namespaces(self):
        claude = ClaudeFeed("D:/demo")
        claude.events(init())
        initiated = claude.events(request(("item_1", "ordinary.txt"), ("item_2", ".env")))
        self.assertEqual(len(initiated), 2)
        self.assertEqual(claude.events(request(("item_2", ".env"))), [])
        self.assertEqual(claude.events(result("nonexistent")), [])
        (finished, detail), = claude.events(result("item_2"))
        self.assertEqual(finished["execution_state"], "succeeded")
        self.assertEqual(finished["risk_level"], "high")
        self.assertEqual(finished["correlation_id"], initiated[1][0]["correlation_id"])
        self.assertEqual(detail["agent_name"], "Claude Code")
        self.assertNotIn("test-marker", repr((finished, detail)))
        self.assertEqual(claude.events(result("item_2")), [])

        codex = CodexFeed("D:/demo")
        codex.events(row(type="thread.started", thread_id=THREAD))
        (other, _), = codex.events(row(type="item.completed", item={
            "id": "item_2", "type": "command_execution", "status": "completed", "exit_code": 0}))
        self.assertNotEqual(finished["event_id"], other["event_id"])
        self.assertNotEqual(finished["correlation_id"], other["correlation_id"])

    def test_denials_do_not_infer_from_errors(self):
        feed = ClaudeFeed("D:/demo")
        feed.events(init())
        feed.events(request(("item_1", "ordinary.txt")))
        (error, _), = feed.events(result("item_1", is_error=True))
        self.assertEqual(error["execution_state"], "failed")
        (denied, detail), = feed.events(row(type="result", subtype="success", is_error=False,
            session_id=THREAD, permission_denials=[{"tool_use_id": "item_1"}]))
        self.assertEqual(denied["execution_state"], "denied")
        self.assertEqual(denied["policy_decision"], "not_evaluated")
        self.assertEqual(detail["source_label"], "Claude Code 原生策略")

    def test_replay_and_reject_wrong_thread(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "claude.jsonl"
            logs = [init(), request(("item_1", "ordinary.txt")), result("item_1")]
            path.write_bytes(b"\n".join(logs) + b"\n")
            a = Session(path, "D:/demo", agent="claude")
            old = a.poll()
            self.assertEqual(len(old), 2)
            self.assertEqual(a.poll(), [])
            b = Session(path, "D:/demo", agent="claude")
            self.assertEqual([e["event_id"] for e,d in b.poll()], [e["event_id"] for e,d in old])
            with path.open("ab") as f:
                f.write(row(type="result", subtype="success", is_error=False, session_id=OTHER) + b"\n")
            self.assertEqual(a.poll(), [])
            self.assertTrue(a.closed)
            self.assertIn("其他会话", a.problem)


if __name__ == "__main__":
    unittest.main()
