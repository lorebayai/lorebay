#!/usr/bin/env python3
"""Generate docs/reference/scripts/cli.md from live clap --help output."""

from pathlib import Path
import os
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent.parent
OUT = ROOT / "docs/reference/scripts/cli.md"
ROOT_SKIP = {"-h", "--help", "-V", "--version"}
SUB_SKIP = {"-h", "--help"}
LONG_FLAG = re.compile(r"(?:(-[a-zA-Z]),\s*)?(--[a-z0-9][a-z0-9-]*)(?:\s+(<[^>]+>|\[[^\]]+\]))?(?:\.\.\.)?")
ANGLE_PROSE = re.compile(r"(?<!`)(<[a-zA-Z0-9_-]+>(?:/<[a-zA-Z0-9_-]+>)?)(?!`)")
USAGE_OVERRIDE = {
    ("lorebay", "request", "answer"): "lorebay request answer [OPTIONS] <REQUEST> <ANSWER|--option <ID>>",
}
MULTI_GROUP_COMMANDS = {
    ("lorebay", "knowledge", "edit"),
    ("lorebay", "person", "change"),
    ("lorebay", "profile", "change"),
    ("lorebay", "request", "change"),
    ("lorebay", "space", "change"),
    ("lorebay", "task", "change"),
}
EXTRA_NOTES = {
    ("lorebay", "agent", "sign-ins"): "Conditional requirement: `--sponsor` requires `<AGENT>`.",
    ("lorebay", "audit", "list"): "Conflict: `--csv` cannot be combined with `--json` or `--after`.",
    ("lorebay", "file", "link"): "Conditional requirements: `--person` requires `--audience people`; `--copy` requires `--taken-at` and `--taken-at` requires `--copy`.",
    ("lorebay", "goal", "change"): "Conflict: `--budget` cannot be combined with `--no-budget`.",
    ("lorebay", "goal", "gate"): "Requirements: requires `--add`, `--edit`, or `--remove`; `--add` requires `--person`.",
    ("lorebay", "goal", "propose"): "Requirements: a new proposal requires `--outcome`, `--due`, and at least one check; changing an existing goal requires `--rationale`; each `--gate` requires `--person`. Conflict: `--budget` cannot be combined with `--no-budget`.",
    ("lorebay", "goal", "set"): "Requirements: at least one check is required; each `--gate` requires `--person`.",
    ("lorebay", "goal", "update"): "Conflict: `--done` cannot be combined with `--stopped`.",
    ("lorebay", "knowledge", "approve"): "Conflict: `--content`, `--content-file`, and `--body-file` cannot be combined.",
    ("lorebay", "knowledge", "decline"): "Conditional requirements: `--duplicate-of` requires `--reason` and is required when `--reason duplicate`.",
    ("lorebay", "knowledge", "edit"): "Conflict: `--content` cannot be combined with `--content-file`.",
    ("lorebay", "knowledge", "erase"): "Requirements: requires exactly one of `<ENTRY>` or `--proposal`.",
    ("lorebay", "knowledge", "not-me"): "Requirements: requires exactly one of `--version` or `--mark`.",
    ("lorebay", "knowledge", "review-date"): "Requirements: requires exactly one of `--on` or `--clear`.",
    ("lorebay", "person", "add"): "Conflict: `--id` cannot be combined with `--username`.",
    ("lorebay", "request", "approve"): "Conflicts: `--hash` cannot be combined with `--version`; `--content`, `--content-file`, and `--body-file` cannot be combined.",
    ("lorebay", "request", "change"): "Conflict: `--content` cannot be combined with `--content-file`.",
    ("lorebay", "request", "list"): "Conditional requirements: `--status` and `--keyword` require `--space`; `--agent` requires `--relayed`. Conflict: `--relayed` cannot be combined with `--status` or `--keyword`.",
    ("lorebay", "request", "revise"): "Conflict: `--content` cannot be combined with `--content-file`.",
    ("lorebay", "server", "setup-link"): "Requirements: requires `<PERSON>` or `--id`.",
    ("lorebay", "space", "leave"): "Repeatability: `--goal <GOAL=PERSON>` may be repeated.",
    ("lorebay", "task", "checkpoint"): "Conflict: `--body` cannot be combined with `--body-file`.",
    ("lorebay", "task", "decline"): "Conditional requirement: `--of` is required when `--reason duplicate`.",
    ("lorebay", "task", "finish"): "Conditional requirement: `--reason` is required when `--state failed`.",
    ("lorebay", "task", "show"): "Conditional requirement: `--after` requires `--results`.",
}


