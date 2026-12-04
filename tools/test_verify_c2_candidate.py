"""Check C2 adapter equivalence and exact-byte evidence retention without Cargo."""

import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


ADAPTER_PATH = Path(__file__).resolve().with_name("verify_c2_candidate.py")
SPEC = importlib.util.spec_from_file_location("c2_candidate_adapter", ADAPTER_PATH)
ADAPTER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ADAPTER)


class BuildEquivalenceTests(unittest.TestCase):
    def test_real_adapter_preserves_frozen_build(self):
        ADAPTER.verify_build_equivalence()

    def test_changed_build_commands_timeouts_and_assertions_are_rejected(self):
        source = ADAPTER_PATH.read_text(encoding="utf-8")
        original = ADAPTER.PROBE_PATH.read_text(encoding="utf-8")
        changes = [
            ('timeout=240)', 'timeout=241)'),
            ('"cargo", "fetch", "--locked"', '"cargo", "fetch", "--offline"'),
            ('require(version == "0.39.1"', 'require(version == "0.39.2"'),
            ('checksum == entry["checksum"]', 'True'),
            ('len(outputs) == 1 and b"cargo:', 'len(outputs) >= 1 and b"cargo:'),
            ('require(SOURCE_ID.encode("ascii") in source,', 'require(True,'),
        ]
        for old, new in changes:
            with self.subTest(change=old):
                self.assertIn(old, source)
                with self.assertRaises(RuntimeError):
                    ADAPTER.verify_build_equivalence(original, source.replace(old, new))

    def test_frozen_build_drift_is_rejected(self):
        original = ADAPTER.PROBE_PATH.read_text(encoding="utf-8")
        with self.assertRaises(RuntimeError):
            ADAPTER.verify_build_equivalence(
                original.replace('"cargo 1.97.1 "', '"cargo 1.97.2 "'))


class OutputRetentionTests(unittest.TestCase):
    def test_non_utf8_output_is_retained_without_loss(self):
        raw = (b"cargo:warning=cl : warning D9025: "
               + "正在重写选项".encode("gbk")
               + b"\r\ncargo:rustc-link-lib=static=sqlite3\r\n")
        with self.assertRaises(UnicodeDecodeError):
            raw.decode("utf-8")
        with tempfile.TemporaryDirectory(prefix="c2-adapter-test-") as temp:
            root = Path(temp)
            source = root / "output"
            source.write_bytes(raw)
            evidence = root / "evidence"
            evidence.mkdir()
            with patch.object(ADAPTER, "_evidence_dir", evidence):
                result = ADAPTER.retain_cargo_outputs([source])
            self.assertEqual(len(result["cargo_build_outputs"]), 1)
            record = result["cargo_build_outputs"][0]
            self.assertEqual(Path(record["retained_path"]).read_bytes(), raw)
            self.assertEqual(record["bytes"], len(raw))
            self.assertEqual(record["sha256"], hashlib.sha256(raw).hexdigest())
            self.assertEqual(result["wrapper_sha256"],
                             hashlib.sha256(ADAPTER.PROBE_PATH.read_bytes()).hexdigest())
            self.assertEqual(result["adapter_sha256"],
                             hashlib.sha256(ADAPTER_PATH.read_bytes()).hexdigest())
            self.assertEqual(json.loads((evidence / "adapter-provenance.json")
                                       .read_text(encoding="utf-8")), result)

    def test_existing_evidence_is_never_overwritten(self):
        with tempfile.TemporaryDirectory(prefix="c2-adapter-test-") as temp:
            root = Path(temp)
            source = root / "output"
            source.write_bytes(b"first")
            evidence = root / "evidence"
            evidence.mkdir()
            with patch.object(ADAPTER, "_evidence_dir", evidence):
                ADAPTER.retain_cargo_outputs([source])
                source.write_bytes(b"second")
                with self.assertRaises(FileExistsError):
                    ADAPTER.retain_cargo_outputs([source])
            self.assertEqual((evidence / "cargo-build-output-000.raw").read_bytes(), b"first")


if __name__ == "__main__":
    unittest.main()
