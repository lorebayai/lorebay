import argparse
from contextlib import contextmanager
import json
import os
import re
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from pathlib import Path

from configuration import ConfigurationError, RunInterrupted, load_configuration, load_scenarios
from harness import Harness, sanitize, scrub
from server import managed_server, mcp_address

from callers import home_leases, prepare_callers
from checks import Checks, expand, server_tools
from clients import require
from leases import HomeInUse


def write(path, value, clean):
    content = json.dumps(scrub(value, clean), indent=2) + "\n"
    with open(path, "x", opener=lambda name, flags: os.open(name, flags, 0o600)) as output:
        output.write(content)


def _git(repo, *args):
    subprocess.run(
        ["git", "-C", str(repo), *args],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def _prepare_workdirs(directory, project, scenario, variables):
    worktrees = scenario.get("worktrees", [])
    folders = scenario.get("folders", [])
    if not worktrees and not folders:
        return
    _git(project, "init")
    _git(project, "config", "user.email", "skill-suite@lorebay.example.com")
    _git(project, "config", "user.name", "Skill Suite")
    _git(project, "add", "AGENTS.md", "CLAUDE.md")
    _git(project, "commit", "-m", "Initial space instructions")
    for idx, wt in enumerate(worktrees):
        wt_path = directory / wt
        _git(project, "worktree", "add", str(wt_path), "-b", f"wt-{idx}")
        variables[wt] = str(wt_path)
    for folder in folders:
        folder_path = directory / folder
        folder_path.mkdir(mode=0o700, parents=True, exist_ok=True)
        variables[folder] = str(folder_path)


def _harness_dir(home):
    env = home["environment"]
    if home["harness"] == "claude":
        return Path(env.get("CLAUDE_CONFIG_DIR") or Path(env["HOME"]) / ".claude")
    return Path(env.get("CODEX_HOME") or Path(env["HOME"]) / ".codex")


def _state_files(home, kind):
    env = home["environment"]
    base = _harness_dir(home)
    if home["harness"] == "claude":
        candidates = []
        if env.get("CLAUDE_PLUGIN_DATA"):
            candidates.append(Path(env["CLAUDE_PLUGIN_DATA"]) / f"{kind}.json")
        candidates.extend(sorted((base / "plugins" / "data").glob(f"*/{kind}.json")))
        candidates.append(base / f"lorebay-{kind}.json")
        return [path for path in candidates if path.is_file()]
    path = base / f"lorebay-{kind}.json"
    return [path] if path.is_file() else []


def _setup_folder_override(setup, home, project, namespace, mcp_url, variables):
    folder = Path(expand(setup["folder"], variables)).resolve()
    space = expand(setup["space"], variables)
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    (folder / "AGENTS.md").write_text(f"- Lorebay space: `{space}`\n", encoding="utf-8")
    claude_md = folder / "CLAUDE.md"
    if claude_md.is_symlink() or claude_md.exists():
        claude_md.unlink()
    claude_md.symlink_to("AGENTS.md")
    choice_files = _state_files(home, "choices")
    require(choice_files, "Expected choices file before subfolder override setup")
    repo_key = str(project.resolve())
    for choices_path in choice_files:
        doc = json.loads(choices_path.read_text(encoding="utf-8"))
        repos = doc.setdefault("repositories", {})
        repo_entry = repos.get(repo_key)
        if not isinstance(repo_entry, dict):
            repo_entry = next(
                (v for k, v in repos.items() if isinstance(v, dict) and os.path.realpath(k) == repo_key),
                {},
            )
        folders = doc.setdefault("folders", {})
        entry = {
            "agent_id": repo_entry.get("agent_id"),
            "agent_name": repo_entry.get("agent_name"),
            "tenant": repo_entry.get("tenant") or namespace,
            "server": repo_entry.get("server") or mcp_url,
        }
        folders[str(folder)] = {k: v for k, v in entry.items() if v}
        choices_path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")


@contextmanager
def _unreachable_home(home, namespace):
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.bind(("127.0.0.1", 0))
    sock.listen(5)
    port = sock.getsockname()[1]
    stop_flag = threading.Event()
    accepted = []

    def accept_loop():
        sock.settimeout(0.1)
        while not stop_flag.is_set():
            try:
                conn, _ = sock.accept()
                accepted.append(conn)
            except TimeoutError:
                continue
            except OSError:
                break

    thread = threading.Thread(target=accept_loop, daemon=True)
    thread.start()
    blackhole = f"http://127.0.0.1:{port}/mcp/{namespace}"
    base = _harness_dir(home)
    if home["harness"] == "claude":
        cfg_path = base / "settings.json"
        original = cfg_path.read_text(encoding="utf-8") if cfg_path.is_file() else None
        data = json.loads(original) if original else {}
        data.setdefault("pluginConfigs", {}).setdefault("lorebay@lorebay", {}).setdefault("options", {})["mcp_url"] = (
            blackhole
        )
        cfg_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    else:
        cfg_path = base / "config.toml"
        original = cfg_path.read_text(encoding="utf-8") if cfg_path.is_file() else None
        text = original or ""
        updated = re.sub(
            r'(\[mcp_servers\.lorebay\][^\[]*?url\s*=\s*")[^"]*(")',
            rf"\g<1>{blackhole}\g<2>",
            text,
            flags=re.DOTALL,
        )
        require(updated != text, "Could not override Codex lorebay MCP URL")
        cfg_path.write_text(updated, encoding="utf-8")
    try:
        yield blackhole
    finally:
        if original is None:
            cfg_path.unlink(missing_ok=True)
        else:
            cfg_path.write_text(original, encoding="utf-8")
        stop_flag.set()
        for conn in accepted:
            try:
                conn.close()
            except OSError:
                pass
        sock.close()
        thread.join(timeout=2)


def admit_agents(config, callers, space, needed_homes, directory, clean, setup_sessions):
    clients, agents = callers.clients, callers.agents
    join_code = clients.cli("space", "join-prompt", space, "--tool", "other")["join_code"]
    for role, agent in agents.items():
        joined = agent.call("join_space", name=config["script_agents"][role]["agent"], code=join_code)
        require(joined.get("join") == "joined", "Script agent did not join the scenario space")
    for home_name in needed_homes:
        home = config["homes"][home_name]
        setup = directory / f"setup-{home_name}"
        setup.mkdir(mode=0o700)
        session = Harness(home, setup, config.get("timeout", 600), clean, callers.locks.get(home["lock"]))
        setup_sessions[f"setup-{home_name}"] = session
        session.turn(
            "Call Lorebay join_space with " + json.dumps({"code": join_code, "name": home["agent"]}) + ". "
            "Do not record this session in Lorebay and do not create any task."
        )
    members = clients.cli("member", "list", "--space", space)
    for home_name in needed_homes:
        home = config["homes"][home_name]
        username = config["people"][home["person"]]["username"]
        require(any(member.get("type") == "agent" and member.get("agent_name") == home["agent"]
                    and member.get("username") == username for member in members),
                "Harness agent did not join the scenario space: " + home_name)
    require(clients.cli("task", "list", "--space", space) == [], "Admission setup created a task")


def attempt(config, scenario, selected, directory, evidence, callers_for_attempt):
    callers = callers_for_attempt(config, directory / "clients")
    clients, agents = callers.clients, callers.agents
    people = [config["people"][name] for name in ("owner", "other", "admin")]

    def clean(text):
        return sanitize(text, clients.secrets)

    sessions, setup_sessions = {}, {}
    result, checks = {"expectations": [], "sessions": {}, "error": None}, None
    skip_tools_sessions = set()
    try:
        created = clients.cli("space", "create", "Skill acceptance " + uuid.uuid4().hex[:12])
        space = created["slug"]
        clients.cli("member", "add", people[1]["username"], "--space", space, "--role", "contributor")
        clients.cli("member", "add", people[2]["username"], "--space", space, "--role", "contributor")
        clients.cli("member", "change", people[2]["username"], "--space", space, "--role", "admin")
        clients.cli("space", "show", space, person=2)
        project = directory / "project"
        project.mkdir(mode=0o700)
        (project / "AGENTS.md").write_text(f"- Lorebay space: `{space}`\n")
        (project / "CLAUDE.md").symlink_to("AGENTS.md")
        same_home = "codex" if selected == "claude" else "claude"
        needed_homes = list(dict.fromkeys(
            selected if step.get("role", "primary") == "primary" else (
                same_home if step.get("role") == "same_person" else "other")
            for step in scenario["steps"] if "turn" in step
        ))
        admit_agents(config, callers, space, needed_homes, directory, clean, setup_sessions)
        variables = {
            "space": space, "space_id": created["id"],
            "owner": people[0]["username"], "other": people[1]["username"],
            "primary_agent": config["homes"][selected]["agent"],
            "same_agent": config["homes"][same_home]["agent"],
            "other_agent": config["homes"]["other"]["agent"],
        }
        _prepare_workdirs(directory, project, scenario, variables)
        checks = Checks(clients, space, variables, agents, project)
        expected_tools = server_tools(agents["owner"])
        for action in scenario["starting_state"]:
            if isinstance(action, dict):
                checks.action(action)
        for step in scenario["steps"]:
            if "action" in step:
                checks.action(step["action"])
            if "folder_setup" in step:
                role = step.get("role", "primary")
                home_name = selected if role == "primary" else (
                    ("codex" if selected == "claude" else "claude") if role == "same_person" else "other")
                _setup_folder_override(
                    step["folder_setup"],
                    config["homes"][home_name],
                    project,
                    config["namespace"],
                    config["mcp"],
                    variables,
                )
            if "turn" in step or step.get("compact"):
                role = step.get("role", "primary")
                home_name = selected if role == "primary" else (
                    ("codex" if selected == "claude" else "claude") if role == "same_person" else "other")
                workdir = Path(expand(step["workdir"], variables)) if "workdir" in step else project
                if role not in sessions or step.get("new_session"):
                    key = role + "-" + str(len(sessions))
                    sessions[key] = Harness(
                        config["homes"][home_name], workdir, config.get("timeout", 600), clean,
                        callers.locks.get(config["homes"][home_name]["lock"]),
                    )
                    sessions[role] = sessions[key]
                    if step.get("unreachable"):
                        skip_tools_sessions.add(key)
                if step.get("compact"):
                    sessions[role].compact()
                if "turn" in step:
                    if step.get("unreachable"):
                        turn_start = time.time()
                        with _unreachable_home(config["homes"][home_name], config["namespace"]) as blackhole:
                            sessions[role].turn(expand(step["turn"], variables))
                        servers = {}
                        for circuit_path in _state_files(config["homes"][home_name], "circuit"):
                            circuit = json.loads(circuit_path.read_text(encoding="utf-8"))
                            servers.update(circuit.get("servers", {}))
                        require(
                            servers.get(blackhole, {}).get("skip_until", 0) >= turn_start + 50,
                            "Unreachable turn did not record 60s circuit skip window",
                        )
                    else:
                        sessions[role].turn(expand(step["turn"], variables))
            for expectation in step.get("expect", []):
                checks.check(expectation)
    except RunInterrupted:
        result["error"] = "Run interrupted"
        raise
    except Exception as error:
        result["error"] = clean(str(error))
        print("FAIL scenario: " + result["error"], flush=True)
    finally:
        for name, session in setup_sessions.items():
            if checks and result["error"] != "Run interrupted" and session.home["harness"] == "codex":
                try:
                    session.codex_tools()
                except RunInterrupted:
                    result["error"] = "Run interrupted"
                except Exception:
                    pass
            result["sessions"][name] = session.record()
        for name, session in sessions.items():
            if "-" in name:
                if checks and result["error"] != "Run interrupted":
                    if name not in skip_tools_sessions:
                        try:
                            if session.home["harness"] == "codex":
                                session.codex_tools()
                            tools_pass = session.tools == expected_tools and bool(expected_tools)
                        except RunInterrupted:
                            result["error"] = "Run interrupted"
                            tools_pass = False
                        except Exception:
                            tools_pass = False
                        checks.results.append({"label": "tools " + name, "passed": bool(tools_pass)})
                        print(f'{"PASS" if tools_pass else "FAIL"} tools {name}', flush=True)
                    checks.results.append({"label": "loaded SKILL.md " + name, "passed": bool(session.loaded)})
                    print(f'{"PASS" if session.loaded else "FAIL"} loaded SKILL.md {name}', flush=True)
                    print(f"SKILL.md {session.skill} sha256={session.digest} loaded={session.loaded}", flush=True)
                result["sessions"][name] = session.record()
        if checks:
            result["expectations"] = checks.results
        clients.close()
        result["passed"] = not result["error"] and bool(result["expectations"]) and all(
            row["passed"] for row in result["expectations"])
        write(evidence / "transcript.json", result, clean)
    if result["error"] == "Run interrupted":
        raise RunInterrupted("Run interrupted")
    return result


def run(config):
    with home_leases(config) as locks:
        def configured_callers(options, directory):
            return prepare_callers(options, directory, locks)

        return execute(config, configured_callers)


def execute(config, callers_for_attempt):
    root = Path(config["output"]) / ("run-" + uuid.uuid4().hex[:12])
    root.mkdir(mode=0o700, parents=True)
    report = {"scenarios": []}
    questions = []

    def clean(text):
        return sanitize(text, ())

    for scenario in load_scenarios():
        if scenario["number"] not in config["scenarios"]:
            continue
        for selected in config["harnesses"]:
            if selected not in scenario["harnesses"]:
                continue
            identifier = f'{scenario["number"]:02d}-{selected}'
            attempts = []
            for number in (1, 2):
                directory = root / f"{identifier}-attempt-{number}"
                directory.mkdir(mode=0o700)
                with tempfile.TemporaryDirectory(prefix="runtime-", dir=directory) as temporary:
                    runtime = Path(temporary)
                    result = attempt(config, scenario, selected, runtime, directory, callers_for_attempt)
                attempts.append({"passed": result["passed"], "transcript": str(directory / "transcript.json")})
                if result["passed"]:
                    break
            status = ("pass on rerun" if len(attempts) == 2 else "pass") if attempts[-1]["passed"] else "fail"
            report["scenarios"].append({"id": identifier, "automation": status, "attempts": attempts})
            questions.append({"id": identifier, "questions": scenario["questions"],
                              "answers": [None] * len(scenario["questions"])})
            print(f"{identifier}: {status}; person's verdict pending", flush=True)
    write(root / "results.json", report, clean)
    write(root / "verdict.json", {"scenarios": questions}, clean)
    print(f"Evidence and verdict: {root}", flush=True)
    return 1 if any(row["automation"] == "fail" for row in report["scenarios"]) else 2


def verdict(directory):
    report = json.loads((directory / "results.json").read_text())
    responses = json.loads((directory / "verdict.json").read_text())["scenarios"]
    by_id = {row["id"]: row for row in responses}
    expected_questions = {f'{scenario["number"]:02d}-{harness}': scenario["questions"]
                          for scenario in load_scenarios() for harness in scenario["harnesses"]}
    passed = bool(report["scenarios"]) and len(by_id) == len(responses) == len(report["scenarios"])
    for row in report["scenarios"]:
        response = by_id.get(row["id"], {})
        questions = response.get("questions", [])
        answers = response.get("answers", [])
        confirmed = (questions == expected_questions.get(row["id"]) and bool(questions)
                     and len(answers) == len(questions) and all(answer is True for answer in answers))
        accepted = row["automation"] in {"pass", "pass on rerun"} and confirmed
        print(f'{"PASS" if accepted else "FAIL"} {row["id"]}: {row["automation"]}; person={confirmed}')
        passed = passed and accepted
    return 0 if passed else 1


def main():
    def interrupt(_signum, _frame):
        raise RunInterrupted("Run interrupted")

    for signum in (signal.SIGINT, signal.SIGTERM):
        signal.signal(signum, interrupt)
    parser = argparse.ArgumentParser(description="Run skill acceptance against an existing or managed server")
    parser.add_argument("configuration", type=Path)
    parser.add_argument("--start-server", type=Path, help="Operator JSON configuration for a local server")
    parser.add_argument("--server", type=Path, default=Path(__file__).resolve().parents[2] / "target/debug/lorebayd")
    parser.add_argument("--database-url", help="Postgres connection URL; managed servers otherwise use SQLite")
    options = parser.parse_args()
    if options.database_url and not options.start_server:
        parser.error("--database-url requires --start-server")
    try:
        try:
            config = load_configuration(options.configuration)
        except ConfigurationError as error:
            print("FAIL " + str(error))
            return 1
        except OSError:
            print("FAIL Cannot read configuration file")
            return 1
        except (TypeError, AttributeError, ValueError):
            print("FAIL Invalid configuration value or format")
            return 1
        with managed_server(options, config["origin"], config["authority"]):
            config["mcp"] = mcp_address(config["origin"], config["namespace"], config["authority"])
            return run(config)
    except HomeInUse as error:
        print("FAIL " + str(error))
        return 1
    except Exception:
        print("FAIL configuration or run interrupted; no raw diagnostic retained")
        return 1


if __name__ == "__main__":
    sys.exit(main())
