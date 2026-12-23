#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname -- "${BASH_SOURCE[0]}")/.."

python3 - <<'PY'
import json
import os
from pathlib import Path
import re
import shlex
import sys
import urllib.parse

errors = []
URL_PATTERN = re.compile(r"""https?://[^\s"'`<>)\]]+""")
MCP_PATH_PATTERN = re.compile(r"""(?<![A-Za-z0-9_.-])/mcp(?=$|[\s"'`)\]/.,:?#])""")
USER_CONFIG_URL_PATTERN = re.compile(r"^\$\{user_config\.([A-Za-z0-9_]+)\}$")


def load(path):
    try:
        data = json.loads(Path(path).read_text())
    except (OSError, ValueError) as error:
        errors.append(f"{path}: {error}")
        return {}
    if isinstance(data, dict):
        return data
    errors.append(f"{path}: is not a JSON object")
    return {}


marketplaces = {
    ".claude-plugin/marketplace.json": "./skill",
    ".agents/plugins/marketplace.json": {"source": "local", "path": "./skill"},
}
for path, source in marketplaces.items():
    marketplace = load(path)
    if marketplace.get("name") != "lorebay":
        errors.append(f"{path}: the marketplace is not named lorebay")
    plugins = marketplace.get("plugins", [])
    if [(p.get("name"), p.get("source")) for p in plugins] != [("lorebay", source)]:
        errors.append(f"{path}: the plugins are not exactly lorebay at ./skill")
    for entry in [marketplace, *plugins]:
        for key in ("version", "mcpServers"):
            if key in entry:
                errors.append(f"{path}: has {key}")

claude_path, codex_path = (
    "skill/.claude-plugin/plugin.json",
    "skill/.codex-plugin/plugin.json",
)
claude, codex = load(claude_path), load(codex_path)
shared_fields = (
    "name",
    "description",
    "author",
    "homepage",
    "repository",
    "license",
    "skills",
    "hooks",
)
for field in shared_fields:
    if field not in claude:
        errors.append(f"{claude_path}: lacks {field}")
    if field not in codex:
        errors.append(f"{codex_path}: lacks {field}")
    if field in claude and field in codex and claude[field] != codex[field]:
        errors.append(f"{claude_path} and {codex_path} differ on {field}")

required_skills = {"./lorebay", "./stop-reminder", "./choose", "./clear-choice", "./status"}
for path, manifest in ((claude_path, claude), (codex_path, codex)):
    skills = manifest.get("skills")
    if (
        manifest.get("name") != "lorebay"
        or not isinstance(skills, list)
        or not skills
        or skills[0] != "./lorebay"
        or not required_skills.issubset(skills)
        or any(not isinstance(s, str) or not s.startswith("./") for s in skills)
    ):
        errors.append(f"{path}: is not the plugin lorebay with ./lorebay first and required command skills")
    if manifest.get("hooks") != "./hooks/hooks.json":
        errors.append(f"{path}: hooks is not ./hooks/hooks.json")
    if "version" in manifest:
        errors.append(f"{path}: has version")

listed_skills = claude.get("skills") if isinstance(claude.get("skills"), list) else []
for skill_rel in listed_skills:
    if not isinstance(skill_rel, str) or not skill_rel.startswith("./"):
        continue
    skill_dir = Path("skill") / skill_rel.removeprefix("./")
    skill_md = skill_dir / "SKILL.md"
    if not skill_md.is_file():
        errors.append(f"{skill_md}: missing")
    if skill_rel == "./lorebay":
        continue
    openai_yaml = skill_dir / "agents" / "openai.yaml"
    if not openai_yaml.is_file():
        errors.append(f"{openai_yaml}: missing")
    else:
        yaml_text = openai_yaml.read_text(encoding="utf-8")
        if not re.search(r"(?m)^\s*allow_implicit_invocation:\s*false\s*$", yaml_text):
            errors.append(f"{openai_yaml}: does not set allow_implicit_invocation: false")

for key in ("mcpServers", "userConfig"):
    if key in codex:
        errors.append(f"{codex_path}: has {key}")

user_config = claude.get("userConfig", {})
if "userConfig" in claude and not isinstance(user_config, dict):
    errors.append(f"{claude_path}: userConfig is not an object")
    user_config = {}

mcp_servers = claude.get("mcpServers")
if mcp_servers is not None:
    if not isinstance(mcp_servers, dict) or not mcp_servers:
        errors.append(f"{claude_path}: mcpServers must be a non-empty object")
    else:
        for server_name, server_cfg in mcp_servers.items():
            url = server_cfg.get("url") if isinstance(server_cfg, dict) else None
            match = USER_CONFIG_URL_PATTERN.match(url) if isinstance(url, str) else None
            if not match:
                errors.append(
                    f"{claude_path}: mcpServers.{server_name}.url must use ${{user_config.<key>}}"
                )
            elif match.group(1) not in user_config:
                errors.append(
                    f"{claude_path}: mcpServers.{server_name}.url references undeclared userConfig key {match.group(1)}"
                )

