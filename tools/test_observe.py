"""Observe regression, real synthetic child capture, and offline event-v2 gates."""
from pathlib import Path
import argparse
import functools
import json
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT), str(ROOT / "observe")]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / ".work/completion/observe")
    args = parser.parse_args()
    from tools.check_fixtures import validators
    from codex_events import CodexFeed
    from claude_events import ClaudeFeed
    from reasonix_events import ReasonixFeed
    from storage import StoredReader
    validator = validators(ROOT)["event-v2"]
    checks = []

    def checked(method):
        @functools.wraps(method)
        def run(*values, **keywords):
            rows = method(*values, **keywords)
            for event, _ in rows:
                errors = list(validator.iter_errors(event))
                checks.append({"source": method.__qualname__, "agent": event["agent_id"],
                               "valid": not errors})
                if errors:
                    raise AssertionError([(list(e.path), e.validator) for e in errors])
            return rows
        return run

    for cls in (CodexFeed, ClaudeFeed, ReasonixFeed):
        cls.events = checked(cls.events)
    StoredReader.poll = checked(StoredReader.poll)
    suite = unittest.defaultTestLoader.discover(str(ROOT / "observe"), pattern="test_*.py")
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    report = {"result": "PASS" if result.wasSuccessful() else "FAIL", "tests": result.testsRun,
              "failures": len(result.failures), "errors": len(result.errors),
              "schema_checks": len(checks), "invalid_schema_outputs": sum(not c["valid"] for c in checks),
              "scope": "Synthetic local child processes and fixtures; no account CLI invocation or real user logs.",
              "checks": checks}
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "tests.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    sys.exit(main())
