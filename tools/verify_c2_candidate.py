"""Run the frozen C2 probe with a byte-preserving static-link evidence adapter."""

import argparse
import ast
import copy
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import tomllib


ADAPTER_PATH = Path(__file__).resolve()
PROBE_PATH = ADAPTER_PATH.parents[1] / "probes" / "i05-c2" / "run.py"
_spec = importlib.util.spec_from_file_location("agentguard_frozen_i05_c2", PROBE_PATH)
if _spec is None or _spec.loader is None:
    raise RuntimeError("cannot load frozen C2 probe")
PROBE = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(PROBE)

ROOT = PROBE.ROOT
TARGET = PROBE.TARGET
SOURCE_ID = PROBE.SOURCE_ID
AMALGAMATION_SHA3 = PROBE.AMALGAMATION_SHA3
command = PROBE.command
fingerprint = PROBE.fingerprint
require = PROBE.require
_evidence_dir = None


def verify_build_equivalence(original_source=None, adapter_source=None):
    """Compare ASTs after undoing only the documented I/O/provenance changes.

    This is a static comparison, never an executable source transformation.
    Every original command, identity check, timeout and success assertion must
    remain byte-for-byte equivalent at the Python AST level.
    """
    if original_source is None:
        original_source = PROBE_PATH.read_text(encoding="utf-8")
    if adapter_source is None:
        adapter_source = ADAPTER_PATH.read_text(encoding="utf-8")

    def build_node(source):
        matches = [node for node in ast.parse(source).body
                   if isinstance(node, ast.FunctionDef) and node.name == "build"]
        require(len(matches) == 1, "expected exactly one C2 build function")
        return copy.deepcopy(matches[0])

    original = build_node(original_source)
    candidate = build_node(adapter_source)
    provenance_statement = ast.parse(
        "cargo_output_provenance = retain_cargo_outputs(outputs)"
    ).body[0]
    provenance_dump = ast.dump(provenance_statement)
    positions = [i for i, node in enumerate(candidate.body)
                 if ast.dump(node) == provenance_dump]
    require(len(positions) == 1, "C2 adapter provenance statement changed")
    position = positions[0]
    require(position > 0 and isinstance(candidate.body[position - 1], ast.Assign)
            and ast.dump(candidate.body[position - 1].targets[0])
            == ast.dump(ast.Name(id="outputs", ctx=ast.Store())),
            "C2 adapter must retain outputs immediately after discovery")
    candidate.body.pop(position)

    adapted_check = ast.parse(
        'require(len(outputs) == 1 and '
        'b"cargo:rustc-link-lib=static=sqlite3" in outputs[0].read_bytes(), '
        '"static link proof is missing")'
    ).body[0]
    original_check = ast.parse(
        'require(len(outputs) == 1 and '
        '"cargo:rustc-link-lib=static=sqlite3" in '
        'outputs[0].read_text(encoding="utf-8"), "static link proof is missing")'
    ).body[0]
    positions = [i for i, node in enumerate(candidate.body)
                 if ast.dump(node) == ast.dump(adapted_check)]
    require(len(positions) == 1, "C2 adapter static-link assertion changed")
    candidate.body[positions[0]] = original_check

    returned = candidate.body[-1]
    require(isinstance(returned, ast.Return) and isinstance(returned.value, ast.Tuple)
            and len(returned.value.elts) == 2
            and isinstance(returned.value.elts[1], ast.Dict),
            "C2 adapter build return structure changed")
    provenance = returned.value.elts[1]
    keys = [i for i, key in enumerate(provenance.keys)
            if isinstance(key, ast.Constant) and key.value == "candidate_adapter"]
    require(len(keys) == 1, "C2 adapter provenance field changed")
    require(ast.dump(provenance.values[keys[0]])
            == ast.dump(ast.Name(id="cargo_output_provenance", ctx=ast.Load())),
            "C2 adapter provenance value changed")
    provenance.keys.pop(keys[0])
    provenance.values.pop(keys[0])
    require(ast.dump(candidate) == ast.dump(original),
            "C2 adapter differs from frozen build beyond approved I/O/provenance")


def retain_cargo_outputs(outputs):
    """Keep exact Cargo build-script output, including non-UTF-8 diagnostics."""
    require(_evidence_dir is not None, "C2 adapter output directory was not configured")
    metadata = {
        "scope": "static-link check I/O and evidence retention only",
        "wrapper_path": str(PROBE_PATH),
        "wrapper_sha256": fingerprint(PROBE_PATH)["sha256"],
        "adapter_path": str(ADAPTER_PATH),
        "adapter_sha256": fingerprint(ADAPTER_PATH)["sha256"],
        "build_ast_equivalence": "PASS",
        "cargo_build_outputs": [],
    }
    for index, source in enumerate(outputs):
        raw = source.read_bytes()
        retained = _evidence_dir / f"cargo-build-output-{index:03d}.raw"
        with retained.open("xb") as stream:
            stream.write(raw)
        metadata["cargo_build_outputs"].append({
            "original_path": str(source.resolve()),
            "retained_path": str(retained.resolve()),
            "bytes": len(raw),
            "sha256": hashlib.sha256(raw).hexdigest(),
        })
    with (_evidence_dir / "adapter-provenance.json").open("x", encoding="utf-8") as stream:
        json.dump(metadata, stream, indent=2)
        stream.write("\n")
    return metadata


