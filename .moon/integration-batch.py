"""Run a CI test part's integration tasks as one `cargo test` per group of packages sharing features.

usage: python3 -B .moon/integration-batch.py <integration|integration-postgres> <part|all> [--affected] [--check|--no-run]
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
JOBS_FILE = ROOT / ".moon/ci-jobs.toml"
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


def workspace_crates():
    patterns = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["members"]
    return sorted({p for pattern in patterns for p in ROOT.glob(pattern) if (p / "Cargo.toml").is_file()})


def api_crates():
    return {p.relative_to(ROOT).as_posix() for p in workspace_crates() if (p / "tests/api/main.rs").is_file()}


def load_parts():
    parts = tomllib.loads(JOBS_FILE.read_text())
    known = api_crates()
    listed = {c for spec in parts.values() if isinstance(spec.get("crate"), list) for c in spec["crate"]}
    named, seen, folder_crates, rest = set(), set(), set(), 0
    for part, spec in parts.items():
        if set(spec) - {"crate", "folder"} or "crate" not in spec:
            sys.exit(f"{part}: expected crate and optional folder")
        crate, folder = spec["crate"], spec.get("folder")
        if crate == "rest":
            rest += 1
            if rest > 1 or folder is not None:
                sys.exit(f"{part}: rest must appear once without folder")
            continue
        crates = part_crates(spec)
        if not crates or (folder is not None and not isinstance(crate, str)):
            sys.exit(f"{part}: invalid crate/folder combination")
        if folder is not None:
            if not isinstance(folder, (str, list)):
                sys.exit(f"{part}: invalid crate/folder combination")
            folders = part_folders(spec)
            if not folders or not all(isinstance(f, str) for f in folders):
                sys.exit(f"{part}: invalid crate/folder combination")
        else:
            folders = None
        for item in crates:
            if item == "rest" or item not in known:
                sys.exit(f"{part}: unknown crate {item}")
            for entry in [None] if folders is None else folders:
                if (item, entry) in seen:
                    sys.exit(f"{part}: duplicate crate/folder ({item}, {entry})")
                seen.add((item, entry))
            named.add(item)
        if folders is not None:
            if crate in listed:
                sys.exit(f"{part}: {crate} is in a crate list on another line; give {crate} its own line first")
            folder_crates.add(crate)
            for entry in folders:
                if not entry or "/" in entry or entry == ".." or not (ROOT / crate / "tests/api" / entry).is_dir():
                    sys.exit(f"{part}: missing test folder {crate}/tests/api/{entry}")
    for crate in sorted(folder_crates):
        if (crate, None) not in seen:
            sys.exit(f"{crate}: folder parts require a line without folder")
    if rest == 0 and (uncovered := sorted(known - named)):
        sys.exit(f"crates without a CI part: {', '.join(uncovered)}")
    return parts


def expected_crates(parts, part):
    if parts[part]["crate"] == "rest":
        named = {c for spec in parts.values() if spec["crate"] != "rest" for c in part_crates(spec)}
        return sorted(api_crates() - named)
    return sorted(part_crates(parts[part]))


def check_integration_tasks(parts, part=None):
    found = {p for p, ts in json.loads(output(["moon", "query", "tasks", "task=integration"]))["tasks"].items() if "integration" in ts}
    for name in parts if part is None else [part]:
        if missing := sorted(set(expected_crates(parts, name)) - found):
            sys.exit(f"integration ({name}): missing integration task for {', '.join(missing)}")


def crate_name(project):
    return tomllib.loads((ROOT / project / "Cargo.toml").read_text())["package"]["name"]


def part_crates(spec):
    crate = spec["crate"]
    return [crate] if isinstance(crate, str) else list(crate)


def part_folders(spec):
    folder = spec.get("folder")
    if folder is None:
        return None
    return [folder] if isinstance(folder, str) else list(folder)


def sibling_folders(parts, part):
    crate = parts[part]["crate"]
    if not isinstance(crate, str) or crate == "rest":
        return set()
    return {f for spec in parts.values() if spec["crate"] == crate for f in part_folders(spec) or ()}


def part_query(task, parts, part):
    spec = parts[part]
    if spec["crate"] == "rest":
        named = sorted({c for other in parts.values() if other["crate"] != "rest" for c in part_crates(other)})
        # moon matches a project by its ID or its alias, so the exclusion names both.
        excluded = sorted({*named, *(crate_name(c) for c in named)})
        return f"task={task} && project!=[{','.join(excluded)}]"
    return f"task={task} && project=[{','.join(part_crates(spec))}]"


def part_tasks(task, parts, part, affected):
    command = ["moon", "query", "tasks", part_query(task, parts, part)]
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
    name = crate_name(project)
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


def list_tests(command, env, folders, excluded):
    result = subprocess.run([*command, "--", "--list", "--format", "terse"], cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True)
    if result.returncode:
        sys.exit(result.returncode)
    names = [line[:-6] for line in result.stdout.splitlines() if line.endswith(": test")]
    if folders is not None:
        return [name for name in names if name.split("::", 1)[0] in folders]
    return [name for name in names if name.split("::", 1)[0] not in excluded]


def run_group(task, part, group, folders, excluded, no_run):
    command = ["cargo", *TEST_ARGS, "--no-fail-fast"]
    command += [arg for s in group for arg in ("--package", s["name"])]
    features = sorted(frozenset().union(*(s["features"] for s in group)))
    if features:
        command += ["--features", ",".join(features)]
    env = {**os.environ, **environment(group)}
    if no_run:
        command.append("--no-run")
    else:
        deps = dependencies(group)
        if deps and subprocess.run(["moon", "run", *deps], cwd=ROOT).returncode:
            return False
        if folders is not None or excluded:
            selected = list_tests(command, env, folders, excluded)
            if not selected:
                sys.exit(f"{task} ({part}): no tests matched")
            command += ["--", "--exact", *selected]
    print(f"{task} ({part}): {' '.join(command)}", flush=True)
    return subprocess.run(command, cwd=ROOT, env=env).returncode == 0


def parse_args():
    if len(sys.argv) < 3 or sys.argv[1] not in TASKS or set(sys.argv[3:]) - {"--affected", "--check", "--no-run"}:
        sys.exit(__doc__)
    task, part, flags = sys.argv[1], sys.argv[2], set(sys.argv[3:])
    if "--check" in flags and ("--no-run" in flags or part == "all"):
        sys.exit(__doc__)
    return task, part, flags


def main():
    task, part, flags = parse_args()
    parts = load_parts()
    if part != "all" and part not in parts:
        sys.exit(f"Unknown part: {part}")
    if "--check" in flags:
        check_integration_tasks(parts, part)
        if not part_tasks(task, parts, part, False):
            sys.exit(f"{task} ({part}): no such task")
        affected = bool(part_tasks(task, parts, part, "--affected" in flags))
        print(f"affected={'true' if affected else 'false'}")
        return
    check_integration_tasks(parts, None if part == "all" else part)
    names = list(parts) if part == "all" else [part]
    passed, built = True, set()
    for name in names:
        all_tasks = part_tasks(task, parts, name, False)
        if not all_tasks:
            if part == "all":
                continue
            sys.exit(f"{task} ({name}): no such task")
        tasks = part_tasks(task, parts, name, True) if "--affected" in flags else all_tasks
        if not tasks:
            print(f"{task} ({name}): no affected projects", flush=True)
        folders = part_folders(parts[name])
        folders = set(folders) if folders is not None else None
        excluded = set() if folders is not None else sibling_folders(parts, name)
        for group in groups([parse(t) for t in tasks]):
            if "--no-run" in flags:
                key = (tuple(s["name"] for s in group), frozenset().union(*(s["features"] for s in group)))
                if key in built:
                    continue
                built.add(key)
            passed &= run_group(task, name, group, folders, excluded, "--no-run" in flags)
    sys.exit(0 if passed else 1)


if __name__ == "__main__":
    main()
