import json
from pathlib import Path
import tempfile
import unittest

from session import Session


def message(key, name, **arguments):
    return {"role": "assistant", "tool_calls": [
        {"id": key, "name": name, "arguments": json.dumps(arguments)}
    ]}


def result(key, name, **fields):
    return {"role": "tool", "tool_call_id": key, "name": name, **fields}


def journal(revision, messages, index=None, version=1):
    record = {"schema_version": version, "type": "replace" if index is None else "append",
              "revision": revision, "base_revision": revision - 1, "messages": messages,
              "created_at": "2026-11-15T05:08:35.0724891Z"}
    if index is not None:
        record["message_index"] = index
    if version == 3:
        record["image_blobs"] = {"stub": "omitted"}
    return json.dumps(record).encode() + b"\n"


class ReasonixObserveTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.path = Path(temporary.name) / "one.events.jsonl"

    def test_partial_record_snapshot_replay_and_unknown_outcome(self):
        first = message("read-1", "read_file", path="docs/reference.md")
        self.path.write_bytes(journal(1, [first]))
        session = Session(self.path, None, agent="reasonix")
        (request, _), = session.poll()
        self.assertIsNone(request["working_directory"])
        self.assertEqual(request["target_paths"][0]["path"], r"docs\reference.md")
        self.assertEqual(request["execution_state"], "proposed")
        second = result("read-1", "read_file", content="tool output may contain private data")
        chunk = journal(2, [second], 1)
        with self.path.open("ab") as stream:
            stream.write(chunk[:-3])
        self.assertEqual(session.poll(), [])
        self.assertIn("末行", session.status)
        with self.path.open("ab") as stream:
            stream.write(chunk[-3:] + journal(3, [first, second]))
        (outcome, detail), = session.poll()
        self.assertEqual(outcome["execution_state"], "unknown")
        self.assertEqual(request["correlation_id"], outcome["correlation_id"])
        self.assertIn("r2/l2/m1", outcome["source"]["source_event_id"])
        self.assertEqual(outcome["timestamp"], "2026-11-15T05:08:35.072+00:00")
        self.assertNotIn("private data", str((outcome, detail)))
        recovered = Session(self.path, None, agent="reasonix").poll()
        self.assertEqual([e["event_id"] for e, _ in recovered], [request["event_id"], outcome["event_id"]])

    def test_typed_outcomes_redaction_and_session_scope(self):
        key_like = "sk-" + "x" * 24
        sample = [
            message("same", "bash", command="Remove-Item -LiteralPath " + key_like),
            result("same", "bash", tool_failure={"blocked": True, "refusalCode": key_like}),
            message("ok", "bash", command="git status"),
            result("ok", "bash", tool_execution={"state": "completed", "exitCode": 0}),
            message("bad", "bash", command="python check.py"),
            result("bad", "bash", tool_execution={"state": "failed", "exitCode": 1}),
            message("path", "write_file", path=key_like, content=key_like),
            result("unknown-id", "bash", tool_execution={"state": "completed", "exitCode": 0}),
        ]
        self.path.write_bytes(journal(1, sample))
        rows = Session(self.path, self.path.parent, agent="reasonix").poll()
        self.assertEqual([e["execution_state"] for e, _ in rows],
                         ["proposed", "denied", "proposed", "succeeded", "proposed", "failed", "proposed"])
        self.assertEqual(rows[1][0]["risk_level"], "high")
        self.assertNotIn(key_like, str(rows))
        self.assertTrue(all(e["policy_decision"] == "not_evaluated" for e, _ in rows))
        other = self.path.with_name("two.events.jsonl")
        other.write_bytes(self.path.read_bytes())
        different = Session(other, None, agent="reasonix").poll()
        self.assertNotEqual(rows[0][0]["event_id"], different[0][0]["event_id"])

    def test_missing_revision_stops_at_prior_evidence(self):
        call = message("prior", "read_file", path="prior.txt")
        self.path.write_bytes(journal(1, [call]) + journal(3, [message("new", "read_file", path="new.txt")], 1))
        session = Session(self.path, None, agent="reasonix")
        self.assertEqual(len(session.poll()), 1)
        self.assertTrue(session.closed)
        self.assertIn("修订不连续", session.problem)



    def test_compaction_keeps_the_same_session_and_does_not_repeat_calls(self):
        call = message("known", "read_file", path="known.txt")
        outcome = result("known", "read_file", content="output omitted")
        self.path.write_bytes(journal(40, [call, outcome]))
        metadata = self.path.with_name("one.jsonl.meta")
        metadata.write_text(json.dumps({"id": "one", "created_at": "stable"}), encoding="utf-8")
        session = Session(self.path, None, agent="reasonix")
        prior = session.poll()
        replacement = self.path.with_name("rewrite.tmp")
        replacement.write_bytes(journal(43, [call, outcome], version=3))
        replacement.replace(self.path)
        self.assertEqual(session.poll(), [])
        self.assertFalse(session.closed)
        self.assertEqual(session.feed.revision, 43)

        with self.path.open("ab") as stream:
            stream.write(journal(44, [message("new", "write_file", path="new.txt")], 2, version=3))
        (new, _), = session.poll()
        rebuilt = Session(self.path, None, agent="reasonix").poll()
        self.assertEqual([e["event_id"] for e, _ in prior] + [new["event_id"]],
                         [e["event_id"] for e, _ in rebuilt])

        replacement.write_bytes(journal(45, [message("alien", "read_file", path="other.txt")]))
        replacement.replace(self.path)
        metadata.write_text(json.dumps({"id": "one", "created_at": "different"}), encoding="utf-8")
        self.assertEqual(session.poll(), [])
        self.assertIn("会话身份", session.problem)


    def test_realistic_delete_chain_keeps_operation_and_outcome_separate(self):
        command = r'cd "D:\Lab Space" && cp backup.txt previous.txt && rm -f -- "scripts/temp.mjs" && ls'
        self.path.write_bytes(journal(1, [
            message("blocked", "bash", command=command),
            result("blocked", "bash", tool_failure={"blocked": True},
                   tool_execution={"state": "not_run", "shell": "git-bash"}),
            message("ok", "bash", command=command),
            result("ok", "bash", tool_execution={"state": "completed", "exitCode": 0}),
            message("unknown", "bash", command="echo next; rm -rf ./stage"),
            result("unknown", "bash", content="isolated fixture output"),
        ]))
        rows = Session(self.path, None, agent="reasonix").poll()
        denied, succeeded, unknown = rows[1], rows[3], rows[5]
        self.assertEqual([e["execution_state"] for e, _ in (denied, succeeded, unknown)],
                         ["denied", "succeeded", "unknown"])
        self.assertEqual(denied[0]["target_paths"],
                         [{"path": r"D:\Lab Space\scripts\temp.mjs", "verification": "lexical",
                           "object_digest": None}])
        self.assertIn("-f（不询问确认）", denied[1]["parameters"])
        self.assertIn("退出码为 0", succeeded[1]["result_note"])
        self.assertIn("未单独核验", succeeded[1]["result_note"])
        self.assertIn("递归", unknown[1]["parameters"])
        self.assertIn("相对目标的实际所在目录未确认。", unknown[1]["unknown"])
        self.assertNotIn(command, str(rows))
        self.assertNotIn("isolated fixture output", str(rows))

    def test_delete_summary_hides_credentials_and_skips_quoted_or_heredoc_text(self):
        marker = "api_key_fictitious123456"
        self.path.write_bytes(journal(1, [
            message("dynamic", "bash", command=f'rm -rf ./safe.tmp "./{marker}.txt" "$TOKEN" ./cache/*.tmp'),
            message("quote", "bash", command="echo 'previously && rm -rf ./safe.tmp'"),
            message("data", "bash", command="cat <<'EOF'\nrm -rf ./safe.tmp\nEOF"),
        ]))
        rows = Session(self.path, None, agent="reasonix").poll()
        self.assertEqual([e["risk_level"] for e, _ in rows], ["high", "unknown", "unknown"])
        self.assertEqual([p["path"] for p in rows[0][0]["target_paths"]], ["safe.tmp"])
        self.assertIn("部分参数或目标无法安全解析，已省略。", rows[0][1]["unknown"])
        for raw in (marker, "$TOKEN", "*.tmp"):
            self.assertNotIn(raw, str(rows))
