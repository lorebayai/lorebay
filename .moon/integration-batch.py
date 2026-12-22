"""Run a shard's integration tasks as one `cargo test` per group of packages that keep their own features together.

usage: python3 -B .moon/integration-batch.py <integration|integration-postgres> <daemon|rest|all> [--affected] [--no-run]
"""

import json
import os
import re
import subprocess
import sys
import tomllib
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SHARDS = {
    # CLI scenarios use the daemon binary Cargo builds with its integration tests.
    "daemon": "project=[services/daemon,apps/cli]",
    # moon matches a project by its ID or its alias, so the exclusion names both.
    "rest": "project!=[services/daemon,lorebay-daemon,apps/cli,lorebay-cli,libs/rust/renderer,lorebay-renderer,libs/rust/server,lorebay-server]",
}
TASKS = ("integration", "integration-postgres")
TEST_ARGS = ["test", "--test", "api", "--locked"]
ENV_KEYS = {"CARGO_TERM_COLOR", "LOREBAY_TEST_DATABASE", "RUST_TEST_THREADS"}
TREE_LINE = re.compile(r"^(\S+) v\S+ \(.*\) \[(.*)\]$")


def output(command):
    # moon query waits on a non-terminal stdin for changed files; an empty one makes it ask git.
    result = subprocess.run(command, cwd=ROOT, stdin=subprocess.DEVNULL, capture_output=True, text=True)
    if result.returncode:
        sys.exit(f"{' '.join(command)}: {result.stderr.strip()}")
    return result.stdout


def shard_tasks(task, shard, affected):
    command = ["moon", "query", "tasks", f"task={task} && {SHARDS[shard]}"]
    if affected:
        command.append("--affected")
    return [tasks[task] for tasks in json.loads(output(command))["tasks"].values()]


def parse(task):
    args, features = list(task["args"]), []
    if "--features" in args:
        at = args.index("--features")
        if at + 1 == len(args):
            sys.exit(f"{task['target']}: --features requires a value")
        features = args[at + 1].split(",")
        del args[at : at + 2]
    deps = task.get("deps") or []
    if task["command"] != "cargo" or args != TEST_ARGS or set(task["env"]) - ENV_KEYS or any(d["args"] or d["env"] for d in deps):
        sys.exit(f"{task['target']}: a batch runs only `cargo test --test api --locked [--features ...]` with env {sorted(ENV_KEYS)}")
    project = task["target"].split(":")[0]
    name = tomllib.loads((ROOT / project / "Cargo.toml").read_text())["package"]["name"]
    return {"task": task, "project": project, "name": name, "features": frozenset(f if "/" in f else f"{name}/{f}" for f in features)}


@cache
def own_features(names, features):
    command = ["cargo", "tree", "--locked", "--depth", "0", "--format", "{p} [{f}]"]
    command += [arg for name in names for arg in ("--package", name)]
    if features:
        command += ["--features", ",".join(sorted(features))]
    return {m[1]: m[2] for m in map(TREE_LINE.match, output(command).splitlines()) if m}


def groups(selected):
    batch, alone = list(selected), []
    while len(batch) > 1:
        together = own_features(tuple(s["name"] for s in batch), frozenset().union(*(s["features"] for s in batch)))
        # A test's `cfg(feature)` reads its own package's features, so a package whose features change in the batch runs alone.
        apart = [s for s in batch if own_features((s["name"],), s["features"])[s["name"]] != together[s["name"]]]
        if not apart:
            break
        alone += [[s] for s in apart]
        batch = [s for s in batch if s not in apart]
    return [batch, *alone] if batch else alone


def environment(group):
    env = {}
    for s in group:
        for key, value in s["task"]["env"].items():
            if env.setdefault(key, value) != value:
                sys.exit(f"{s['task']['target']}: {key}={value} conflicts with {key}={env[key]} in its batch")
    return env


def dependencies(group):
    projects = {s["project"] for s in group}
    targets = {d["target"] for s in group for d in s["task"].get("deps") or []}
    # `cargo test` builds the binaries of every package it tests before it runs any test.
    return sorted(t for t in targets if not (t.endswith(":build") and t.split(":")[0] in projects))


def run(task, shard, group, no_run):
    command = ["cargo", *TEST_ARGS, "--no-fail-fast"]
    command += [arg for s in group for arg in ("--package", s["name"])]
    features = sorted(frozenset().union(*(s["features"] for s in group)))
    if features:
        command += ["--features", ",".join(features)]
    if no_run:
        command.append("--no-run")
    else:
        deps = dependencies(group)
        if deps and subprocess.run(["moon", "run", *deps], cwd=ROOT).returncode:
            return False
    print(f"{task} ({shard}): {' '.join(command)}", flush=True)
    return subprocess.run(command, cwd=ROOT, env={**os.environ, **environment(group)}).returncode == 0


def main():
    if len(sys.argv) < 3 or sys.argv[1] not in TASKS or sys.argv[2] not in [*SHARDS, "all"] or set(sys.argv[3:]) - {"--affected", "--no-run"}:
        sys.exit(__doc__)
    task, shard, flags = sys.argv[1], sys.argv[2], sys.argv[3:]
    passed = True
    for name in SHARDS if shard == "all" else [shard]:
        tasks = shard_tasks(task, name, "--affected" in flags)
        if not tasks:
            print(f"{task} ({name}): no affected projects", flush=True)
        for group in groups([parse(t) for t in tasks]):
            passed &= run(task, name, group, "--no-run" in flags)
    sys.exit(0 if passed else 1)


if __name__ == "__main__":
    main()
