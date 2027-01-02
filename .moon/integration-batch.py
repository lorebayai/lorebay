"""Run a CI test part's integration tasks as one `cargo test` per group of packages sharing features.

usage: python3 -B .moon/integration-batch.py <integration|integration-postgres> <part|all> [--affected] [--check|--no-run|--prebuilt]
       python3 -B .moon/integration-batch.py build [--affected]
       python3 -B .moon/integration-batch.py pack [--integration] [--postgres] [--renderer]
                                                 (or PACK_INTEGRATION/PACK_POSTGRES/PACK_RENDERER=true)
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
MANIFEST_DIR = ROOT / "target/rust-tests"
ARCHIVE_PATH = ROOT / "target/rust-tests.tar.zst"
TASKS = ("integration", "integration-postgres")
TEST_ARGS = ["test", "--test", "api", "--locked"]
ENV_KEYS = {"CARGO_TERM_COLOR", "LOREBAY_TEST_DATABASE", "RUST_TEST_THREADS"}
BUILD_ENV_KEYS = {"CARGO_TERM_COLOR"}
TREE_LINE = re.compile(r"^(\S+) v\S+ \(.*\) \[(.*)\]$")


def moon_env():
    env = dict(os.environ)
    # `moon run` exports its embedded proto crate version as PROTO_VERSION, breaking proto shims for `moon`.
    env.pop("PROTO_VERSION", None)
    return env


def output(command):
    # moon query waits on a non-terminal stdin for changed files; an empty one makes it ask git.
    result = subprocess.run(command, cwd=ROOT, env=moon_env(), stdin=subprocess.DEVNULL, capture_output=True, text=True)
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
        names = tuple(dict.fromkeys(s["name"] for s in batch))
        together = own_features(names, frozenset().union(*(s["features"] for s in batch)))
        # A test's `cfg(feature)` reads its own package's features, so a package whose features change in the batch runs alone.
        apart = [s for s in batch if own_features((s["name"],), s["features"])[s["name"]] != together[s["name"]]]
        if not apart:
            break
        apart_ids = {id(s) for s in apart}
        alone += [[s] for s in apart]
        batch = [s for s in batch if id(s) not in apart_ids]
    return [batch, *alone] if batch else alone


def environment(group, keys=None):
    env = {}
    for s in group:
        for key, value in s["task"]["env"].items():
            if keys is not None and key not in keys:
                continue
            if env.setdefault(key, value) != value:
                sys.exit(f"{s['task']['target']}: {key}={value} conflicts with {key}={env[key]} in its batch")
    return env


def dependencies(group):
    projects = {s["project"] for s in group}
    targets = {d["target"] for s in group for d in s["task"].get("deps") or []}
    # `cargo test` builds the binaries of every package it tests before it runs any test.
    return sorted(t for t in targets if not (t.endswith(":build") and t.split(":")[0] in projects))


@cache
def all_tasks_by_target():
    tasks = json.loads(output(["moon", "query", "tasks"]))["tasks"]
    return {task["target"]: task for project_tasks in tasks.values() for task in project_tasks.values()}


def split_dependencies(group):
    by_target = all_tasks_by_target()
    cargo_deps, other_deps = [], []
    for target in dependencies(group):
        dep_task = by_target.get(target)
        if dep_task is None:
            sys.exit(f"{target}: unknown moon dependency")
        if dep_task.get("command") == "cargo":
            cargo_deps.append(target)
        else:
            other_deps.append(target)
    return cargo_deps, other_deps


def list_tests(command, env, cwd, folders, excluded, prebuilt=False):
    list_cmd = [*command, "--list", "--format", "terse"] if prebuilt else [*command, "--", "--list", "--format", "terse"]
    result = subprocess.run(list_cmd, cwd=cwd, env=env, stdout=subprocess.PIPE, text=True)
    if result.returncode:
        sys.exit(result.returncode)
    names = [line[:-6] for line in result.stdout.splitlines() if line.endswith(": test")]
    if folders is not None:
        return [name for name in names if name.split("::", 1)[0] in folders]
    return [name for name in names if name.split("::", 1)[0] not in excluded]


def cargo_package_flags(group):
    flags = [arg for name in dict.fromkeys(s["name"] for s in group) for arg in ("--package", name)]
    features = sorted(frozenset().union(*(s["features"] for s in group)))
    if features:
        flags += ["--features", ",".join(features)]
    return flags


def cargo_command(group):
    return ["cargo", *TEST_ARGS, "--no-fail-fast", *cargo_package_flags(group)]


def run_group(task, part, group, folders, excluded):
    command = cargo_command(group)
    env = {**os.environ, **environment(group)}
    deps = dependencies(group)
    if deps and subprocess.run(["moon", "run", *deps], cwd=ROOT, env=moon_env()).returncode:
        return False
    if folders is not None or excluded:
        selected = list_tests(command, env, ROOT, folders, excluded)
        if not selected:
            sys.exit(f"{task} ({part}): no tests matched")
        command += ["--", "--exact", *selected]
    print(f"{task} ({part}): {' '.join(command)}", flush=True)
    return subprocess.run(command, cwd=ROOT, env=env).returncode == 0


def parse_cargo_artifacts(stdout, project_by_manifest=None, manifest_filter=None):
    executables, tests_by_project, non_test_executables = [], {}, []
    for line in stdout.splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if message.get("reason") != "compiler-artifact" or not message.get("executable"):
            continue
        exe_path = Path(message["executable"]).resolve()
        if not exe_path.is_file():
            sys.exit(f"missing compiled executable {exe_path}")
        manifest = Path(message["manifest_path"]).resolve()
        target = message.get("target") or {}
        if manifest_filter is not None and (manifest != manifest_filter or target.get("kind") == ["test"]):
            continue
        rel = exe_path.relative_to(ROOT).as_posix()
        if rel not in executables:
            executables.append(rel)
        if project_by_manifest is not None and target.get("kind") == ["test"] and target.get("name") == "api":
            if manifest in project_by_manifest:
                item = project_by_manifest[manifest]
                tests_by_project[item["project"]] = {
                    "package": item["name"],
                    "executable": rel,
                    "cwd": item["project"],
                }
                continue
        if rel not in non_test_executables:
            non_test_executables.append(rel)
    return executables, tests_by_project, non_test_executables


def build_group(label, group):
    command = [*cargo_command(group), "--no-run", "--message-format=json-render-diagnostics"]
    env = {**os.environ, **environment(group, BUILD_ENV_KEYS)}
    print(f"{label}: {' '.join(command)}", flush=True)
    result = subprocess.run(command, cwd=ROOT, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, text=True)
    if result.returncode:
        return False, [], {}, []
    project_by_manifest = {(ROOT / s["project"] / "Cargo.toml").resolve(): s for s in group}
    executables, tests_by_project, non_test_executables = parse_cargo_artifacts(result.stdout, project_by_manifest)
    for item in group:
        if item["project"] not in tests_by_project:
            sys.exit(f"{label}: missing api test executable for {item['name']}")
    return True, executables, tests_by_project, non_test_executables


def run_cargo_deps(task, cargo_deps, produced_executables, built_deps, group_by_dep):
    by_target = all_tasks_by_target()
    passed, dep_files = True, []
    for dep in dict.fromkeys(cargo_deps):
        if dep in built_deps:
            dep_files.extend(built_deps[dep])
            continue
        dep_task = by_target[dep]
        raw_outputs = dep_task.get("outputs") or []
        if not raw_outputs:
            if dep_task.get("deps"):
                sys.exit(f"{dep}: direct cargo dependency cannot have deps")
            args = list(dep_task.get("args") or [])
            if any(arg == "--" or arg == "--message-format" or arg.startswith("--message-format=") for arg in args):
                sys.exit(f"{dep}: unsupported cargo args in {args!r}")
            dep_project = dep.split(":", 1)[0]
            cwd = ROOT if (dep_task.get("options") or {}).get("runFromWorkspaceRoot") else ROOT / dep_project
            env = {**os.environ, **(dep_task.get("env") or {})}
            group = group_by_dep.get(dep)
            manifest_filter = None
            if group and not any(a in ("-p", "--package", "--features") or a.startswith(("--package=", "--features=")) for a in args):
                args += cargo_package_flags(group)
                manifest_filter = (ROOT / dep_project / "Cargo.toml").resolve()
            command = ["cargo", *args, "--message-format=json-render-diagnostics"]
            print(f"{task}: {' '.join(command)}", flush=True)
            result = subprocess.run(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, text=True)
            if result.returncode:
                passed = False
                continue
            dep_exes, _, _ = parse_cargo_artifacts(result.stdout, manifest_filter=manifest_filter)
            if not dep_exes:
                sys.exit(f"{dep}: cargo produced no executables")
            produced_executables.update(dep_exes)
            built_deps[dep] = dep_exes
            dep_files.extend(dep_exes)
            continue
        dep_outputs = sorted((dep_task.get("outputFiles") or {}).keys())
        if not dep_outputs or len(dep_outputs) != len(raw_outputs):
            sys.exit(f"{dep}: cargo dependency must declare file outputs")
        if all(path in produced_executables for path in dep_outputs):
            built_deps[dep] = dep_outputs
            dep_files.extend(dep_outputs)
            continue
        print(f"{task}: moon run {dep}", flush=True)
        if subprocess.run(["moon", "run", dep], cwd=ROOT, env=moon_env()).returncode:
            passed = False
            continue
        for path in dep_outputs:
            if not (ROOT / path).is_file():
                sys.exit(f"{dep}: expected output {path} was not created")
            produced_executables.add(path)
        built_deps[dep] = dep_outputs
        dep_files.extend(dep_outputs)
    return passed, dep_files


def build_manifests(task_names, part, parts, affected):
    names = list(parts) if part == "all" else [part]
    selected, task_part_items, manifest_parts = [], {}, {t: {} for t in task_names}
    for task in task_names:
        for name in names:
            all_tasks = part_tasks(task, parts, name, False)
            if not all_tasks:
                if part == "all":
                    continue
                sys.exit(f"{task} ({name}): no such task")
            tasks = part_tasks(task, parts, name, True) if affected else all_tasks
            if not tasks:
                print(f"{task} ({name}): no affected projects", flush=True)
                manifest_parts[task][name] = {"groups": []}
                continue
            parsed = [parse(t) for t in tasks]
            task_part_items[(task, name)] = parsed
            for item in parsed:
                selected.append((task, name, item))

    build_groups = groups([item for _, _, item in selected])
    passed, built, produced_executables = True, {}, []
    group_results, group_idx_by_item = [], {}
    for g_idx, group in enumerate(build_groups):
        key = (tuple(sorted({s["name"] for s in group})), frozenset().union(*(s["features"] for s in group)))
        if key not in built:
            label = f"{task_names[0]} ({part})" if len(task_names) == 1 else "build"
            ok, executables, tests_by_project, non_test_executables = build_group(label, group)
            passed &= ok
            built[key] = (tests_by_project, non_test_executables)
            for exe in executables:
                if exe not in produced_executables:
                    produced_executables.append(exe)
        group_results.append(built[key])
        for item in group:
            group_idx_by_item[id(item)] = g_idx

    if not passed:
        return False

    task_files = {t: [] for t in task_names}
    cargo_deps_by_task = {t: [] for t in task_names}
    group_by_dep = {}
    for (task, name), parsed in task_part_items.items():
        part_groups, by_group = [], {}
        for item in parsed:
            g_idx = group_idx_by_item[id(item)]
            by_group.setdefault(g_idx, []).append(item)
        for g_idx, sub_items in by_group.items():
            tests_by_project, non_test_executables = group_results[g_idx]
            cargo_deps, non_cargo_deps = split_dependencies(sub_items)
            cargo_deps_by_task[task].extend(cargo_deps)
            for dep in cargo_deps:
                if dep not in group_by_dep or len(build_groups[g_idx]) > len(group_by_dep[dep]):
                    group_by_dep[dep] = build_groups[g_idx]
            tests = [tests_by_project[s["project"]] for s in sub_items]
            part_groups.append({
                "env": environment(sub_items),
                "deps": non_cargo_deps,
                "tests": tests,
            })
            for path in [*(t["executable"] for t in tests), *non_test_executables]:
                if path not in task_files[task]:
                    task_files[task].append(path)
        manifest_parts[task][name] = {"groups": part_groups}

    produced_set = set(produced_executables)
    built_deps = {}
    for task in task_names:
        ok, dep_files = run_cargo_deps(task, cargo_deps_by_task[task], produced_set, built_deps, group_by_dep)
        passed &= ok
        for path in dep_files:
            if path not in task_files[task]:
                task_files[task].append(path)
    if not passed:
        return False

    MANIFEST_DIR.mkdir(parents=True, exist_ok=True)
    for task in task_names:
        manifest = {"root": str(ROOT), "parts": manifest_parts[task], "files": task_files[task]}
        (MANIFEST_DIR / f"{task}.json").write_text(json.dumps(manifest, indent=2) + "\n")
    return True


def run_no_run(task, part, parts, affected):
    return build_manifests((task,), part, parts, affected)


def run_build(parts, affected):
    return build_manifests(TASKS, "all", parts, affected)


def run_prebuilt(task, part, parts):
    manifest_path = MANIFEST_DIR / f"{task}.json"
    if not manifest_path.is_file():
        sys.exit(f"{task}: missing prebuilt manifest {manifest_path}")
    manifest = json.loads(manifest_path.read_text())
    if manifest.get("root") != str(ROOT):
        sys.exit(f"{task}: prebuilt manifest root {manifest.get('root')!r} does not match checkout {str(ROOT)!r}")
    manifest_parts = manifest.get("parts") or {}
    if part != "all":
        if part not in manifest_parts:
            sys.exit(f"{task} ({part}): no entry in prebuilt manifest {manifest_path}")
        names = [part]
    else:
        names = [name for name in parts if name in manifest_parts]
    passed = True
    for name in names:
        folders = part_folders(parts[name])
        folders = set(folders) if folders is not None else None
        excluded = set() if folders is not None else sibling_folders(parts, name)
        groups_list = manifest_parts[name].get("groups") or []
        if not groups_list:
            print(f"{task} ({name}): no affected projects", flush=True)
            continue
        for group in groups_list:
            deps = group.get("deps") or []
            if deps and subprocess.run(["moon", "run", *deps], cwd=ROOT, env=moon_env()).returncode:
                passed = False
                continue
            env = {**os.environ, **(group.get("env") or {}), "LOREBAY_TEST_PREBUILT": "true"}
            for test in group.get("tests") or []:
                exe = ROOT / test["executable"]
                if not exe.is_file():
                    sys.exit(f"{task} ({name}): missing prebuilt executable {test['executable']}")
                cwd = ROOT / test["cwd"]
                command = [str(exe)]
                if folders is not None or excluded:
                    selected = list_tests(command, env, cwd, folders, excluded, prebuilt=True)
                    if not selected:
                        sys.exit(f"{task} ({name}): no tests matched")
                    command += ["--exact", *selected]
                print(f"{task} ({name}): {' '.join(command)}", flush=True)
                passed &= subprocess.run(command, cwd=cwd, env=env).returncode == 0
    return passed


def pack_artifacts(args):
    if set(args) - {"--integration", "--postgres", "--renderer"}:
        sys.exit(__doc__)
    use_integration = "--integration" in args or os.environ.get("PACK_INTEGRATION") == "true"
    use_postgres = "--postgres" in args or os.environ.get("PACK_POSTGRES") == "true"
    use_renderer = "--renderer" in args or os.environ.get("PACK_RENDERER") == "true"
    selected = [t for flag, t in ((use_integration, "integration"), (use_postgres, "integration-postgres")) if flag]
    if not selected:
        sys.exit("pack: at least one of --integration or --postgres is required")
    paths, seen = [], set()

    def add_path(rel):
        candidate = Path(rel)
        if not rel or candidate.is_absolute() or ".." in candidate.parts:
            sys.exit(f"pack: expected workspace-relative path, got {rel!r}")
        if not (ROOT / candidate).is_file():
            sys.exit(f"pack: missing file {rel}")
        if rel not in seen:
            seen.add(rel)
            paths.append(rel)

    for task in selected:
        manifest_rel = f"target/rust-tests/{task}.json"
        add_path(manifest_rel)
        data = json.loads((ROOT / manifest_rel).read_text())
        for file_rel in data.get("files") or []:
            add_path(file_rel)
    if use_renderer:
        target = os.environ.get("RELEASE_TARGET", "x86_64-unknown-linux-gnu")
        add_path(f"target/release-archives/{target}/lorebay-renderer/THIRD-PARTY-NOTICES.txt")
    result = subprocess.run(
        ["tar", "--zstd", "-cf", str(ARCHIVE_PATH), "-T", "-"],
        cwd=ROOT,
        input="\n".join(paths) + "\n",
        text=True,
    )
    sys.exit(result.returncode)


def parse_args():
    if len(sys.argv) < 3 or sys.argv[1] not in TASKS or set(sys.argv[3:]) - {"--affected", "--check", "--no-run", "--prebuilt"}:
        sys.exit(__doc__)
    task, part, flags = sys.argv[1], sys.argv[2], set(sys.argv[3:])
    if len(flags & {"--check", "--no-run", "--prebuilt"}) > 1:
        sys.exit(__doc__)
    if "--prebuilt" in flags and "--affected" in flags:
        sys.exit(__doc__)
    return task, part, flags


def main():
    if len(sys.argv) >= 2 and sys.argv[1] == "pack":
        pack_artifacts(sys.argv[2:])
    if len(sys.argv) >= 2 and sys.argv[1] == "build":
        flags = set(sys.argv[2:])
        if flags - {"--affected"}:
            sys.exit(__doc__)
        parts = load_parts()
        check_integration_tasks(parts)
        sys.exit(0 if run_build(parts, "--affected" in flags) else 1)
    task, part, flags = parse_args()
    parts = load_parts()
    if part != "all" and part not in parts:
        sys.exit(f"Unknown part: {part}")
    if "--check" in flags:
        check_integration_tasks(parts, None if part == "all" else part)
        names = list(parts) if part == "all" else [part]
        affected = False
        for name in names:
            if not part_tasks(task, parts, name, False):
                if part == "all":
                    continue
                sys.exit(f"{task} ({name}): no such task")
            if part_tasks(task, parts, name, "--affected" in flags):
                affected = True
        print(f"affected={'true' if affected else 'false'}")
        return
    check_integration_tasks(parts, None if part == "all" else part)
    if "--no-run" in flags:
        sys.exit(0 if run_no_run(task, part, parts, "--affected" in flags) else 1)
    if "--prebuilt" in flags:
        sys.exit(0 if run_prebuilt(task, part, parts) else 1)
    names = list(parts) if part == "all" else [part]
    passed = True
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
            passed &= run_group(task, name, group, folders, excluded)
    sys.exit(0 if passed else 1)


if __name__ == "__main__":
    main()