def build(target_dir):
    rust = command(["rustc", "-vV"])
    require(rust.startswith("rustc 1.97.1 ") and f"host: {TARGET}\n" in rust,
            "C2 requires Rust 1.97.1 and Windows x64/MSVC")
    require(command(["cargo", "--version"]).startswith("cargo 1.97.1 "),
            "C2 requires Cargo 1.97.1")
    overrides = {
        "LIBSQLITE3_SYS_BUNDLING", "LIBSQLITE3_SYS_USE_PKG_CONFIG", "LIBSQLITE3_FLAGS",
        "SQLITE3_LIB_DIR", "SQLITE3_INCLUDE_DIR", "SQLITE3_STATIC",
        "SQLITE_MAX_VARIABLE_NUMBER", "SQLITE_MAX_EXPR_DEPTH", "SQLITE_MAX_COLUMN",
        "CL", "_CL_", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS",
    }
    require(not any(value for name, value in os.environ.items()
                    if name.upper() in overrides or name.upper().startswith(("CFLAGS", "CC_"))),
            "unexpected SQLite or compiler build override")

    lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    locked = {(p["name"], p["version"]): p for p in lock["package"] if "source" in p}
    command(["cargo", "fetch", "--locked", "--target", TARGET], timeout=180)
    metadata = json.loads(command(["cargo", "metadata", "--locked", "--offline",
                                   "--format-version", "1", "--filter-platform", TARGET]))
    registry = "registry+https://github.com/rust-lang/crates.io-index"
    packages = []
    amalgamation = None
    build_script = None
    for package in metadata["packages"]:
        if package["source"] is None:
            continue
        name, version = package["name"], package["version"]
        entry = locked[(name, version)]
        require(package["source"] == entry["source"] == registry, "non-crates.io dependency")
        package_dir = Path(package["manifest_path"]).parent
        index = package_dir.parent.name
        archive = package_dir.parents[2] / "cache" / index / f"{name}-{version}.crate"
        checksum = fingerprint(archive)["sha256"]
        require(checksum == entry["checksum"], f"registry checksum mismatch for {name}")
        packages.append({"name": name, "version": version, "crate_sha256": checksum})
        if name == "libsqlite3-sys":
            require(version == "0.39.1", "unexpected libsqlite3-sys version")
            amalgamation = package_dir / "sqlite3" / "sqlite3.c"
            build_script = package_dir / "build.rs"
    require({(p["name"], p["version"]) for p in packages} == set(locked),
            "locked and resolved packages differ")
    require(amalgamation is not None and build_script is not None, "no bundled source found")
    source = amalgamation.read_bytes()
    require(hashlib.sha3_256(source).hexdigest() == AMALGAMATION_SHA3,
            "bundled SQLite differs from official 3.54.1 amalgamation")
    require(SOURCE_ID.encode("ascii") in source, "amalgamation source ID mismatch")
    build_script_sha256 = fingerprint(build_script)["sha256"]
    require(build_script_sha256 == "769b31370a41aa722e1d5a530012432c985bb142eab34d095481ffd1a3436e1b",
            "SQLite build script differs from reviewed source")
    command(["cargo", "build", "--offline", "--locked", "--target", TARGET, "--target-dir",
             str(target_dir)], timeout=240)
    out = target_dir / TARGET / "debug"
    outputs = list((out / "build").glob("libsqlite3-sys-*/output"))
    cargo_output_provenance = retain_cargo_outputs(outputs)
    require(len(outputs) == 1 and b"cargo:rustc-link-lib=static=sqlite3" in
            outputs[0].read_bytes(), "static link proof is missing")
    binary = out / "agentguard-i05-c2.exe"
    return binary, {
        "rustc": rust.splitlines()[0],
        "target": TARGET,
        "packages": sorted(packages, key=lambda p: p["name"]),
        "sqlite_amalgamation_sha3_256": AMALGAMATION_SHA3,
        "sqlite_build_script_sha256": build_script_sha256,
        "link": "static=sqlite3",
        "binary": fingerprint(binary),
        "inputs": {path: fingerprint(ROOT / path) for path in
                   ("Cargo.toml", "Cargo.lock", "src/main.rs", "run.py")},
        "candidate_adapter": cargo_output_provenance,
    }


def main():
    global _evidence_dir
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path,
                        help="new directory for exact Cargo output bytes and provenance")
    args = parser.parse_args()
    verify_build_equivalence()
    _evidence_dir = args.output.resolve()
    _evidence_dir.mkdir(parents=True, exist_ok=False)
    PROBE.build = build
    PROBE.main()


if __name__ == "__main__":
    main()