def md_cell(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip().replace("|", "\\|")


def md_prose(text: str) -> str:
    cleaned = md_cell(text)
    return ANGLE_PROSE.sub(r"`\1`", cleaned)


def run_help(binary: str, path: list[str], env: dict[str, str]) -> str:
    result = subprocess.run(
        [binary, *path, "--help"],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        raise RuntimeError(f"{binary} {' '.join(path)} --help failed: {result.stderr.strip()}")
    return result.stdout


def parse_entries(lines: list[str], is_options: bool = False) -> list[tuple[str, str]]:
    entries: list[tuple[str, str]] = []
    current_head: str | None = None
    current_desc: list[str] = []
    for raw in lines:
        if not raw.strip():
            if current_head is not None and current_desc:
                current_desc.append("")
            continue
        indent = len(raw) - len(raw.lstrip(" "))
        stripped = raw.strip()
        is_new = (indent <= 6 and stripped.startswith("-")) if is_options else (indent <= 2)
        if is_new:
            if current_head is not None:
                entries.append((current_head, " ".join(p for p in current_desc if p).strip()))
            parts = re.split(r"\s{2,}", stripped, maxsplit=1)
            current_head = parts[0].strip()
            current_desc = [parts[1].strip()] if len(parts) > 1 else []
        elif current_head is not None:
            current_desc.append(stripped)
    if current_head is not None:
        entries.append((current_head, " ".join(p for p in current_desc if p).strip()))
    return entries


def parse_help(text: str, is_root: bool = False) -> dict:
    sections: dict[str, list[str]] = {}
    intro: list[str] = []
    current: str | None = None
    for line in text.splitlines():
        if re.match(r"^(Usage|Commands|Arguments|Options):", line):
            header, _, rest = line.partition(":")
            current = header
            sections.setdefault(current, [])
            if rest.strip():
                sections[current].append(rest.strip())
            continue
        if current is None:
            intro.append(line.strip())
        else:
            sections[current].append(line)
    description = re.sub(r"\s+", " ", " ".join(p for p in intro if p)).strip()
    usage = " ".join(line.strip() for line in sections.get("Usage", []) if line.strip())
    commands = []
    for head, desc in parse_entries(sections.get("Commands", [])):
        name = head.split()[0]
        if name != "help":
            commands.append((name, desc))
    arguments = parse_entries(sections.get("Arguments", []))
    options = []
    skip = ROOT_SKIP if is_root else SUB_SKIP
    for head, desc in parse_entries(sections.get("Options", []), is_options=True):
        m = LONG_FLAG.match(head)
        if m and m.group(2) in skip:
            continue
        options.append((head, desc))
    return {
        "description": description,
        "usage": usage,
        "commands": commands,
        "arguments": arguments,
        "options": options,
    }


def find_group_tokens(usage: str) -> tuple[set[str], set[str]]:
    flags: set[str] = set()
    positionals: set[str] = set()
    i = 0
    while i < len(usage):
        if usage[i] in "<(":
            open_ch = usage[i]
            close_ch = ">" if open_ch == "<" else ")"
            depth = 0
            start = i
            while i < len(usage):
                if usage[i] == open_ch:
                    depth += 1
                elif usage[i] == close_ch:
                    depth -= 1
                    if depth == 0:
                        break
                i += 1
            chunk = usage[start : i + 1]
            if "|" in chunk:
                flags.update(re.findall(r"--[a-z0-9][a-z0-9-]*", chunk))
                for part in re.split(r"\|", chunk[1:-1]):
                    part = part.strip()
                    if not part.startswith("-"):
                        token = part.split()[0].strip("<>[]().").upper()
                        if token:
                            positionals.add(token)
        i += 1
    return flags, positionals


def usage_position(spec: str, usage: str) -> int:
    token = spec.split()[0].rstrip(".").strip("<>[]")
    if not token:
        return 10_000
    m = re.search(rf"(?<![\w-]){re.escape(token)}(?![\w-])", usage)
    return m.start() if m else 10_000


def is_required_in_usage(spec: str, usage: str, group_label: str = "One of group") -> str:
    if not usage:
        return "No"
    group_flags, group_pos = find_group_tokens(usage)
    m = LONG_FLAG.match(spec)
    if m:
        flag = m.group(2)
        if flag in group_flags:
            return group_label
        if re.search(rf"\[[^\]]*{re.escape(flag)}(?:\s|<|=|\]|$)", usage):
            return "No"
        if re.search(rf"(?<![\w-]){re.escape(flag)}(?![\w-])", usage):
            return "Yes"
        return "No"
    token = spec.split()[0].rstrip(".")
    base = token.strip("<>[]").upper()
    if base in group_pos:
        return group_label
    if f"<{base}>" in usage or f"<{base}>..." in usage:
        return "Yes"
    if f"[{base}]" in usage or f"[<{base}>]" in usage:
        return "No"
    return "Yes" if token.startswith("<") else "No"


def collect_tree(binary: str, path: list[str], env: dict[str, str]) -> dict:
    parsed = parse_help(run_help(binary, path, env), is_root=not path)
    children = [collect_tree(binary, [*path, name], env) for name, _ in parsed["commands"]]
    return {"path": path, **parsed, "children": children}


def render_node(lines: list[str], name: str, node: dict, level: int, skip_opts: set[str]) -> None:
    cmd_label = " ".join([name, *node["path"]])
    heading = "#" * min(level, 4)
    lines.append(f"{heading} `{cmd_label}`")
    lines.append("")
    if node["description"]:
        lines.append(md_prose(node["description"]))
        lines.append("")
    if node["children"]:
        for child in node["children"]:
            render_node(lines, name, child, level + 1, skip_opts)
        return
    usage = USAGE_OVERRIDE.get((name, *node["path"]), node["usage"])
    if usage:
        lines.append(f"Usage: `{usage}`")
        lines.append("")
    if note := EXTRA_NOTES.get((name, *node["path"])):
        lines.append(note)
        lines.append("")
    rows = []
    group_label = "At least one of group" if (name, *node["path"]) in MULTI_GROUP_COMMANDS else "One of group"
    ordered_args = sorted(node["arguments"], key=lambda item: usage_position(item[0], usage))
    for spec, desc in ordered_args:
        req = is_required_in_usage(spec, usage, group_label)
        rows.append((spec, req, desc))
    for spec, desc in node["options"]:
        m = LONG_FLAG.match(spec)
        if m and m.group(2) in skip_opts:
            continue
        req = is_required_in_usage(spec, usage, group_label)
        rows.append((spec, req, desc))
    if not rows:
        lines.append("Takes no command-specific flags or arguments.")
        lines.append("")
        return
    lines.append("| Argument or flag | Required | Description |")
    lines.append("| --- | --- | --- |")
    for spec, req, desc in rows:
        lines.append(f"| `{md_cell(spec)}` | {req} | {md_prose(desc)} |")
    lines.append("")


def anchor_for(label: str) -> str:
    return re.sub(r"[^a-z0-9 -]", "", label.lower()).replace(" ", "-")


def generate(lorebay_bin: str, lorebayd_bin: str) -> str:
    with tempfile.TemporaryDirectory() as home:
        env = {**os.environ, "LOREBAY_HOME": home}
        cli = collect_tree(lorebay_bin, [], env)
        daemon = collect_tree(lorebayd_bin, [], env)

    global_flags = {m.group(2) for head, _ in cli["options"] if (m := LONG_FLAG.match(head))}
    daemon_global_flags = {m.group(2) for head, _ in daemon["options"] if (m := LONG_FLAG.match(head))}

    lines = [
        "# Command line",
        "",
        "**Applies to:** Lorebay Cloud and self-hosted.",
        "",
        "Every command, argument, and flag for scripts and people using the",
        "`lorebay` command-line client (CLI), plus the `lorebayd` server",
        "executable for self-hosted servers. For exit codes and error codes,",
        "see [Exact rules, codes and errors](../agent-builders/rules.md).",
        "",
        "Check the address in your browser: **lorebay.ai** is Lorebay Cloud;",
        "any other address is a company or self-hosted server.",
        "",
        "## On Lorebay Cloud (lorebay.ai)",
        "",
        "Use the `lorebay` client with your Lorebay Cloud account and spaces.",
        "Commands under `lorebayd` apply only to self-hosted servers.",
        "",
        "## On a company or self-hosted server",
        "",
        "Use the `lorebay` client with your server's address. Server owners",
        "also run `lorebayd` commands (listed under",
        "[Server executable (`lorebayd`)](#server-executable-lorebayd)) to",
        "start, inspect, and administer the server.",
        "",
        "## Global flags (`lorebay`)",
        "",
        "Pass these flags with any `lorebay` command.",
        "",
        "| Flag | Description |",
        "| --- | --- |",
    ]
    for spec, desc in cli["options"]:
        lines.append(f"| `{md_cell(spec)}` | {md_prose(desc)} |")
    lines.extend(["", "## Command summary (`lorebay`)", "", "| Command | Description |", "| --- | --- |"])
    for child in cli["children"]:
        label = f"lorebay {' '.join(child['path'])}"
        lines.append(f"| [`{label}`](#{anchor_for(label)}) | {md_prose(child['description'])} |")
    lines.append("")
    for child in cli["children"]:
        render_node(lines, "lorebay", child, 2, global_flags)

    lines.extend(["## Server executable (`lorebayd`)", "", "Global flags on `lorebayd`:", "", "| Flag | Description |", "| --- | --- |"])
    for spec, desc in daemon["options"]:
        lines.append(f"| `{md_cell(spec)}` | {md_prose(desc)} |")
    lines.append("")
    for child in daemon["children"]:
        render_node(lines, "lorebayd", child, 3, daemon_global_flags)

    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    lorebay_bin = os.environ.get("LOREBAY_BIN", str(ROOT / "target/debug/lorebay"))
    lorebayd_bin = os.environ.get("LOREBAYD_BIN", str(ROOT / "target/debug/lorebayd"))
    for path in (lorebay_bin, lorebayd_bin):
        if not Path(path).is_file():
            print(f"missing binary: {path} (build with cargo build -p lorebay-cli -p lorebay-daemon)", file=sys.stderr)
            return 1
    content = generate(lorebay_bin, lorebayd_bin)
    if "--check" in sys.argv[1:]:
        current = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if current != content:
            print(f"{OUT.relative_to(ROOT)} is stale; run bash ci/docs/gen-all.sh", file=sys.stderr)
            return 1
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(content, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
