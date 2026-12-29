#!/usr/bin/env python3
"""Generate docs/reference/mcp.md from the tool catalog in libs/rust/mcp/src/catalog*."""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent.parent
CATALOG_FILES = [
    ROOT / "libs/rust/mcp/src/catalog.rs",
    ROOT / "libs/rust/mcp/src/catalog/goals.rs",
    ROOT / "libs/rust/mcp/src/catalog/knowledge.rs",
]
OUT = ROOT / "docs/reference/mcp.md"


def find_matching(text: str, start: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    i = start
    in_str = False
    while i < len(text):
        ch = text[i]
        if in_str:
            if ch == "\\":
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
        elif text[i : i + 2] == "//":
            nl = text.find("\n", i)
            i = len(text) if nl == -1 else nl
            continue
        elif ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return i
        i += 1
    raise ValueError(f"Unmatched {open_ch} at {start}")


def split_top_level(text: str, sep: str = ",") -> list[str]:
    parts = []
    buf = []
    depth = 0
    in_str = False
    i = 0
    while i < len(text):
        ch = text[i]
        if in_str:
            buf.append(ch)
            if ch == "\\" and i + 1 < len(text):
                i += 1
                buf.append(text[i])
            elif ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
            buf.append(ch)
        elif text[i : i + 2] == "//":
            nl = text.find("\n", i)
            i = len(text) if nl == -1 else nl
            continue
        elif ch in "({[":
            depth += 1
            buf.append(ch)
        elif ch in ")}]":
            depth = max(0, depth - 1)
            buf.append(ch)
        elif ch == sep and depth == 0:
            item = "".join(buf).strip()
            if item:
                parts.append(item)
            buf = []
        else:
            buf.append(ch)
        i += 1
    tail = "".join(buf).strip()
    if tail:
        parts.append(tail)
    return parts


def unescape_rust_string(s: str) -> str:
    out = []
    i = 0
    while i < len(s):
        if s[i] == "\\" and i + 1 < len(s):
            nxt = s[i + 1]
            if nxt == "n":
                out.append(" ")
            elif nxt == "t":
                out.append(" ")
            elif nxt == "{":
                out.append("{")
            elif nxt == "}":
                out.append("}")
            elif nxt == '"':
                out.append('"')
            elif nxt == "\\":
                out.append("\\")
            else:
                out.append(nxt)
            i += 2
        else:
            out.append(s[i])
            i += 1
    return re.sub(r"\s+", " ", "".join(out)).strip()


def extract_tool_names(src: str) -> dict[str, str]:
    mapping = {}
    for m in re.finditer(r'Self::([A-Z][a-zA-Z0-9_]*)\s*=>\s*"([^"]+)"', src):
        mapping[m.group(1)] = m.group(2)
    return mapping


def extract_destructive(src: str) -> set[str]:
    m = re.search(r"\.destructive\s*\(\s*matches!\s*\(\s*name\s*,(.*?)\)\s*\)", src, re.S)
    if not m:
        return set()
    return set(re.findall(r"ToolName::([A-Z][a-zA-Z0-9_]*)", m.group(1)))


def extract_consts(src: str) -> dict[str, str]:
    consts = {}
    for m in re.finditer(r'(?:pub(?:\([^)]*\))?\s+)?const\s+([A-Z0-9_]+)\s*:\s*&str\s*=\s*"((?:\\.|[^"\\])*)"\s*;', src):
        consts[m.group(1)] = unescape_rust_string(m.group(2))
    return consts


def parse_description(expr: str, consts: dict[str, str]) -> str:
    expr = expr.strip()
    sm = re.match(r'^"((?:\\.|[^"\\])*)"$', expr, re.S)
    if sm:
        return unescape_rust_string(sm.group(1))
    if expr in consts:
        return consts[expr]
    fm = re.match(r"^format!\s*\((.*)\)$", expr, re.S)
    if fm:
        args = split_top_level(fm.group(1))
        if args:
            tmpl = re.match(r'^"((?:\\.|[^"\\])*)"$', args[0].strip(), re.S)
            if tmpl:
                text = unescape_rust_string(tmpl.group(1))
                text = re.sub(r"\{\{", "{", text)
                text = re.sub(r"\}\}", "}", text)
                for k, v in consts.items():
                    text = text.replace(f"{{{k}}}", v)
                text = re.sub(r"\{([a-zA-Z_][a-zA-Z0-9_]*)\}", lambda m: f"`<{m.group(1)}>`", text)
                return text
    return expr


def parse_json_object_props(expr: str) -> list[tuple[str, str, str]]:
    expr = expr.strip()
    paged = False
    if expr.startswith("paged(") and expr.endswith(")"):
        paged = True
        inner = expr[6:-1].strip()
        expr = inner
    if expr == "task_list_properties()":
        return [
            ("space_id", "string", "Optional space ID from `list_spaces`."),
            ("person", "string", "Person ID or username."),
            ("agent", "string (uuid)", "Stable named agent ID."),
            ("goal_id", "string", "Goal ID from `list_goals` or `get_goal`, or `unfiled`."),
            ("group", "enum", "Task group filter."),
            ("state", "enum", "`planned`, `working`, `waiting`, `done`, `failed`, or `canceled`."),
            ("own", "boolean", "Only the calling agent's working and waiting tasks."),
            ("claimable", "boolean", "Planned tasks your person can claim through their agents."),
            ("keyword", "string", "Search keys, titles, and results."),
            ("limit", "integer", "Page size (bounded by server page settings)."),
            ("cursor", "string", "Opaque `next_cursor` from the preceding page."),
        ]
    jm = re.match(r"^json!\s*\(\s*\{(.*)\}\s*\)$", expr, re.S)
    props = []
    if jm:
        body = jm.group(1)
        for entry in split_top_level(body):
            m = re.match(r'^"([^"]+)"\s*:\s*(.+)$', entry, re.S)
            if not m:
                continue
            pname = m.group(1)
            pval = m.group(2).strip()
            ptype, pdesc = describe_schema_value(pval)
            props.append((pname, ptype, pdesc))
    if paged:
        props.append(("limit", "integer", "Page size (bounded by server page settings)."))
        props.append(("cursor", "string", "Opaque `next_cursor` from the preceding page."))
    return props


def describe_schema_value(val: str) -> tuple[str, str]:
    helpers = {
        "space_id()": ("string", "Optional space ID from `list_spaces`."),
        "personal_context_space_id()": ("string", "Space ID for Personal context."),
        "entry_id()": ("string", "Knowledge entry ID."),
        "request_id()": ("string", "Request ID."),
        "read_path()": ("string", "Knowledge entry path."),
        "keyword()": ("string", "Search keyword."),
        "file_version()": ("integer", "Version number to read. Defaults to the latest version."),
    }
    if val in helpers:
        return helpers[val]
    if val.startswith("write_path("):
        return ("string", "Knowledge entry path.")
    if val.startswith("display_name("):
        return ("string", "Optional entry display name.")
    if val.startswith("task_title_schema("):
        return ("string", "Task title.")
    if val.startswith("task_note_schema("):
        return ("string", "Note text.")
    if val.startswith("task_result_schema("):
        return ("object", "Task result sections (`headline`, `decisions`, `verified`, `open`, `next`, `confidence`).")
    if val.startswith("goals::spend_schema("):
        return ("object", "Optional spend report.")
    if val.startswith("marked_text("):
        return ("string", "Text content.")
    t_match = re.search(r'"type"\s*:\s*(\[[^\]]+\]|"[^"]+")', val)
    ptype = t_match.group(1).replace('"', "") if t_match else "value"
    fmt_match = re.search(r'"format"\s*:\s*"([^"]+)"', val)
    if fmt_match:
        ptype = f"{ptype} ({fmt_match.group(1)})"
    enum_match = re.search(r'"enum"\s*:\s*\[([^\]]+)\]', val)
    desc_parts = []
    dm = re.search(r'"description"\s*:\s*"((?:\\.|[^"\\])*)"', val, re.S)
    if dm:
        desc_parts.append(unescape_rust_string(dm.group(1)))
    if enum_match:
        enum_vals = re.findall(r'"([^"]+)"', enum_match.group(1))
        if enum_vals:
            desc_parts.append("Values: " + ", ".join(f"`{v}`" for v in enum_vals) + ".")
    return ptype, " ".join(desc_parts)


def extract_required(expr: str) -> list[str]:
    return re.findall(r'"([^"]+)"', expr)


def parse_calls(src: str, names: dict[str, str], consts: dict[str, str], destructive: set[str]) -> list[dict]:
    tools = []
    for m in re.finditer(r"(?<![a-zA-Z0-9_])(tool|goal_context)\s*\(", src):
        fn = m.group(1)
        paren_start = m.end() - 1
        paren_end = find_matching(src, paren_start, "(", ")")
        inner = src[paren_start + 1 : paren_end]
        args = split_top_level(inner)
        if not args or not args[0].startswith("ToolName::"):
            continue
        variant = args[0].split("::", 1)[1].strip()
        if variant not in names:
            continue
        if fn == "goal_context" and len(args) == 2:
            desc = parse_description(args[1], consts)
            tools.append(
                {
                    "variant": variant,
                    "name": names[variant],
                    "description": desc,
                    "props": [("goal_id", "string", "Goal ID.")],
                    "required": ["goal_id"],
                    "read_only": True,
                    "destructive": False,
                }
            )
            continue
        if fn == "tool" and len(args) >= 5:
            desc = parse_description(args[1], consts)
            props = parse_json_object_props(args[2])
            required = extract_required(args[3])
            read_only = args[4].strip() == "true"
            if not read_only:
                props.append(("idempotency_key", "string (uuid)", "Optional UUID so repeated calls with the same key write once."))
                if "KEY_DESCRIPTION" in consts and consts["KEY_DESCRIPTION"] not in desc:
                    desc = f"{desc} {consts['KEY_DESCRIPTION']}".strip()
            tools.append(
                {
                    "variant": variant,
                    "name": names[variant],
                    "description": desc,
                    "props": props,
                    "required": required,
                    "read_only": read_only,
                    "destructive": variant in destructive,
                }
            )
    return tools


def first_sentence(text: str) -> str:
    m = re.search(r"\.(?:\s|$)", text)
    s = text[: m.start() + 1] if m else text
    return s.replace("|", "\\|").strip()


def md_escape(text: str) -> str:
    return text.replace("|", "\\|").strip()


def generate() -> str:
    main_src = CATALOG_FILES[0].read_text(encoding="utf-8")
    names = extract_tool_names(main_src)
    destructive = extract_destructive(main_src)
    consts = extract_consts(main_src)
    found: dict[str, dict] = {}
    for path in CATALOG_FILES:
        src = path.read_text(encoding="utf-8")
        for item in parse_calls(src, names, consts, destructive):
            found[item["name"]] = item

    missing = sorted(set(names.values()) - set(found.keys()))
    if missing:
        raise RuntimeError(f"Unparsed MCP tools: {', '.join(missing)}")

    ordered = [found[k] for k in sorted(found.keys())]
    lines = [
        "# MCP tool reference",
        "",
        "Generated from `libs/rust/mcp/src/catalog.rs`,",
        "`libs/rust/mcp/src/catalog/goals.rs`, and",
        "`libs/rust/mcp/src/catalog/knowledge.rs`. Do not edit by hand; run",
        "`bash ci/docs/gen-mcp.sh` to regenerate.",
        "",
        f"Total tools: **{len(ordered)}**.",
        "",
        "All write tools accept an optional `idempotency_key` (UUID) so retries",
        "with the same key apply once. Runtime limits in tool descriptions depend",
        "on the server's configuration and are shown as placeholders.",
        "For roles, task states, keys, and short links, see [Rules](../rules.md).",
        "",
        "## Tool summary",
        "",
        "| Tool | Kind | Required | Summary |",
        "| --- | --- | --- | --- |",
    ]
    for t in ordered:
        kind = "Read" if t["read_only"] else ("Write (destructive)" if t["destructive"] else "Write")
        req = ", ".join(f"`{r}`" for r in t["required"]) if t["required"] else "—"
        lines.append(f"| [`{t['name']}`](#{t['name']}) | {kind} | {req} | {first_sentence(t['description'])} |")
    lines.append("")

    for t in ordered:
        kind = "Read-only" if t["read_only"] else ("Write, destructive" if t["destructive"] else "Write")
        lines.append(f"## `{t['name']}`")
        lines.append("")
        lines.append(f"**Annotations:** {kind}")
        lines.append("")
        lines.append(t["description"])
        lines.append("")
        if t["props"]:
            lines.append("| Argument | Type | Required | Description |")
            lines.append("| --- | --- | --- | --- |")
            req_set = set(t["required"])
            for pname, ptype, pdesc in t["props"]:
                req = "Yes" if pname in req_set else "No"
                lines.append(f"| `{pname}` | `{md_escape(ptype)}` | {req} | {md_escape(pdesc)} |")
            lines.append("")
        else:
            lines.append("Takes no arguments.")
            lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    content = generate()
    if "--check" in sys.argv[1:]:
        current = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if current != content:
            print(f"{OUT.relative_to(ROOT)} is stale; run bash ci/docs/gen-mcp.sh", file=sys.stderr)
            return 1
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(content, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
