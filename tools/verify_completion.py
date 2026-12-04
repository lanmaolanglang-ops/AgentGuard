"""Windows integration gates, preserving the complete historical G0/S1 checks.

The historical phase wrappers remain byte-for-byte unchanged. Their isolated
change-scope and nested-lock checks cannot describe a multi-module workspace;
this entry replaces those checks with workspace pins, frozen inputs, named
regressions and the same independent database/rollback evidence.
"""
from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import tomllib
import uuid
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
S1 = "39f4da80aeb6"
D = "4a1e900d71b3f197f2f2763816fa98800ce93feb"
G0 = "8c2a026468e05b352e4e3ed9de1db3dcc3ce8743"
I04 = "5f17822"
FIRST = "76c5df1"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
SQLITE_FLAGS = "-USQLITE_ENABLE_LOAD_EXTENSION -DSQLITE_OMIT_LOAD_EXTENSION"


def require(value, message):
    if not value:
        raise RuntimeError(message)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git(*args, cwd=ROOT):
    return subprocess.check_output(["git", *args], cwd=cwd)


def pins(text):
    return {(p["name"], p["version"], p["source"], p["checksum"])
            for p in tomllib.loads(text)["package"] if "source" in p}


def load_s1():
    spec = importlib.util.spec_from_file_location("accepted_s1_gates", ROOT / "tools/verify_i06_s.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def frozen_inputs():
    paths = ["docs/p0", "docs/p0.1", "protocol", "probes/i05-c2",
             "requirements-ci.lock", "tools/verify_g0.py", "tools/verify_i06_s.py",
             "tools/verify_i06_d.py", "tools/verify_i05_ledger.py",
             "tools/inspect_i06_s.py", "crates/ledger/.cargo/config.toml",
             "crates/ledger/migrations"]
    files = git("ls-tree", "-r", "--name-only", S1, "--", *paths).decode().splitlines()
    for name in files:
        require((ROOT / name).is_file(), f"missing frozen input: {name}")
    # Match the historical wrappers' Git-content comparison for text sources;
    # frozen design bytes are checked independently by tools/baseline.py.
    git("diff", "--exit-code", S1, "--", *files)
    for revision, tests in ((S1, ("crates/ledger/src/tests.rs", "crates/ledger/src/g0_tests.rs",
                                  "crates/ledger/src/store/s_tests.rs", "crates/typed-authorization/src/tests.rs",
                                  "crates/protocol/tests/contracts.rs")),
                            (I04, ("crates/policy/src/tests.rs",))):
        git("diff", "--exit-code", revision, "--", *tests)
    return {"files": len(files), "baseline": git("rev-parse", S1).decode().strip()}


def archives():
    index = json.loads((ROOT / "evidence/historical/index.json").read_text(encoding="utf-8"))
    for row in index["archives"]:
        path = ROOT / row["path"]
        require(sha(path) == row["sha256"], f"historical archive digest mismatch: {path.name}")
        with ZipFile(path) as archive:
            require(archive.testzip() is None, f"archive CRC failure: {path.name}")
            for name in archive.namelist():
                if name.endswith("SHA256SUMS"):
                    prefix = name[:-len("SHA256SUMS")]
                    for line in archive.read(name).decode().splitlines():
                        expected, relative = line.split("  ", 1)
                        require(hashlib.sha256(archive.read(prefix + relative)).hexdigest() == expected,
                                f"historical member digest mismatch: {relative}")
            if path.name == "audit-2026-12-04.zip":
                for name in archive.namelist():
                    require((ROOT / "docs/audits/2026-12-04" / name).read_bytes() == archive.read(name),
                            f"audit checkout bytes differ from original: {name}")
    return index["archives"]


def package_provenance(metadata):
    current = pins((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    accepted = set()
    for path in ("Cargo.lock", "crates/ledger/Cargo.lock", "crates/typed-authorization/Cargo.lock"):
        accepted |= pins(git("show", f"{S1}:{path}").decode())
    require(current == accepted, "workspace registry pins differ from accepted lock union")
    lock = {(name, version): (source, checksum) for name, version, source, checksum in current}
    checked = []
    sqlite = None
    for package in metadata["packages"]:
        if package["source"] is None:
            continue
        name, version = package["name"], package["version"]
        source, checksum = lock[name, version]
        require(source == package["source"] == REGISTRY, f"unreviewed registry: {name}")
        folder = Path(package["manifest_path"]).parent
        artifact = folder.parents[2] / "cache" / folder.parent.name / f"{name}-{version}.crate"
        require(sha(artifact) == checksum, f"crate archive checksum failure: {name}")
        scripts = {Path(target["src_path"]).name: sha(Path(target["src_path"]))
                   for target in package["targets"] if "custom-build" in target["kind"]}
        checked.append({"name": name, "version": version, "checksum": checksum,
                        "build_scripts_sha256": scripts})
        if name == "libsqlite3-sys":
            require(version == "0.39.1", "SQLite binding version changed")
            sqlite = hashlib.sha3_256((folder / "sqlite3/sqlite3.c").read_bytes()).hexdigest()
            require(sqlite == "e2b869d3003b33c942b7dd7063604fbc53553e1b66609570df39b9b7b558ee81",
                    "SQLite amalgamation changed")
            require(scripts.get("build.rs") == "769b31370a41aa722e1d5a530012432c985bb142eab34d095481ffd1a3436e1b",
                    "SQLite build script changed")
    require(len(checked) == len(current), "not every locked package was verified")
    require(sqlite is not None, "SQLite provenance missing")
    config = tomllib.loads((ROOT / ".cargo/config.toml").read_text(encoding="utf-8"))
    require(config["env"]["LIBSQLITE3_FLAGS"] == {"value": SQLITE_FLAGS, "force": True},
            "root SQLite compile policy missing")
    return {"registry_packages": len(checked), "packages": checked,
            "sqlite_amalgamation_sha3_256": sqlite, "sqlite_flags": SQLITE_FLAGS}


def historical_tests(log, evidence_log):
    groups = (
        ("I04", I04, "crates/policy/src/tests.rs", "tests::", 10),
        ("I05", G0, "crates/ledger/src/tests.rs", "tests::", 19),
        ("G0", G0, "crates/ledger/src/g0_tests.rs", "tests::g0::", 8),
        ("I06-D", D, "crates/typed-authorization/src/tests.rs", "tests::", 24),
        ("protocol", FIRST, "crates/protocol/tests/contracts.rs", "", 14),
        ("S1", S1, "crates/ledger/src/store/s_tests.rs", "store::s::tests::", 26),
    )
    result = {}
    for label, revision, path, prefix, expected_count in groups:
        source = git("show", f"{revision}:{path}").decode()
        names = re.findall(r"(?m)^#\[test\]\s+fn (\w+)\(", source)
        require(len(names) == expected_count, f"historical test inventory changed: {label}")
        for name in names:
            require(re.search(rf"(?m)^test {re.escape(prefix + name)} \.\.\. ok$", log),
                    f"historical test missing or not passed: {label}/{name}")
            require(re.search(rf"(?m)^test {re.escape(prefix + name)} \.\.\. ok$", evidence_log),
                    f"historical evidence test missing or not passed: {label}/{name}")
        result[label] = {"passed": len(names), "names": names, "baseline": revision}
    observed = set(re.findall(r"(?m)^EVIDENCE (G0[abc]-\d\d) ", evidence_log))
    expected = {f"G0{group}-{i:02}" for group, count in (("a", 10), ("b", 12), ("c", 14))
                for i in range(1, count + 1)}
    require(observed == expected, "G0 36-case evidence incomplete")
    require(len(re.findall(r"(?m)^EVIDENCE AT45 fault=", evidence_log)) == 7, "seven G0 crash points missing")
    for marker in ("database_pairs=64 legal=15 rejected=49", "recursive=1 trusted_schema=0",
                   "omit=1 enable=0 load_function=missing", "G0-migration 2->3",
                   "G0-migration-invalid", "G0-before version=3.54.1"):
        require(marker in evidence_log, f"historical evidence missing: {marker}")
    return {"groups": result, "g0_cases": sorted(observed), "g0_crash_points": 7}


def ui_package_provenance(metadata):
    root = ROOT / "docs/p1-a/completion/evidence/ui-supply-chain"
    manifest = json.loads((root / "SHA256SUMS.json").read_text(encoding="utf-8"))
    expected_names = {entry["file"] for entry in manifest}
    require(expected_names == {p.name for p in root.iterdir() if p.is_file() and p.name != "SHA256SUMS.json"},
            "UI supply-chain evidence manifest is incomplete")
    for entry in manifest:
        require(Path(entry["file"]).name == entry["file"] and sha(root / entry["file"]) == entry["sha256"],
                "UI supply-chain evidence changed")
    cargo = json.loads((root / "cargo-inventory.json").read_text(encoding="utf-8"))
    npm = json.loads((root / "npm-inventory.json").read_text(encoding="utf-8"))
    review = json.loads((root / "review-metadata.json").read_text(encoding="utf-8"))
    require(sha(ROOT / "ui/src-tauri/Cargo.lock") == cargo["lock_sha256"], "UI Rust lock differs from reviewed lock")
    require(sha(ROOT / "ui/src-tauri/Cargo.toml") == cargo["manifest_sha256"], "UI Rust manifest differs from review")
    require(sha(ROOT / "ui/package-lock.json") == npm["package_lock_sha256"], "UI npm lock differs from review")
    require(sha(ROOT / "ui/package.json") == npm["package_json_sha256"], "UI npm manifest differs from review")
    current = pins((ROOT / "ui/src-tauri/Cargo.lock").read_text(encoding="utf-8"))
    reviewed = {(p["name"], p["version"], p["source"], p["lock_checksum"])
                for p in cargo["packages"] if p["source"] is not None}
    require(current == reviewed, "UI Rust inventory does not cover the exact lock")
    cargo_packages = {(p["name"], p["version"]): p for p in cargo["packages"] if p["source"] is not None}
    checked_crates = 0
    for package in metadata["packages"]:
        if package["source"] is None:
            continue
        entry = cargo_packages[package["name"], package["version"]]
        require(package["source"] == entry["source"] == REGISTRY, "unreviewed UI Rust registry")
        folder = Path(package["manifest_path"]).parent
        archive = folder.parents[2] / "cache" / folder.parent.name / f"{package['name']}-{package['version']}.crate"
        require(sha(archive) == entry["lock_checksum"], "UI crate archive checksum failure")
        for script in entry["build_scripts"]:
            require(sha(folder / script["file"]) == script["sha256"], "UI build script changed")
        checked_crates += 1
    require(checked_crates == len(current), "not every UI locked crate was verified")
    locked_npm = json.loads((ROOT / "ui/package-lock.json").read_text(encoding="utf-8"))["packages"]
    require(set(locked_npm) - {""} == {p["path"] for p in npm["packages"]}, "npm inventory does not cover exact lock")
    installed = 0
    for package in npm["packages"]:
        lock = locked_npm[package["path"]]
        require((lock["version"], lock["resolved"], lock["integrity"]) ==
                (package["version"], package["resolved"], package["integrity"]), "npm inventory binding changed")
        require(package["registry_host"] == "registry.npmjs.org" and package["integrity"].startswith("sha512-"),
                "unreviewed npm source or missing integrity")
        folder = ROOT / "ui" / package["path"]
        if not (folder / "package.json").is_file():
            require(package["optional"] and not package["installed"], "required reviewed npm package missing")
            continue
        require(package["installed"] and sha(folder / "package.json") == package["manifest_sha256"],
                "installed npm package differs from review")
        for binary in package["native_files"]:
            require(sha(folder / binary["path"]) == binary["sha256"], "npm native binary differs from review")
        installed += 1
    cargo_audit = json.loads((root / "cargo-audit.json").read_text(encoding="utf-8"))
    npm_audit = json.loads((root / "npm-audit.json").read_text(encoding="utf-8-sig"))
    require(cargo_audit["vulnerabilities"]["count"] == 0 and not cargo_audit["settings"]["ignore"],
            "UI Rust advisory review has unresolved vulnerabilities or ignored findings")
    require(npm_audit["metadata"]["vulnerabilities"]["total"] == 0, "UI npm advisory review has unresolved vulnerabilities")
    warnings = cargo_audit["warnings"]
    require(set(warnings) == {"unmaintained"} and len(warnings["unmaintained"]) == 1,
            "UI Rust warning inventory differs from review")
    require(warnings["unmaintained"][0]["advisory"]["id"] == "RUSTSEC-2026-0543" and review["chrono_windows_active"] is False,
            "UI maintenance warning disposition changed")
    return {"rust_packages": checked_crates, "npm_locked_packages": len(npm["packages"]),
            "npm_installed_packages": installed, "evidence_manifest_sha256": sha(root / "SHA256SUMS.json"),
            "reviewed_utc": review["reviewed_utc"], "advisory_database_commit": review["database_commit"],
            "rust_warnings": warnings, "known_vulnerabilities_at_review": 0,
            "chronology": review["chronology"], "fresh_online_advisory_scan": False}


def package_evidence(out, summary):
    (out / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    files = sorted(p for p in out.rglob("*") if p.is_file() and p.name != "SHA256SUMS")
    manifest = out / "SHA256SUMS"
    manifest.write_text("".join(f"{sha(p)}  {p.relative_to(out).as_posix()}\n" for p in files), encoding="utf-8")
    archive = out.with_suffix(".zip")
    with ZipFile(archive, "w", compression=ZIP_DEFLATED) as handle:
        for path in [*files, manifest]:
            handle.write(path, path.relative_to(out).as_posix())
    archive.with_suffix(".zip.sha256").write_text(f"{sha(archive)}  {archive.name}\n", encoding="utf-8")
    print(f"Evidence: {archive}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--allow-dirty", action="store_true", help="development evidence only; never a release gate")
    parser.add_argument("--historical", action="store_true", help="also rerun original full S1/D/G0 wrappers on accepted commits")
    parser.add_argument("--clean-room", action="store_true", help="rerun this entry in a new detached checkout of the same commit")
    args = parser.parse_args()
    head = git("rev-parse", "HEAD").decode().strip()
    out = ROOT / ".work/completion" / f"{head[:12]}-{uuid.uuid4().hex[:8]}"
    out.mkdir(parents=True)
    environment = dict(os.environ, PYTHONUTF8="1", CARGO_NET_OFFLINE="true",
                       AG_S1_PYTHON=sys.executable, AG_S1_OBSERVATIONS=str(out / "observations"))
    # The original runner keeps canonical per-test results. A separate
    # --show-output run groups successful diagnostics without interleaving them
    # into another test's result line; no original wrapper or test is changed.
    environment.pop("RUST_TEST_NOCAPTURE", None)
    summary = {"result": "FAIL", "head": head, "scope": "integrated synthetic engineering; no real-agent certification",
               "historical_wrappers": "NOT RUN", "clean_room": "NOT RUN", "gates": {}}
    summary["ci_environment"] = {"observed": os.environ.get("GITHUB_ACTIONS") == "true",
                                 "external_run_conclusion_verified": False,
                                 **{key: os.environ.get(variable) for key, variable in (
                                     ("run_id", "GITHUB_RUN_ID"), ("attempt", "GITHUB_RUN_ATTEMPT"),
                                     ("repository", "GITHUB_REPOSITORY"), ("workflow", "GITHUB_WORKFLOW"),
                                     ("sha", "GITHUB_SHA"))}}

    def gate(name, command, cwd=ROOT, timeout=1800, process_env=environment):
        start = time.monotonic()
        completed = subprocess.run(command, cwd=cwd, env=process_env, capture_output=True,
                                   text=True, encoding="utf-8", errors="replace", timeout=timeout)
        log = out / f"{name}.log"
        log.write_text(completed.stdout + "\n" + completed.stderr, encoding="utf-8")
        status = "PASS" if completed.returncode == 0 else "FAIL"
        summary["gates"][name] = {"result": status, "command": command, "cwd": str(cwd),
                                  "elapsed_seconds": round(time.monotonic() - start, 3), "log": log.name}
        print(f"{status} {name}", flush=True)
        require(completed.returncode == 0, f"{name} exited {completed.returncode}; see {log}")
        return completed.stdout

    try:
        require(os.name == "nt", "Windows x64 integration runner required")
        require(sys.version_info[:3] == (3, 14, 6), "Python 3.14.6 required")
        require(not os.environ.get("GITHUB_SHA") or os.environ["GITHUB_SHA"] == head, "CI SHA mismatch")
        status = git("status", "--porcelain").decode()
        require(args.allow_dirty or not status.strip(), "commit the candidate before full verification")
        summary["dirty"] = bool(status.strip())
        (out / "git-status.txt").write_text(status, encoding="utf-8")
        require(not any(value for name, value in os.environ.items()
                        if name.upper().startswith(("CFLAGS", "CC_", "LIBSQLITE3_", "SQLITE3_", "SQLITE_MAX_"))
                        or name.upper() in {"CL", "_CL_", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_TARGET_DIR"}),
                "unexpected external compiler/SQLite/target override")
        summary["frozen_inputs"] = frozen_inputs()
        summary["historical_archives"] = archives()
        gate("ancestry-s1", ["git", "merge-base", "--is-ancestor", S1, head])
        gate("ancestry-i04", ["git", "merge-base", "--is-ancestor", I04, head])
        metadata = json.loads(gate("workspace-metadata", ["cargo", "metadata", "--locked", "--offline", "--format-version", "1"]))
        summary["supply_chain"] = package_provenance(metadata)
        summary["workspace"] = [p["name"] for p in metadata["packages"] if p["id"] in metadata["workspace_members"]]
        required = {"agentguard-core", "agentguard-protocol", "agentguard-synthetic-policy", "agentguard-synthetic-ledger", "agentguard-typed-authorization", "agentguard-audit"}
        require(required <= set(summary["workspace"]), "an integrated module is absent from the root workspace")

        # The original first-batch runner now builds/lints/tests the whole workspace.
        # Keep its normal captured output for exact historical test attribution.
        gate("workspace-and-first-batch", [sys.executable, "-B", "tools/ci.py"])
        shutil.copytree(ROOT / ".work/ci", out / "first-batch")
        first = json.loads((out / "first-batch/summary.json").read_text(encoding="utf-8"))
        require(first["passed"] == 10 and first["failed"] == 0 and first["all_expected_checks_ran"], "first-batch gate missing")
        for name, expected in (("python-tests", "Ran 17 tests"), ("windows-ipc", "Ran 13 tests")):
            require(expected in (out / f"first-batch/{name}.log").read_text(encoding="utf-8"), f"missing first-batch tests: {name}")
        log = (out / "first-batch/rust-tests.log").read_text(encoding="utf-8")
        evidence_log = gate("workspace-evidence", ["cargo", "test", "--workspace", "--locked", "--offline", "--", "--show-output"])
        summary["historical_regressions"] = historical_tests(log, evidence_log)
        links = list((ROOT / "target/debug/build").glob("libsqlite3-sys-*/output"))
        require(links and all(b"cargo:rustc-link-lib=static=sqlite3" in p.read_bytes() for p in links), "SQLite static link evidence missing")
        summary["sqlite_static_link_outputs"] = [{"path": str(p.relative_to(ROOT)), "sha256": sha(p)} for p in links]
        gate("sqlite-crate-directory-entry", ["cargo", "test", "--locked", "--offline", "-p",
             "agentguard-synthetic-ledger", "--lib", "tests::sqlite_build_omits_extension_loading_and_enforces_writer_pragmas",
             "--", "--exact", "--nocapture"], cwd=ROOT / "crates/ledger")
        references = json.loads(gate("six-domains", [sys.executable, "-B", "-m", "tools.check_i06_d_reference"]))
        require(len(references["domains"]) == 6 and references["rust_check"] in evidence_log, "six-domain evidence missing")
        summary["six_domains"] = references
        vectors = json.loads(gate("frozen-vectors", [sys.executable, "-B", "-m", "tools.check_crypto"]))
        require(vectors["vectors"] == 21 and vectors["python_mismatches"] == vectors["node_mismatches"] == 0, "frozen cross-language vectors failed")

        s1 = load_s1()
        paths = sorted((out / "observations").glob("F*.json"))
        observations = [(p, json.loads(p.read_text(encoding="utf-8"))) for p in paths]
        s1.report_schema(out, observations)
        # A short sibling path avoids nested build-path limits and cannot
        # inherit the candidate Cargo configuration.
        baseline = ROOT.parent / f"AGD-{head[:8]}"
        if not baseline.exists():
            gate("baseline-checkout", ["git", "worktree", "add", "--detach", str(baseline), D])
        require(git("rev-parse", "HEAD", cwd=baseline).decode().strip() == D, "wrong rollback baseline")
        require(not git("status", "--porcelain", cwd=baseline).strip(), "dirty rollback baseline")
        s1.old_writer_probe(baseline, out, gate, observations)
        matrix = {}
        for index in range(1, 25):
            label = f"F{index:02}"
            require(re.search(rf"(?m)^test store::s::tests::f{index:02}_\w+ \.\.\. ok$", log), f"missing {label} passed test")
            evidence = [p.relative_to(out).as_posix() for p in paths if p.name.startswith(label + "-")]
            require(evidence, f"missing {label} independent SQLite evidence")
            matrix[label] = evidence
        summary["s1"] = {"cases": 24, "read_only_snapshots": len(observations), "matrix": matrix, "old_writer_v3_v4": "PASS"}
        gate("c2-adapter-tests", [sys.executable, "-B", "tools/test_verify_c2_candidate.py", "-v"])
        c2 = json.loads(gate("c2-probe", [sys.executable, "-B", "tools/verify_c2_candidate.py", "--output", str(out / "c2-build-evidence")]))
        require(c2["result"] == "PASS" and c2["head"] == head, "C2 candidate mismatch")
        require(c2["build"]["sqlite_amalgamation_sha3_256"] == summary["supply_chain"]["sqlite_amalgamation_sha3_256"], "C2/ledger SQLite differ")
        gate("c2-format", ["cargo", "fmt", "--manifest-path", "probes/i05-c2/Cargo.toml", "--", "--check"])
        gate("c2-clippy", ["cargo", "clippy", "--manifest-path", "probes/i05-c2/Cargo.toml", "--locked", "--offline", "--all-targets", "--", "-D", "warnings"])
        gate("observe-tests", [sys.executable, "-B", "tools/test_observe.py", "--output", str(out / "observe")])
        observe_report = json.loads((out / "observe/tests.json").read_text(encoding="utf-8"))
        require(observe_report["result"] == "PASS" and observe_report["tests"] >= 27
                and observe_report["schema_checks"] >= 1248
                and observe_report["invalid_schema_outputs"] == 0,
                "Observe regression/schema coverage is incomplete")
        summary["observe"] = {key: observe_report[key] for key in
                              ("result", "tests", "schema_checks", "invalid_schema_outputs", "scope")}
        gate("packaging-tests", [sys.executable, "-B", "-m", "unittest", "tools.test_package_completion", "-v"])
        for name, script in (("core-processes", "tools/test_completion.py"), ("observe-gui", "tools/test_observe_gui.py")):
            if (ROOT / script).is_file():
                gate(name, [sys.executable, "-B", script, "--output", str(out / name)])
            else:
                summary["gates"][name] = {"result": "NOT IMPLEMENTED", "expected_entry": script}
        if (ROOT / "ui/package.json").is_file():
            npm = shutil.which("npm.cmd") or shutil.which("npm")
            require(npm, "npm unavailable")
            gate("ui-install", [npm, "ci", "--ignore-scripts", "--offline"], cwd=ROOT / "ui")
            ui_metadata = json.loads(gate("ui-metadata", ["cargo", "metadata", "--manifest-path",
                                     "ui/src-tauri/Cargo.toml", "--locked", "--offline", "--format-version", "1"]))
            summary["ui_supply_chain"] = ui_package_provenance(ui_metadata)
            for action in ("test", "build"):
                gate(f"ui-{action}", [npm, "run", action], cwd=ROOT / "ui",
                     process_env=dict(environment, AG_UI_EVIDENCE_DIR=str(out / "ui")))
            for action, tail in (("fmt", ["--", "--check"]), ("clippy", ["--locked", "--offline", "--all-targets", "--", "-D", "warnings"]), ("build", ["--locked", "--offline"]), ("test", ["--locked", "--offline"])):
                gate(f"tauri-{action}", ["cargo", action, "--manifest-path", "ui/src-tauri/Cargo.toml", *tail])
            if (ROOT / "tools/test_ui.py").is_file():
                gate("product-gui", [sys.executable, "-B", "tools/test_ui.py", "--output", str(out / "product-gui")])
            else:
                summary["gates"]["product-gui"] = {"result": "NOT IMPLEMENTED"}
        else:
            summary["gates"]["product-ui"] = {"result": "NOT IMPLEMENTED"}

        if args.historical:
            historical = ROOT.parent / f"AGS-{head[:8]}"
            if not historical.exists():
                gate("historical-checkout", ["git", "worktree", "add", "--detach", str(historical), S1])
            require(git("rev-parse", "HEAD", cwd=historical).decode().strip() == git("rev-parse", S1).decode().strip(), "historical head mismatch")
            historical_env = {k: v for k, v in environment.items() if k not in ("GITHUB_SHA", "GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT", "AG_S1_OBSERVATIONS")}
            gate("original-s1-d-g0-wrappers", [sys.executable, "-B", "tools/verify_i06_s.py", "--baseline-worktree", str(baseline)], cwd=historical, timeout=3600, process_env=historical_env)
            results = sorted((historical / ".work/i06-s/verified").glob("s1-*/summary.json"), key=lambda p: p.stat().st_mtime)
            require(results and json.loads(results[-1].read_text(encoding="utf-8"))["result"] == "PASS", "historical S1 wrapper failed")
            archive = results[-1].parent.with_suffix(".zip")
            shutil.copyfile(archive, out / "historical-wrappers.zip")
            summary["historical_wrappers"] = {"result": "PASS", "sha256": sha(archive)}
        if args.clean_room:
            require(not args.allow_dirty and not summary["dirty"], "clean-room reproduction requires a committed clean candidate")
            checkout = ROOT.parent / f"AGC-{head[:8]}-{uuid.uuid4().hex[:6]}"
            gate("clean-checkout", ["git", "worktree", "add", "--detach", str(checkout), head])
            clean_env = {k: v for k, v in environment.items() if k != "AG_S1_OBSERVATIONS"}
            gate("clean-reproduction", [sys.executable, "-B", "tools/verify_completion.py"], cwd=checkout, timeout=3600, process_env=clean_env)
            records = list((checkout / ".work/completion").glob("*/summary.json"))
            require(len(records) == 1, "ambiguous clean reproduction evidence")
            clean = json.loads(records[0].read_text(encoding="utf-8"))
            require(clean["result"] == "PASS" and clean["head"] == head and not clean["dirty"], "clean reproduction failed")
            shutil.copyfile(records[0].parent.with_suffix(".zip"), out / "clean-reproduction.zip")
            summary["clean_room"] = {"result": "PASS", "head": head, "checkout": str(checkout)}
        require(git("rev-parse", "HEAD").decode().strip() == head, "HEAD changed during verification")
        if not args.allow_dirty:
            require(not git("status", "--porcelain").strip(), "verification changed candidate source files")
        incomplete = [name for name, result in summary["gates"].items() if result["result"] != "PASS"]
        require(not incomplete, f"required integration gates are incomplete: {', '.join(incomplete)}")
        summary["result"] = "DEVELOPMENT PASS" if args.allow_dirty else "PASS"
        summary["p1a_acceptance"] = "NOT ASSERTED; use the 27-node acceptance matrix and owner-approved execution scope"
    except BaseException as error:
        summary["error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        package_evidence(out, summary)


if __name__ == "__main__":
    main()
