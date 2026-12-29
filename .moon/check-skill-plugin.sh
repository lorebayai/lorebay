#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname -- "${BASH_SOURCE[0]}")/.."

python3 - "$@" <<'PY'
from datetime import datetime, timedelta, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tomllib
import urllib.parse

unknown_flags = set(sys.argv[1:]) - {"--stamp", "--check-version"}
if unknown_flags:
    sys.exit(f"Unrecognized flags: {', '.join(sorted(unknown_flags))}")
stamp = "--stamp" in sys.argv[1:]
exact_version = stamp or "--check-version" in sys.argv[1:]
errors = []
URL_PATTERN = re.compile(r"""https?://[^\s"'`<>)\]]+""")
MCP_PATH_PATTERN = re.compile(r"""(?<![A-Za-z0-9_.-])/mcp(?=$|[\s"'`)\]/.,:?#])""")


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

required_skills = {"./skills/lorebay", "./skills/stop-reminder", "./skills/choose", "./skills/clear-choice", "./skills/status", "./skills/unattended-run", "./skills/use"}
for path, manifest in ((claude_path, claude), (codex_path, codex)):
    skills = manifest.get("skills")
    if (
        manifest.get("name") != "lorebay"
        or not isinstance(skills, list)
        or not skills
        or skills[0] != "./skills/lorebay"
        or not required_skills.issubset(skills)
        or any(not isinstance(s, str) or not s.startswith("./") for s in skills)
    ):
        errors.append(f"{path}: is not the plugin lorebay with ./skills/lorebay first and required command skills")
    if manifest.get("hooks") != "./hooks/hooks.json":
        errors.append(f"{path}: hooks is not ./hooks/hooks.json")

# Anthropic's directory requires a version; Claude Code updates an install only when it changes.
release = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]


def plugin_content_hash():
    skill_root = Path("skill")
    skipped_names = {"README.md", "AGENTS.md", "CLAUDE.md", "moon.yml", ".DS_Store"}
    digest = hashlib.sha256()
    raw_paths = None
    if Path(".git").exists():
        listed = subprocess.run(
            ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", "skill"],
            capture_output=True,
            check=False,
        )
        if listed.returncode == 0:
            raw_paths = [Path(p) for p in listed.stdout.decode("utf-8").split("\0") if p]
    if raw_paths is None:
        raw_paths = list(skill_root.rglob("*"))
    paths = []
    for path in raw_paths:
        if not path.is_file():
            continue
        rel = path.relative_to(skill_root)
        if (
            rel.parts[0] == "tests"
            or "__pycache__" in rel.parts
            or rel.suffix == ".pyc"
            or rel.name in skipped_names
        ):
            continue
        paths.append((rel.as_posix(), path))
    for rel_posix, path in sorted(paths):
        digest.update(rel_posix.encode("utf-8") + b"\0")
        if rel_posix == ".claude-plugin/plugin.json":
            parsed = json.loads(path.read_text(encoding="utf-8"))
            if isinstance(parsed, dict):
                parsed = {k: v for k, v in parsed.items() if k != "version"}
            digest.update(json.dumps(parsed, sort_keys=True).encode("utf-8"))
        else:
            digest.update(path.read_bytes())
    return digest.hexdigest()[:8]


content_hash = plugin_content_hash()
version = claude.get("version")
version_pattern = rf"^{re.escape(release)}\+\d{{12}}\.{re.escape(content_hash)}$"
if stamp:
    if not isinstance(version, str) or not re.fullmatch(version_pattern, version):
        now_dt = datetime.now(timezone.utc).replace(second=0, microsecond=0)
        prev_match = (
            re.fullmatch(rf"{re.escape(release)}\+(\d{{12}})\.[0-9a-f]{{8}}", version)
            if isinstance(version, str)
            else None
        )
        if prev_match:
            prev_dt = datetime.strptime(prev_match.group(1), "%Y%m%d%H%M").replace(tzinfo=timezone.utc)
            if now_dt <= prev_dt:
                now_dt = prev_dt + timedelta(minutes=1)
        stamp_time = now_dt.strftime("%Y%m%d%H%M")
        stamped = f"{release}+{stamp_time}.{content_hash}"
        raw_manifest = Path(claude_path).read_text(encoding="utf-8")
        updated_manifest, count = re.subn(
            r'(?m)^([ \t]*"version"[ \t]*:[ \t]*)"[^"]*"',
            rf'\1"{stamped}"',
            raw_manifest,
            count=1,
        )
        if count != 1:
            errors.append(f"{claude_path}: could not locate version line to stamp")
        else:
            Path(claude_path).write_text(updated_manifest, encoding="utf-8")
            claude["version"] = stamped
            version = stamped
if exact_version:
    pattern, expected = version_pattern, f"{release}+<yyyymmddhhmm>.{content_hash}"
    hint = "bash .moon/check-skill-plugin.sh --stamp writes it"
else:
    # An ordinary pull request leaves the version alone, so two plugin changes don't conflict on it.
    pattern = r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?\+\d{12}\.[0-9a-f]{8}$"
    expected, hint = "<x.y.z>+<yyyymmddhhmm>.<8-hex>", "keep main's version line"
if not isinstance(version, str) or not re.fullmatch(pattern, version):
    errors.append(f"{claude_path}: version is {version!r}, expected {expected}; {hint}")
if "version" in codex:
    errors.append(f"{codex_path}: has version")
if not Path("skill/.claude-plugin/icon.png").is_file():
    errors.append("skill/.claude-plugin/icon.png: missing")

listed_skills = claude.get("skills") if isinstance(claude.get("skills"), list) else []
for skill_rel in listed_skills:
    if not isinstance(skill_rel, str) or not skill_rel.startswith("./"):
        continue
    skill_dir = Path("skill") / skill_rel.removeprefix("./")
    skill_md = skill_dir / "SKILL.md"
    if not skill_md.is_file():
        errors.append(f"{skill_md}: missing")
    if skill_rel == "./skills/lorebay":
        continue
    openai_yaml = skill_dir / "agents" / "openai.yaml"
    if not openai_yaml.is_file():
        errors.append(f"{openai_yaml}: missing")
    else:
        yaml_text = openai_yaml.read_text(encoding="utf-8")
        if not re.search(r"(?m)^\s*allow_implicit_invocation:\s*false\s*$", yaml_text):
            errors.append(f"{openai_yaml}: does not set allow_implicit_invocation: false")

for path, manifest in ((claude_path, claude), (codex_path, codex)):
    for key in ("mcpServers", "userConfig"):
        if key in manifest:
            errors.append(f"{path}: has {key}")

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
    if field != "hooks" and antigravity.get(field) != claude.get(field):
        errors.append(f"{claude_path} and {antigravity_path} differ on {field}")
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
