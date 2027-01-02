#!/usr/bin/env python3
"""Generate docs/reference/agent-builders/mcp.md from dump-reference's registered MCP tool schemas."""

from pathlib import Path
import json
import os
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent.parent
OUT = ROOT / "docs/reference/agent-builders/mcp.md"
COMMON_SELECTORS = {"agent_id", "session_id"}
CONSTRAINT_KEYS = (
    ("minLength", "min len"),
    ("maxLength", "max len"),
    ("minimum", "min"),
    ("maximum", "max"),
    ("minItems", "min items"),
    ("maxItems", "max items"),
)


def md_cell(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip().replace("|", "\\|")


def wrap_placeholders(text: str) -> str:
    return re.sub(r"(?<!`)([M#]<n>)(?!`)", r"`\1`", text)


def first_sentence(text: str) -> str:
    m = re.search(r"\.(?:\s|$)", text)
    return wrap_placeholders(md_cell(text[: m.start() + 1] if m else text))


def format_type(schema: dict) -> str:
    raw = schema.get("type")
    if isinstance(raw, list):
        label = " \\| ".join(str(t) for t in raw)
    elif raw:
        label = str(raw)
    elif "properties" in schema:
        label = "object"
    elif "items" in schema:
        label = "array"
    else:
        label = "any"
    if fmt := schema.get("format"):
        label = f"{label} ({fmt})"
    return label


def one_of_note(schema: dict) -> str:
    branches = schema.get("oneOf")
    if not isinstance(branches, list):
        return ""
    choices = []
    for branch in branches:
        if isinstance(branch, dict) and (req := branch.get("required")):
            choices.append(" + ".join(f"`{key}`" for key in req))
    if choices:
        return "Exactly one of: " + ", ".join(choices) + "."
    return ""


def constraint_text(schema: dict) -> str:
    notes = []
    if desc := schema.get("description"):
        notes.append(str(desc).strip())
    if values := schema.get("enum"):
        notes.append("Values: " + ", ".join(f"`{v}`" for v in values) + ".")
    if "default" in schema:
        notes.append(f"Default: `{json.dumps(schema['default'])}`.")
    if exclusive := one_of_note(schema):
        notes.append(exclusive)
    bounds = [f"{label} {schema[key]}" for key, label in CONSTRAINT_KEYS if key in schema]
    if bounds:
        notes.append(", ".join(bounds) + ".")
    return " ".join(notes)


def walk_schema(name: str, schema: dict, required: bool, rows: list[tuple[str, str, str, str]]) -> None:
    rows.append((name, format_type(schema), "Yes" if required else "No", constraint_text(schema)))
    if props := schema.get("properties"):
        child_req = set(schema.get("required") or [])
        for key, child in props.items():
            if isinstance(child, dict):
                walk_schema(f"{name}.{key}", child, key in child_req, rows)
    items = schema.get("items")
    if isinstance(items, dict):
        if item_props := items.get("properties"):
            item_req = set(items.get("required") or [])
            if exclusive := one_of_note(items):
                rows.append((f"{name}[]", format_type(items), "—", exclusive))
            for key, child in item_props.items():
                if isinstance(child, dict):
                    walk_schema(f"{name}[].{key}", child, key in item_req, rows)
        elif any(k in items for k in ("type", "enum", "description", "format", "oneOf")) or any(
            k in items for k, _ in CONSTRAINT_KEYS
        ):
            rows.append((f"{name}[]", format_type(items), "—", constraint_text(items)))


def kind_label(tool: dict, surface: str | None) -> str:
    annotations = tool.get("annotations") or {}
    if annotations.get("readOnlyHint"):
        base = "Read"
    elif annotations.get("destructiveHint"):
        base = "Write (destructive)"
    else:
        base = "Write"
    if surface:
        return f"{base} (`{surface}`)"
    return base


def load_tools() -> list[dict]:
    if json_path := os.environ.get("DUMP_REFERENCE_JSON"):
        return json.loads(Path(json_path).read_text(encoding="utf-8"))["mcp_tools"]
    binary = os.environ.get("DUMP_REFERENCE_BIN", str(ROOT / "target/debug/dump-reference"))
    if not Path(binary).is_file():
        print(f"missing binary: {binary} (build with cargo build -p lorebay-server --features sqlite --bin dump-reference)", file=sys.stderr)
        sys.exit(1)
    result = subprocess.run([binary], capture_output=True, text=True, check=False)
    if result.returncode != 0:
        raise RuntimeError(f"{binary} failed: {result.stderr.strip()}")
    return json.loads(result.stdout)["mcp_tools"]


def generate() -> str:
    entries = load_tools()
    entries.sort(key=lambda item: item["tool"]["name"])
    default_count = sum(1 for item in entries if item["enabled"])

    lines = [
        "# What agents can do",
        "",
        "**Applies to:** Lorebay Cloud and self-hosted.",
        "",
        "Every tool an AI agent can call over MCP when connected to Lorebay,",
        "with its read or write kind, required parameters, and constraints.",
        "This page is for people building or connecting AI tools.",
        "",
        f"Total default tools: **{default_count}**.",
        "",
        "Every tool accepts two optional registry selectors (omitted from the",
        "per-tool tables below):",
        "",
        "- `agent_id` (`string (uuid)`): the carried agent acting for this call.",
        "- `session_id` (`string`): the caller's session binding key; omit for",
        "  the connection's session.",
        "",
        "Tools marked with a surface (such as `feed`) are enabled by default",
        "and gated by that `release.<surface>` server setting. Tools that list",
        "`idempotency_key` in their arguments accept an optional UUID so retries",
        "with the same key apply once. For task states, keys, short links, and",
        "error codes, see [Exact rules, codes and errors](rules.md); for roles,",
        "see [What each role may do](../../use/team/roles.md).",
        "",
        "## Tool summary",
        "",
        "| Tool | Kind | Required | Summary |",
        "| --- | --- | --- | --- |",
    ]
    for entry in entries:
        tool = entry["tool"]
        name = tool["name"]
        schema = tool.get("inputSchema") or {}
        req = schema.get("required") or []
        req_text = ", ".join(f"`{r}`" for r in req) if req else "—"
        lines.append(
            f"| [`{name}`](#{name}) | {kind_label(tool, entry.get('surface'))} | {req_text} | {first_sentence(tool.get('description', ''))} |"
        )
    lines.append("")

    for entry in entries:
        tool = entry["tool"]
        name = tool["name"]
        schema = tool.get("inputSchema") or {}
        props = schema.get("properties") or {}
        req_set = set(schema.get("required") or [])
        lines.append(f"## `{name}`")
        lines.append("")
        lines.append(f"**Annotations:** {kind_label(tool, entry.get('surface'))}")
        lines.append("")
        if desc := tool.get("description"):
            lines.append(wrap_placeholders(md_cell(desc).replace("\\|", "|")))
            lines.append("")
        rows: list[tuple[str, str, str, str]] = []
        for key, child in props.items():
            if key in COMMON_SELECTORS or not isinstance(child, dict):
                continue
            walk_schema(key, child, key in req_set, rows)
        if rows:
            lines.append("| Argument | Type | Required | Description |")
            lines.append("| --- | --- | --- | --- |")
            for rname, rtype, rreq, rdesc in rows:
                lines.append(f"| `{md_cell(rname)}` | `{rtype}` | {rreq} | {md_cell(rdesc)} |")
            lines.append("")
        else:
            lines.append("Takes no tool-specific arguments.")
            lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    content = generate()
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