if Path("skill/.mcp.json").exists():
    errors.append("skill/.mcp.json: the plugin declares an MCP server")

hooks_path = Path("skill/hooks/hooks.json")
hooks_doc = load(hooks_path)
hooks_map = hooks_doc.get("hooks")
if not isinstance(hooks_map, dict) or not hooks_map:
    errors.append(f"{hooks_path}: missing hooks map")
else:
    for event_name, matchers in hooks_map.items():
        if not isinstance(matchers, list):
            errors.append(f"{hooks_path}: {event_name} is not a list")
            continue
        for entry in matchers:
            for hook in entry.get("hooks", []) if isinstance(entry, dict) else []:
                cmd = hook.get("command") if isinstance(hook, dict) else None
                if not isinstance(cmd, str) or not cmd.strip():
                    errors.append(f"{hooks_path}: {event_name} hook missing command")
                    continue
                for token in shlex.split(cmd):
                    if token.startswith("${CLAUDE_PLUGIN_ROOT}/"):
                        rel = token.removeprefix("${CLAUDE_PLUGIN_ROOT}/")
                        target = Path("skill") / rel
                        if not target.is_file():
                            errors.append(f"{hooks_path}: missing referenced script {target}")
                        elif not os.access(target, os.X_OK):
                            errors.append(f"{hooks_path}: {target} is not executable")

antigravity_path = "skill/.antigravity-plugin/plugin.json"
antigravity = load(antigravity_path)
for field in shared_fields:
    if field not in ("skills", "hooks") and antigravity.get(field) != claude.get(field):
        errors.append(f"{claude_path} and {antigravity_path} differ on {field}")
if antigravity.get("skills") != ["./lorebay"]:
    errors.append(f"{antigravity_path}: skills is not [./lorebay]")
for key in ("hooks", "mcpServers", "userConfig", "version"):
    if key in antigravity:
        errors.append(f"{antigravity_path}: has {key}")


def commands(node):
    if isinstance(node, dict):
        if "command" in node:
            yield node["command"]
        for value in node.values():
            yield from commands(value)
    elif isinstance(node, list):
        for value in node:
            yield from commands(value)


root_hooks_path = Path("skill/hooks.json")
root_commands = list(commands(load(root_hooks_path)))
if not root_commands:
    errors.append(f"{root_hooks_path}: has no command")
for cmd in root_commands:
    tokens = shlex.split(cmd) if isinstance(cmd, str) else []
    target = Path("skill") / tokens[0] if tokens and tokens[0].startswith("./") else None
    if target is None or not target.is_file() or not os.access(target, os.X_OK):
        errors.append(f"{root_hooks_path}: {cmd!r} does not start with an executable ./ file")
    if tokens[-1:] != ["antigravity"]:
        errors.append(f"{root_hooks_path}: {cmd!r} does not end in antigravity")

for script in (Path("skill/hooks/run.sh"), Path("skill/hooks/lorebay_hook.py")):
    if not script.is_file():
        errors.append(f"{script}: missing")
    elif not os.access(script, os.X_OK):
        errors.append(f"{script}: is not executable")


def is_allowed_url(raw_url):
    parts = urllib.parse.urlsplit(raw_url)
    if parts.scheme == "https" and parts.hostname == "github.com":
        return parts.path == "/lorebayai/lorebay" or parts.path.startswith(
            ("/lorebayai/lorebay/", "/lorebayai/lorebay.git")
        )
    return parts.hostname == "lorebay.example.com"


scan_roots = (Path("skill"), Path(".claude-plugin"), Path(".agents"))
tests_root = Path("skill/tests")
for root in scan_roots:
    if not root.exists():
        continue
    for path in sorted(root.rglob("*")):
        if not path.is_file() or path.is_relative_to(tests_root):
            continue
        if path.suffix in {".pyc", ".png", ".jpg", ".ico"}:
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        for lineno, line in enumerate(text.splitlines(), 1):
            for match in URL_PATTERN.finditer(line):
                url = match.group(0).rstrip(".,;:")
                if not is_allowed_url(url):
                    errors.append(f"{path}:{lineno}: disallowed URL {url}")
            if MCP_PATH_PATTERN.search(line):
                errors.append(f"{path}:{lineno}: disallowed /mcp path")

if errors:
    print("Skill plugin violations:", file=sys.stderr)
    for error in errors:
        print(error, file=sys.stderr)
    sys.exit(1)
PY
