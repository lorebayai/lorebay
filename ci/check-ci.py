"""Verify CI job results, workflow needs, timeouts, matrices, stray test targets, and .moon/ci-jobs.toml."""

import importlib.util
import json
import os
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GATES = {"lint", "integration", "integration-postgres"}
PG_EXPR = re.compile(r"github\.event_name == 'merge_group' && '([^']+)' \|\| '([^']+)'")


def load_batch():
    spec = importlib.util.spec_from_file_location("integration_batch", ROOT / ".moon/integration-batch.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def check_needs(jobs, errors):
    needs = jobs["ci"]["needs"]
    needs = {needs} if isinstance(needs, str) else set(needs)
    if missing := sorted(set(jobs) - GATES - {"ci"} - needs):
        errors.append(f"ci.needs missing jobs: {', '.join(missing)}")
    if unknown := sorted(needs - set(jobs)):
        errors.append(f"ci.needs names unknown jobs: {', '.join(unknown)}")
    raw_needs = os.environ.get("NEEDS")
    results = json.loads(raw_needs) if raw_needs else {}
    for name in sorted(needs):
        if (state := results.get(name, {}).get("result")) != "success":
            errors.append(f"job {name}: result is {state!r}, expected 'success'")


def check_targets(crates, errors):
    for crate_dir in crates:
        rel = crate_dir.relative_to(ROOT).as_posix()
        for test in tomllib.loads((crate_dir / "Cargo.toml").read_text()).get("test", []):
            if test.get("name") != "api" or test.get("path") != "tests/api/main.rs":
                errors.append(f"{rel}: unexpected [[test]] target {test.get('name')!r}")
        tests_dir = crate_dir / "tests"
        for entry in sorted(tests_dir.iterdir()) if tests_dir.is_dir() else ():
            if entry.suffix == ".rs" or (entry.is_dir() and entry.name != "api" and (entry / "main.rs").is_file()):
                errors.append(f"{rel}: stray test target {entry.relative_to(ROOT).as_posix()}")


def has_pg_task(crate):
    moon = ROOT / crate / "moon.yml"
    return moon.is_file() and bool(re.search(r"^  integration-postgres:", moon.read_text(), re.MULTILINE))


def check_list(actual, expected, label, errors):
    if len(actual) != len(set(actual)):
        errors.append(f"{label}: duplicate entries in {actual}")
    if sorted(actual) != sorted(expected):
        errors.append(f"{label} mismatch: got {sorted(actual)}, expected {sorted(expected)}")


def check_matrices(jobs, parts, batch, errors):
    check_list(jobs["integration-shard"]["strategy"]["matrix"]["shard"], parts, "integration-shard", errors)
    match = PG_EXPR.search(jobs["integration-postgres-shard"]["strategy"]["matrix"]["shard"])
    if not match:
        errors.append("integration-postgres-shard: unsupported shard expression")
        return
    named = {c for spec in parts.values() if spec["crate"] != "rest" for c in batch.part_crates(spec)}
    rest = sorted(batch.api_crates() - named)
    expected_queue = [p for p, s in parts.items() if any(has_pg_task(c) for c in (rest if s["crate"] == "rest" else batch.part_crates(s)))]
    expected_pr = [p for p in expected_queue if parts[p]["crate"] != "services/daemon"]
    check_list(json.loads(match.group(1)), expected_queue, "integration-postgres-shard (queue)", errors)
    check_list(json.loads(match.group(2)), expected_pr, "integration-postgres-shard (pull_request)", errors)


def main():
    raw = sys.stdin.read().strip()
    if not raw or not isinstance(jobs := json.loads(raw), dict) or not jobs:
        sys.exit("jobs JSON on stdin must be a non-empty object")
    batch, errors = load_batch(), []
    parts = batch.load_parts()
    check_needs(jobs, errors)
    errors += [f"job {name}: no timeout-minutes" for name, job in sorted(jobs.items()) if "timeout-minutes" not in job]
    check_targets(batch.workspace_crates(), errors)
    check_matrices(jobs, parts, batch, errors)
    if errors:
        sys.exit("\n".join(errors))


if __name__ == "__main__":
    main()
