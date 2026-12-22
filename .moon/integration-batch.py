"""Run a shard's integration tasks as one `cargo test` per group of packages that keep their own features together.

usage:
  python3 -B .moon/integration-batch.py plan [--affected]
  python3 -B .moon/integration-batch.py build
  python3 -B .moon/integration-batch.py run <integration|integration-postgres> <shard>
  python3 -B .moon/integration-batch.py <integration|integration-postgres> <daemon|rest|all> [--affected] [--no-run]
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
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
DAEMON = "services/daemon"
CLI = "apps/cli"
SERVER = "libs/rust/server"
RENDERER = "libs/rust/renderer"
CORE = "libs/rust/core"
# These suites use compile-time guards for Postgres-only tests and SQLite-only options.
SQLITE_ONLY = {"libs/rust/database", "libs/rust/live"}
BUILD_DEPS = {f"{DAEMON}:build", f"{SERVER}:build-reference-host", f"{RENDERER}:image"}
# Estimated runner seconds occupied by scenarios with waits or a repeated setup.
LONG_TESTS = {
    "claim_renewals::renewal_token_extends_held_claim_after_access_token_expires": 62,
    "network::space_create_retries_in_progress_write_until_deadline": 60,
    "release::default_release_set_holds_released_surfaces": 60,
    "web_proxy::web_fallback_refuses_invalid_origins_and_bounds_upstream_failure": 60,
}
ARTIFACT = Path("target/rust-tests.tar.zst")
MANIFEST = Path("target/rust-tests.json")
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


def shards(task, project):
    postgres = task == "integration-postgres"
    if project in {CLI, DAEMON, SERVER, CORE, RENDERER}:
        name = "daemon" if project == DAEMON else project.rsplit("/", 1)[1]
        count = {CLI: 2, DAEMON: 6 if postgres else 4, SERVER: 3 if postgres else 2, CORE: 2 if postgres else 1}.get(project, 1)
        return [name] if count == 1 else [f"{name}-{i + 1}" for i in range(count)]
    if project in {"libs/rust/auth", "libs/rust/audit"}:
        return ["identity"]
    if project in {"libs/rust/live", "libs/rust/notifications"}:
        return ["live"]
    return ["rest"]


def partition(project, binary, names):
    if len(names) == 1:
        return {names[0]: []}
    listed = subprocess.check_output([ROOT / binary, "--list", "--format", "terse"], cwd=ROOT / project, text=True)
    tests = [line.removesuffix(": test") for line in listed.splitlines() if line.endswith(": test")]
    partitions = {name: ["--exact"] for name in names}
    weights = dict.fromkeys(names, 0)
    for test in sorted(tests, key=lambda test: (-LONG_TESTS.get(test, 4), test)):
        shard = min(names, key=weights.get)
        partitions[shard].append(test)
        weights[shard] += LONG_TESTS.get(test, 4)
    # A libtest invocation with no names would run the full suite.
    return {name: args if len(args) > 1 else ["--skip", ""] for name, args in partitions.items()}


def plan(affected):
    command = ["moon", "query", "tasks", "task=[test,integration,integration-postgres] && taskToolchain=rust"]
    if affected:
        command.append("--affected")
    projects = json.loads(output(command))["tasks"]
    selected = {task: [] for task in TASKS}
    matrices = {task: set() for task in TASKS}
    for project, tasks in sorted(projects.items()):
        for task in TASKS:
            if task not in tasks or (task == "integration-postgres" and project == DAEMON and os.environ.get("GITHUB_EVENT_NAME") != "merge_group"):
                continue
            selected[task].append(tasks[task])
            matrices[task].update(shards(task, project))
    values = {
        "needed": any(selected.values()) or any("test" in tasks for tasks in projects.values()),
        "renderer": "renderer" in matrices["integration"],
        "sqlite": sorted(matrices["integration"] - {"renderer"}),
        "postgres": sorted(matrices["integration-postgres"]),
        "tasks": selected,
        "unit": any("test" in tasks for tasks in projects.values()),
    }
    contents = "".join(f"{key}={json.dumps(value, separators=(',', ':'))}\n" for key, value in values.items())
    if github_output := os.environ.get("GITHUB_OUTPUT"):
        with open(github_output, "a") as out:
            out.write(contents)
    else:
        print(contents, end="")


def build_executables(selected):
    projects = {s["project"]: s["name"] for s in selected}
    if CLI in projects:
        projects[DAEMON] = "lorebay-daemon"
    features = sorted(set().union(*(s["features"] for s in selected)))
    command = ["cargo", "build", "--locked", "--test", "api", "--target-dir", "target", "--message-format=json-render-diagnostics"]
    command += [arg for name in sorted(projects.values()) for arg in ("--package", name)]
    if features:
        command += ["--features", ",".join(features)]
    if SERVER in projects:
        command += ["--example", "reference_host"]
    print(" ".join(command), flush=True)

    artifacts = {}
    with subprocess.Popen(command, cwd=ROOT, stdout=subprocess.PIPE, text=True) as cargo:
        for line in cargo.stdout:
            message = json.loads(line)
            if message["reason"] == "compiler-message":
                print(message["message"]["rendered"] or "", file=sys.stderr, end="")
            if message["reason"] == "compiler-artifact" and message["executable"]:
                manifest = Path(message["manifest_path"])
                if manifest.is_relative_to(ROOT):
                    project = manifest.parent.relative_to(ROOT).as_posix()
                    target = message["target"]
                    artifacts[project, target["kind"][0], target["name"]] = Path(message["executable"]).relative_to(ROOT)
        if cargo.wait():
            sys.exit(cargo.returncode)
    return artifacts


def copy_executables(paths, staging):
    for path in sorted(set(paths)):
        destination = staging / path
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / path, destination)
        subprocess.run(["strip", "--strip-unneeded", destination], check=True)


def build(selected):
    batches = {False: [], True: []}
    for task, tasks in selected.items():
        for item in map(parse, tasks):
            deps = {dep["target"] for dep in item["task"].get("deps") or []}
            if unknown := deps - BUILD_DEPS:
                sys.exit(f"{item['task']['target']}: unsupported artifact dependencies {sorted(unknown)}")
            sqlite_only = task == "integration" and item["project"] in SQLITE_ONLY
            batches[sqlite_only].append((task, item))

    runs = {task: {} for task in TASKS}
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as directory:
        staging = Path(directory)
        for entries in batches.values():
            if not entries:
                continue
            artifacts = build_executables([item for _, item in entries])
            paths = set()
            for task, item in entries:
                project = item["project"]
                binary = artifacts[project, "test", "api"]
                env = item["task"]["env"]
                paths.add(binary)
                if project in {DAEMON, CLI}:
                    paths.add(artifacts[DAEMON, "bin", "lorebayd"])
                if project == CLI:
                    paths.add(artifacts[CLI, "bin", "lorebay"])
                if project == SERVER:
                    host = artifacts[SERVER, "example", "reference_host"]
                    paths.add(host)
                    env = {**env, "LOREBAY_TEST_REFERENCE_HOST": str(ROOT / host)}
                for shard, filters in partition(project, binary, shards(task, project)).items():
                    runs[task].setdefault(shard, []).append(
                        {"project": project, "binary": str(binary), "env": env, "filters": filters}
                    )
            copy_executables(paths, staging)
        (staging / MANIFEST).write_text(json.dumps({"workspace": str(ROOT), "runs": runs}))
        subprocess.run(["tar", "-I", "zstd -T0", "-cf", ROOT / ARTIFACT, "-C", staging, "target"], check=True)


def run_artifact(task, shard):
    manifest = json.loads((ROOT / MANIFEST).read_text())
    # Cargo embeds absolute workspace and helper paths in the test binaries.
    if manifest["workspace"] != str(ROOT):
        sys.exit(f"Test executables were built in {manifest['workspace']}, but the workspace is {ROOT}")
    passed = True
    for test in manifest["runs"][task][shard]:
        print(f"{task} ({shard}): {test['project']}", flush=True)
        passed &= subprocess.run(
            [ROOT / test["binary"], *test["filters"]],
            cwd=ROOT / test["project"],
            env={**os.environ, **test["env"]},
        ).returncode == 0
    return 0 if passed else 1


def main():
    args = sys.argv[1:]
    if args in (["plan"], ["plan", "--affected"]):
        plan("--affected" in args)
        return
    if args == ["build"]:
        (ROOT / "target").mkdir(exist_ok=True)
        build(json.loads(os.environ["TEST_PLAN"]))
        return
    if len(args) == 3 and args[0] == "run" and args[1] in TASKS:
        sys.exit(run_artifact(args[1], args[2]))
    local_batch()


def local_batch():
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
