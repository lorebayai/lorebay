import json
import re
import urllib.parse
from pathlib import Path


DIRECTORY = Path(__file__).resolve().parent
WORKSPACE = DIRECTORY.parents[1]
OPERATORS = {"equals", "contains", "at_least", "nonempty", "count", "absent", "matches", "after"}
HARNESSES = {"claude", "codex", "antigravity"}
SCENARIOS = range(1, 28)
TWO_ORGANIZATIONS = 26
SLUG = r"[a-z0-9]([a-z0-9-]*[a-z0-9])?"


class RunInterrupted(Exception):
    pass


class ConfigurationError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise ConfigurationError(message)


def outside(path):
    require(Path(path).expanduser().is_absolute(), "Runtime paths must be absolute")
    result = Path(path).expanduser().resolve()
    require(not result.is_relative_to(WORKSPACE), "Runtime paths must be outside the checkout")
    return result


def validate_action(action):
    require(isinstance(action, dict), "Actions must be objects")
    require(sum(key in action for key in ("cli", "tool", "query", "click")) == 1, "An action needs exactly one caller")
    require(set(action) <= {"cli", "tool", "query", "click", "request", "person", "agent", "arguments", "save",
                            "failure"}, "Unknown action field")
    if "click" in action:
        require(action["click"] in {"approve", "decline"} and isinstance(action.get("request"), str),
                "A click approves or declines one request")
    if "query" in action:
        validate_query(action["query"])


def validate_query(query):
    require(isinstance(query, dict), "Queries must be objects")
    require(("cli" in query) != ("variable" in query), "A query needs exactly one source")
    require(set(query) <= {"cli", "person", "where", "select", "path", "variable", "download"}, "Unknown query field")


def _validate_rel_paths(paths, label):
    require(isinstance(paths, list), f"{label} must be a list")
    for raw in paths:
        require(isinstance(raw, str) and raw and not Path(raw).is_absolute(), f"Invalid {label} path")
        require(".." not in Path(raw).parts, f"Relative {label} path cannot traverse upward")


def load_scenarios():
    scenarios = [json.loads(path.read_text()) for path in sorted((DIRECTORY / "scenarios").glob("*.json"))]
    require([row["number"] for row in scenarios] == list(SCENARIOS), f"Expected scenarios 1 through {SCENARIOS[-1]}")
    for row in scenarios:
        required = {"number", "name", "harnesses", "roles", "starting_state", "steps", "questions"}
        require(
            required <= set(row) <= required | {"worktrees", "folders", "repos", "require_skill_load"},
            "Invalid scenario fields",
        )
        if "require_skill_load" in row:
            require(isinstance(row["require_skill_load"], bool), "Invalid scenario require_skill_load")
        if "worktrees" in row:
            _validate_rel_paths(row["worktrees"], "worktrees")
        if "folders" in row:
            _validate_rel_paths(row["folders"], "folders")
        if "repos" in row:
            _validate_rel_paths(row["repos"], "repos")
        require(row["harnesses"] and set(row["harnesses"]) <= HARNESSES, "Invalid harnesses")
        require(row["roles"] and row["questions"] and row["starting_state"], "Scenario is incomplete")
        require(any("turn" in step for step in row["steps"]), "Scenario needs a person's turn")
        require(any(step.get("expect") for step in row["steps"]), "Scenario needs end-state expectations")
        for action in row["starting_state"]:
            if isinstance(action, dict):
                validate_action(action)
        for step in row["steps"]:
            allowed = {
                "turn", "role", "new_session", "session", "renewal_due",
                "wait_seconds", "action", "expect", "compact", "workdir", "unreachable", "folder_setup",
            }
            require(set(step) <= allowed, "Unknown step field")
            if "wait_seconds" in step:
                wait_seconds = step["wait_seconds"]
                require(
                    isinstance(wait_seconds, int) and not isinstance(wait_seconds, bool) and wait_seconds > 0,
                    "Invalid step wait_seconds",
                )
                require(
                    not any(key in step for key in ("turn", "compact", "renewal_due", "unreachable", "folder_setup")),
                    "wait_seconds cannot combine with a turn",
                )
            if "session" in step:
                require(isinstance(step["session"], str) and bool(step["session"].strip()), "Invalid step session")
                require(not step.get("new_session"), "session and new_session cannot combine")
            if "renewal_due" in step:
                require(isinstance(step["renewal_due"], bool), "Invalid step renewal_due")
                require("turn" in step, "renewal_due requires a turn")
            if "folder_setup" in step:
                fs = step["folder_setup"]
                require(
                    isinstance(fs, dict)
                    and set(fs) == {"folder", "space", "space_id"}
                    and all(isinstance(fs[k], str) and fs[k] for k in fs),
                    "Invalid folder_setup",
                )
            if "turn" in step or step.get("compact"):
                require(step.get("role", "primary") in row["roles"], "Unknown turn role")
            if "action" in step:
                validate_action(step["action"])
            for expectation in step.get("expect", []):
                require(expectation["op"] in OPERATORS, "Unknown expectation operator")
                require("label" in expectation and "query" in expectation, "Expectation needs a label and query")
                validate_query(expectation["query"])
                if expectation["op"] in {"contains", "absent", "matches", "after"}:
                    require(isinstance(expectation.get("value"), str), "Text expectations need a string")
                if expectation["op"] in {"count", "at_least"}:
                    require(isinstance(expectation.get("value"), int) and expectation["value"] >= 0,
                            "Count expectations need a nonnegative integer")
    return scenarios


