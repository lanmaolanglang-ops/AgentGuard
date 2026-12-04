"""In-memory packaging boundary checks; never create a release package."""
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from tools import package_completion as package


def archive_of(files):
    target = io.BytesIO()
    with ZipFile(target, "w") as archive:
        for name, data in files.items():
            archive.writestr(name, data)
        archive.writestr("SHA256SUMS", "".join(f"{package.digest(data)}  {name}\n" for name, data in files.items()))
    target.seek(0)
    return ZipFile(target)


class PackagingBoundaries(unittest.TestCase):
    def test_only_clean_exact_head_full_pass_is_eligible(self):
        head = "a" * 40
        good = {"result": "PASS", "dirty": False, "head": head,
                "gates": {name: {"result": "PASS"} for name in package.REQUIRED_GATES},
                "historical_wrappers": {"result": "PASS"}, "clean_room": {"result": "PASS", "head": head}}
        package.validate_summary(good, head)
        for changes in ({"result": "DEVELOPMENT PASS"}, {"dirty": True},
                        {"head": "b" * 40}, {"gates": {}}, {"historical_wrappers": "NOT RUN"},
                        {"clean_room": {"result": "PASS", "head": "b" * 40}}):
            with self.assertRaises(RuntimeError):
                package.validate_summary({**good, **changes}, head)

    def test_archive_traversal_and_windows_aliases_are_rejected(self):
        for name in ("../x", "/x", "C:/x", "a\\x", "a/../x", "a//x", "./x", "x:stream",
                     "AUX.json", "folder/NUL", "a./x", "a /x", "file?.json"):
            with self.subTest(name=name), self.assertRaises(RuntimeError):
                package.safe_name(name)
        data = io.BytesIO()
        with ZipFile(data, "w") as archive:
            archive.writestr("Facts.json", "{}")
            archive.writestr("facts.json", "{}")
        data.seek(0)
        with ZipFile(data) as archive, self.assertRaises(RuntimeError):
            package.archive_index(archive)

    def test_manifest_must_cover_all_bytes(self):
        with archive_of({"summary.json": b"{}"}) as archive:
            self.assertEqual(len(package.checked_manifest(archive, package.archive_index(archive))), 1)
        data = io.BytesIO()
        with ZipFile(data, "w") as archive:
            archive.writestr("summary.json", b"tampered")
            archive.writestr("SHA256SUMS", f"{'a' * 64}  summary.json\n")
        data.seek(0)
        with ZipFile(data) as archive, self.assertRaises(RuntimeError):
            package.checked_manifest(archive, package.archive_index(archive))

    def test_runtime_stores_keys_and_raw_captures_are_excluded(self):
        for name in ("session/core.json", "any/ledger.sqlite3-wal", "keys/private.key",
                     "captures/output.json", "raw/events.json", "target/debug/x.exe", ".env"):
            self.assertTrue(package.private_name(name), name)
        self.assertFalse(package.private_name("observe/storage.py"))
        self.assertFalse(package.private_name("docs/audits/synthetic-tests.log"))

    def test_core_ui_and_gui_core_hashes_must_match(self):
        core_hash, ui_hash = "a" * 64, "b" * 64
        process = {"status": "PASS", "exe_sha256": core_hash, "checks": [{"status": "PASS"}],
                   "real_agents_tested": False, "os_isolation_verified": False}
        files = {"core-processes/summary.json": json.dumps(process).encode(),
                 "product-gui/tests.json": b'{"result":"PASS","contract_only":false}',
                 "product-gui/native.json": b'{"result":"PASS"}',
                 "product-gui/native-binaries.json": json.dumps([
                     {"path": "C:\\test\\agentguard-core.exe", "sha256": core_hash},
                     {"path": "C:\\test\\agentguard-desktop.exe", "sha256": ui_hash}]).encode()}
        manifest = {"core-processes/bin/agentguard-core.exe": core_hash}
        with archive_of(files) as archive, patch.object(package, "sha", side_effect=[core_hash, ui_hash]):
            package.validate_binaries(archive, manifest, Path("core"), Path("ui"))
        with archive_of(files) as archive, patch.object(package, "sha", side_effect=["c" * 64, ui_hash]), self.assertRaises(RuntimeError):
            package.validate_binaries(archive, manifest, Path("core"), Path("ui"))

    def test_filtered_evidence_retains_original_and_derived_digests(self):
        with tempfile.TemporaryDirectory(prefix="agentguard-package-test-") as temp:
            root = Path(temp)
            source, output = root / "original.zip", root / "selected.zip"
            files = {"summary.json": b'{"result":"PASS"}', "facts.json": b"{}",
                     "session/core.json": b"private", "agent-stdout.log": b"raw",
                     "core-processes/bin/agentguard-core.exe": b"binary"}
            with ZipFile(source, "w") as archive:
                for name, data in files.items():
                    archive.writestr(name, data)
                archive.writestr("SHA256SUMS", "".join(f"{package.digest(data)}  {name}\n" for name, data in files.items()))
            original_sha = package.sha(source)
            report = package.filtered_evidence(source, output, "a" * 40, original_sha)
            self.assertEqual(report["included"], 2)
            self.assertEqual(report["excluded"], 3)
            self.assertNotEqual(original_sha, report["sha256"])
            with ZipFile(output) as archive:
                facts = json.loads(archive.read("PACKAGED-EVIDENCE.json"))
                self.assertEqual(facts["original_evidence_sha256"], original_sha)
                package.checked_manifest(archive, package.archive_index(archive))


if __name__ == "__main__":
    unittest.main()
