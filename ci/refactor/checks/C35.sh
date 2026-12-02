#!/usr/bin/env bash
set -uo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../../.." || exit

suites=$(find . \( -name .git -o -name target -o -name node_modules \) -prune -o -type d -path '*/tests/api' -print | sed 's|^\./||; s|/tests/api$||' | sort)
moon query projects 2>/dev/null | python3 -B -c '
import json, sys

wanted = {"integration": "sqlite", "integration-postgres": "postgres"}
try:
    projects = {project["source"]: project for project in json.load(sys.stdin)["projects"]}
except (ValueError, KeyError, TypeError) as error:
    sys.exit("Unreadable moon project graph: {!r}".format(error))

problems = [] if sys.argv[1].split() else ["No tests/api folder found"]
for folder in sys.argv[1].split():
    project = projects.get(folder)
    if project is None:
        problems.append("{}: no moon project".format(folder))
        continue
    tasks = project.get("tasks") or {}
    for name, database in wanted.items():
        task = tasks.get(name)
        if task is None:
            problems.append("{}: no {} task".format(folder, name))
            continue
        if (task.get("env") or {}).get("LOREBAY_TEST_DATABASE") != database:
            problems.append("{}: {} does not set LOREBAY_TEST_DATABASE={}".format(folder, name, database))
        if (task.get("options") or {}).get("runInCI", True) in (False, "skip"):
            problems.append("{}: {} does not run in CI".format(folder, name))
        if task.get("command") != "cargo" or task.get("args", [])[:3] != ["test", "--test", "api"]:
            problems.append("{}: {} does not run cargo test --test api".format(folder, name))

for problem in problems:
    print(problem)
sys.exit(1 if problems else 0)
' "$suites"