def load_configuration(path):
    path = outside(path)
    config = json.loads(path.read_text())
    return validate_configuration(config)


def validate_configuration(config):
    required = {"origin", "namespace", "authority", "people", "script_agents", "homes", "cli", "output", "scenarios",
                "harnesses"}
    require(required <= set(config), "Missing configuration keys")
    require(set(config) <= required | {"timeout", "second"}, "Unknown configuration key")
    origin = urllib.parse.urlsplit(config["origin"])
    require(origin.scheme in {"http", "https"} and origin.netloc and not origin.username and not origin.password
            and origin.path in {"", "/"} and not origin.query and not origin.fragment, "Invalid origin")
    require(config["authority"] or origin.scheme == "http", "HTTPS requires an authority")
    require(isinstance(config["namespace"], str) and re.fullmatch(SLUG, config["namespace"]), "Invalid namespace")
    config["output"] = str(outside(config["output"]))
    require(config["scenarios"] and set(config["scenarios"]) <= set(SCENARIOS), "Invalid scenario selection")
    if "second" in config or TWO_ORGANIZATIONS in config["scenarios"]:
        second = config.get("second")
        require(isinstance(second, str) and re.fullmatch(SLUG, second) and second != config["namespace"],
                f"Scenario {TWO_ORGANIZATIONS} needs second, the slug of another organization than namespace")
    require(config["harnesses"] and set(config["harnesses"]) <= HARNESSES, "Invalid harness selection")
    if "antigravity" in config["harnesses"]:
        require("antigravity" in config["homes"], "Selecting antigravity requires homes.antigravity")
    require(set(config["people"]) == {"owner", "other", "admin"}, "Configure three CLI people")
    for person in config["people"].values():
        require(set(person) == {"username", "home", "lock"} and person["username"], "Invalid CLI profile")
        person["home"] = str(outside(person["home"]))
    require(len({person["username"] for person in config["people"].values()}) == 3, "CLI people must differ")
    require(set(config["script_agents"]) == {"owner", "other"}, "Configure two script agents")
    for agent in config["script_agents"].values():
        require(set(agent) == {"agent", "command", "home", "lock"} and agent["command"], "Invalid script-agent command")
        require(isinstance(agent["agent"], str) and agent["agent"].strip(), "Invalid script-agent name")
        agent["home"] = str(outside(agent["home"]))
    require({"claude", "codex", "other"} <= set(config["homes"]) <= {"claude", "codex", "other", "antigravity"},
            "Configure three harness homes and optional antigravity")
    for name, home in config["homes"].items():
        require(set(home) == {"harness", "person", "agent", "command", "environment", "skill", "lock"},
                "Invalid home keys")
        require(home["harness"] == ("codex" if name == "other" else name), "Unexpected home harness")
        require(home["person"] == ("other" if name == "other" else "owner"), "Unexpected home person")
        require(home["command"] and all(isinstance(part, str) for part in home["command"]), "Invalid command")
        require(Path(home["skill"]).name == "SKILL.md", "Only the installed SKILL.md may be read")
        home["skill"] = str(outside(home["skill"]))
        require(Path(home["skill"]).name == "SKILL.md", "Installed skill must resolve to SKILL.md")
        require("HOME" in home["environment"], "Each harness needs its own HOME")
        outside(home["environment"]["HOME"])
        require(set(home["environment"]) <= {
            "HOME", "CLAUDE_CONFIG_DIR", "CLAUDE_PLUGIN_DATA", "CODEX_HOME", "PATH",
            "NODE_EXTRA_CA_CERTS", "CODEX_CA_CERTIFICATE", "SSL_CERT_FILE", "CURL_CA_BUNDLE", "BROWSER",
        }, "Home environment contains an unsupported key")
    require(len({home["environment"]["HOME"] for home in config["homes"].values()}) == len(config["homes"]),
            "Harness homes must differ")
    entries = [entry for section in ("people", "script_agents", "homes") for entry in config[section].values()]
    paths = []
    for entry in entries:
        entry["lock"] = str(outside(entry["lock"]))
        profile = outside(entry.get("home") or entry["environment"]["HOME"])
        require(Path(entry["lock"]) == profile.parent / ".locks" / (profile.name + ".lock"),
                "Home lock must use the profile's shared lock path")
        paths.append(profile)
    require(len(set(paths)) == len(paths), "Each role requires a distinct home")
    require(len({entry["lock"] for entry in entries}) == len(entries), "Each role requires a distinct home lock")
    return config
