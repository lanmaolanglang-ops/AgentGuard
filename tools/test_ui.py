"""UI contract checks plus optional actual Windows/Tauri/Core fixture integration."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--contract-only", action="store_true", help="Do not open native windows or start Core")
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--output", type=Path, default=ROOT / ".work/completion/ui")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    commands = []
    if not args.skip_build:
        commands.append(("frontend-build", ["npm.cmd", "run", "build"], ROOT / "ui"))
    commands.append(("contract", ["npm.cmd", "test"], ROOT / "ui"))
    if not args.contract_only:
        commands.append(("native-unit", ["cargo", "test", "--locked", "--manifest-path", "ui/src-tauri/Cargo.toml"], ROOT))
        if not args.skip_build:
            commands.append(("native-build", ["cargo", "build", "--locked", "--manifest-path", "ui/src-tauri/Cargo.toml"], ROOT))
        commands.append(("native", ["node", "ui/tools/native-test.mjs", str(args.output.resolve())], ROOT))
    results = []
    environment = dict(os.environ, AG_UI_EVIDENCE_DIR=str(args.output.resolve()))
    for name, command, cwd in commands:
        started = time.monotonic()
        with (args.output / f"{name}.log").open("w", encoding="utf-8") as log:
            run = subprocess.run(command, cwd=cwd, stdout=log, stderr=subprocess.STDOUT, timeout=900, env=environment,
                                 creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
        results.append({"name": name, "exit_code": run.returncode, "seconds": round(time.monotonic() - started, 2)})
        print(f"{name}: {'PASS' if run.returncode == 0 else 'FAIL'}", flush=True)
        if run.returncode:
            break
    result = {"result": "PASS" if all(r["exit_code"] == 0 for r in results) else "FAIL",
              "contract_only": args.contract_only, "steps": results,
              "scope": "Browser contract mocks" if args.contract_only else "Browser contracts and actual native Core fixture integration"}
    (args.output / "tests.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    return int(result["result"] != "PASS")


if __name__ == "__main__":
    sys.exit(main())
