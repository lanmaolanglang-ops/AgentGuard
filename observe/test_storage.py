import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from uuid import uuid4

from codex_events import CodexFeed
from launch import capture_command, import_source
from session import Session
from storage import (SafeCapture, StoragePolicy, StoredReader, cleanup, safe_record, atomic_json,
                     MAX_METADATA_BYTES, MAX_REPLAY_ROWS, owned_sessions)

CANARY = "PRIVATE_CANARY_x7a9_never_persist"


def example(index=0, feed=None):
    feed = feed or CodexFeed("D:/" + CANARY)
    if feed.session is None:
        feed.events(json.dumps({"type": "thread.started", "thread_id": str(uuid4())}).encode())
    rows = feed.events(json.dumps({"type": "item.completed", "item": {"type": "command_execution",
        "id": f"call-{index}-{CANARY}", "command": "Remove-Item " + CANARY,
        "status": "completed", "exit_code": 0, "aggregated_output": CANARY}}).encode())
    return rows[0]


class ObserveStorageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="agentguard-observe-test-")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.policy = StoragePolicy(max_session_bytes=64 * 1024, segment_bytes=8 * 1024,
                                    max_root_bytes=256 * 1024)

    def store(self, agent="codex", policy=None):
        store = SafeCapture(self.root, agent, policy or self.policy)
        self.addCleanup(store.finish)
        return store

    def assert_clean_disk(self):
        for path in self.root.rglob("*"):
            if path.is_file():
                self.assertNotIn(CANARY.encode(), path.read_bytes(), path.name)

    def test_closed_projection_discards_every_free_text_channel(self):
        event, detail = example()
        event.update(provider_id=CANARY, tool_name=CANARY, command=CANARY, arguments={"token": CANARY})
        event["extensions"] = {"arbitrary": CANARY}
        detail.update(verb=CANARY, why=CANARY, verified=[CANARY], parameters=CANARY)
        store = self.store()
        store.append(event, detail)
        store.finish()
        self.assert_clean_disk()
        recovered, = StoredReader(store.folder).poll()
        self.assertEqual(recovered[0]["tool_name"], "unknown_tool")
        self.assertIsNone(recovered[0]["working_directory"])
        self.assertFalse(any(v for k, v in recovered[0]["capabilities"].items() if k.endswith("verified")))

    def test_rotation_capacity_incremental_recovery_and_gap_notice(self):
        store = self.store()
        feed = CodexFeed("D:/test")
        reader = StoredReader(store.folder)
        observed = []
        for index in range(40):
            store.append(*example(index, feed))
            observed.extend(reader.poll())
        store.state(feed)
        store.finish()
        self.assertEqual(len(observed), 40)
        self.assertEqual(reader.poll(), [])
        self.assertGreater(store.manifest["dropped_records"], 0)
        self.assertLessEqual(sum(p.stat().st_size for p in store.folder.iterdir()), self.policy.max_session_bytes)
        restored = Session(store.folder / "unused", None, folder=store.folder)
        records = restored.poll()
        self.assertTrue(0 < len(records) < 40)
        self.assertIn("已轮转", restored.status)
        self.assertEqual(restored.poll(), [])
        self.assert_clean_disk()

    def test_cleanup_is_scoped_and_preserves_active_and_legacy_files(self):
        active = self.store()
        done = self.store()
        done.finish()
        legacy = self.root / uuid4().hex
        legacy.mkdir()
        (legacy / "session.json").write_text('{"version":1}', encoding="utf-8")
        (legacy / "events.jsonl").write_text("legacy-data", encoding="utf-8")
        report = cleanup(self.root, self.policy, now=time.time() + 8 * 86400)
        self.assertEqual(report["removed"], [done.folder.name])
        self.assertTrue(active.folder.exists())
        self.assertEqual((legacy / "events.jsonl").read_text(), "legacy-data")
        with self.assertRaises(ValueError):
            cleanup(self.root, self.policy, selected=self.root.parent)

    def test_root_capacity_evicts_only_inactive_safe_capture(self):
        policy = StoragePolicy(max_session_bytes=64 * 1024, segment_bytes=8 * 1024,
                               max_root_bytes=64 * 1024)
        first = self.store(policy=policy)
        feed = CodexFeed("D:/test")
        for i in range(12):
            first.append(*example(i, feed))
        first.finish()
        second = self.store(policy=policy)
        feed2 = CodexFeed("D:/test")
        for i in range(12):
            second.append(*example(i, feed2))
        self.assertFalse(first.folder.exists())
        self.assertLessEqual(sum(p.stat().st_size for p in self.root.rglob("*") if p.is_file()), policy.max_root_bytes)

    def test_corrupt_manifest_and_incomplete_record_stop_replay(self):
        store = self.store()
        store.append(*example())
        store.finish()
        manifest = json.loads((store.folder / "manifest.json").read_text())
        manifest["segments"][0]["name"] = "../outside.jsonl"
        atomic_json(store.folder / "manifest.json", manifest)
        session = Session(store.folder / "unused", None, folder=store.folder)
        self.assertEqual(session.poll(), [])
        self.assertTrue(session.closed)
        self.assertIn("日志不可用", session.status)

    def test_metadata_and_segment_list_are_bounded(self):
        store = self.store()
        store.append(*example())
        store.finish()
        original = (store.folder / "manifest.json").read_bytes()
        (store.folder / "manifest.json").write_bytes(b" " * (MAX_METADATA_BYTES + 1))
        with self.assertRaisesRegex(ValueError, "metadata_too_large"):
            StoredReader(store.folder).poll()
        (store.folder / "manifest.json").write_bytes(original)
        manifest = json.loads(original)
        manifest["segments"] *= 65
        atomic_json(store.folder / "manifest.json", manifest)
        with self.assertRaisesRegex(ValueError, "invalid_capture_segments"):
            StoredReader(store.folder).poll()
        (store.folder / "session.json").write_bytes(b" " * (MAX_METADATA_BYTES + 1))
        self.assertEqual(list(owned_sessions(self.root)), [])
        with self.assertRaisesRegex(ValueError, "metadata_too_large"):
            Session(store.folder / "unused", None, folder=store.folder)

    def test_first_record_gap_and_manifest_missing_range_are_rejected(self):
        store = self.store()
        store.append(*example())
        store.finish()
        segment = store.folder / store.manifest["segments"][0]["name"]
        record = json.loads(segment.read_bytes())
        record["sequence"] = 2
        raw = (json.dumps(record, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
        segment.write_bytes(raw)
        manifest = json.loads((store.folder / "manifest.json").read_bytes())
        manifest["segments"][0]["bytes"] = len(raw)
        atomic_json(store.folder / "manifest.json", manifest)
        with self.assertRaisesRegex(ValueError, "sequence_invalid|unexplained_gap"):
            StoredReader(store.folder).poll()
        manifest["segments"][0].update(first=2, last=2)
        manifest["next_sequence"] = 3
        atomic_json(store.folder / "manifest.json", manifest)
        with self.assertRaisesRegex(ValueError, "segment_bounds"):
            StoredReader(store.folder).poll()

    def test_replay_budget_keeps_session_open_until_history_is_loaded(self):
        policy = StoragePolicy(max_session_bytes=8 * 1024 * 1024, segment_bytes=128 * 1024,
                               max_root_bytes=16 * 1024 * 1024)
        store = self.store(policy=policy)
        feed = CodexFeed("D:/test")
        count = MAX_REPLAY_ROWS + 3
        for index in range(count):
            store.append(*example(index, feed))
        store.finish()
        session = Session(store.folder / "unused", None, folder=store.folder)
        first = session.poll()
        self.assertEqual(len(first), MAX_REPLAY_ROWS)
        self.assertFalse(session.closed)
        self.assertFalse(session.tail.caught_up)
        self.assertEqual(session.status, "正在载入会话历史")
        remaining = session.poll()
        self.assertEqual(len(remaining), 3)
        self.assertTrue(session.closed)
        self.assertTrue(session.tail.caught_up)
        self.assertEqual(session.poll(), [])

    def test_cleanup_rejects_linked_root_before_resolving_target(self):
        store = self.store()
        store.finish()
        link_temp = tempfile.TemporaryDirectory(prefix="agentguard-observe-link-")
        self.addCleanup(link_temp.cleanup)
        link = Path(link_temp.name) / "linked-root"
        if os.name == "nt":
            created = subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(self.root)],
                                     capture_output=True, timeout=5, creationflags=subprocess.CREATE_NO_WINDOW)
            self.assertEqual(created.returncode, 0, created.stderr)
            self.addCleanup(link.rmdir)
        else:
            link.symlink_to(self.root, target_is_directory=True)
            self.addCleanup(link.unlink)
        with self.assertRaisesRegex(ValueError, "invalid_storage_root"):
            cleanup(link, self.policy, now=time.time() + 8 * 86400)
        self.assertTrue(store.folder.exists())

    def test_codex_launcher_process_persists_no_canary_or_native_stream(self):
        store = self.store()
        code = """import json,sys
secret=sys.stdin.read()
def emit(x): print(json.dumps(x),flush=True)
emit({'type':'thread.started','thread_id':'ae167db5-76b7-4d3c-82d0-88de5c7d911d'})
print(secret,file=sys.stderr,flush=True)
emit({'type':'item.completed','item':{'type':'command_execution','id':secret[:50],
 'command':'Remove-Item '+secret,'status':'completed','exit_code':0,'aggregated_output':secret}})
emit({'type':'item.completed','item':{'type':'agent_message','id':'msg','text':secret}})
emit({'type':'turn.completed'})
"""
        result = capture_command(store, self.root, CANARY, [sys.executable, "-B", "-c", code], "codex")
        self.assertEqual(result, 0)
        self.assert_clean_disk()
        self.assertFalse((store.folder / "events.jsonl").exists())
        self.assertFalse((store.folder / "codex.stderr.log").exists())
        session = Session(store.folder / "unused", None, folder=store.folder)
        self.assertEqual(len(session.poll()), 2)
        self.assertEqual(session.status, "会话已结束")

    def test_claude_launcher_process_and_error_text_are_private(self):
        store = self.store("claude")
        code = """import json,sys
secret=sys.stdin.read(); sid='ae167db5-76b7-4d3c-82d0-88de5c7d911d'
def emit(x): print(json.dumps(dict(session_id=sid,**x)),flush=True)
emit({'type':'system','subtype':'init'})
emit({'type':'assistant','message':{'role':'assistant','content':[{'type':'tool_use','id':'r1','name':'Read','input':{'file_path':secret}}]}})
emit({'type':'user','message':{'role':'user','content':[{'type':'tool_result','tool_use_id':'r1','content':secret,'is_error':False}]}})
emit({'type':'result','subtype':'success','is_error':False}); print(secret,file=sys.stderr)
"""
        self.assertEqual(capture_command(store, self.root, CANARY, [sys.executable, "-B", "-c", code], "claude"), 0)
        self.assert_clean_disk()
        self.assertEqual(len(StoredReader(store.folder).poll()), 2)
        error_store = self.store()
        self.assertNotEqual(capture_command(error_store, self.root, CANARY, [str(self.root / CANARY)], "codex"), 0)
        self.assert_clean_disk()

    def test_reasonix_explicit_source_safe_snapshot_recovery(self):
        from test_reasonix_events import journal, message, result
        from reasonix_events import ReasonixFeed
        feed = ReasonixFeed(None, self.root / "fixture.events.jsonl")
        store = self.store("reasonix")
        raw = journal(1, [message("r1", "read_file", path=CANARY), result("r1", "read_file", content=CANARY)])
        for row in feed.events(raw):
            store.append(*row)
        store.state(feed)
        store.finish()
        self.assert_clean_disk()
        session = Session(store.folder / "unused", None, folder=store.folder)
        self.assertEqual(len(session.poll()), 2)
        self.assertTrue(session.closed)

    def test_oversized_native_record_is_discarded_and_next_record_recovers(self):
        store = self.store()
        code = "import sys,json; sys.stdin.read(); print('x'*(1024*1024+20)); print(json.dumps({'type':'thread.started','thread_id':'ae167db5-76b7-4d3c-82d0-88de5c7d911d'})); print(json.dumps({'type':'turn.completed'}))"
        self.assertEqual(capture_command(store, self.root, CANARY, [sys.executable, "-B", "-c", code], "codex"), 0)
        self.assertEqual(store.manifest["invalid_records"], 1)
        self.assert_clean_disk()

    def test_explicit_import_cli_cleanup_and_active_capacity_failure(self):
        source_temp = tempfile.TemporaryDirectory(prefix="agentguard-observe-source-")
        self.addCleanup(source_temp.cleanup)
        source = Path(source_temp.name) / "fixture.jsonl"
        native = [
            {"type": "thread.started", "thread_id": "ae167db5-76b7-4d3c-82d0-88de5c7d911d"},
            {"type": "item.completed", "item": {"type": "agent_message", "id": "m", "text": CANARY}},
            {"type": "turn.completed"},
        ]
        original = "".join(json.dumps(row) + "\n" for row in native).encode()
        source.write_bytes(original)
        self.assertEqual(import_source(self.root, source, self.root, "codex", self.policy, no_window=True), 0)
        self.assertEqual(source.read_bytes(), original)
        self.assert_clean_disk()
        folder, = [p for p in self.root.iterdir() if p.is_dir()]
        command = [sys.executable, "-B", str(Path(__file__).with_name("launch.py")),
                   "--capture-root", str(self.root), "--delete-session", str(folder)]
        process = subprocess.run(command, capture_output=True, timeout=10, creationflags=subprocess.CREATE_NO_WINDOW)
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertFalse(folder.exists())
        policy = StoragePolicy(max_session_bytes=64 * 1024, segment_bytes=8 * 1024, max_root_bytes=64 * 1024)
        one, two = self.store(policy=policy), self.store(policy=policy)
        feed1, feed2 = CodexFeed("D:/test"), CodexFeed("D:/test")
        with self.assertRaisesRegex(ValueError, "storage_capacity_reached"):
            for index in range(50):
                one.append(*example(index, feed1))
                two.append(*example(index, feed2))
        self.assertTrue(one.folder.exists() and two.folder.exists())


if __name__ == "__main__":
    unittest.main()
