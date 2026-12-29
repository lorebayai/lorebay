#!/usr/bin/env python3
"""Generate docs/reference/cli.md from clap definitions in apps/cli/src/args.rs."""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent.parent
ARGS_RS = ROOT / "apps/cli/src/args.rs"
DAEMON_MAIN = ROOT / "services/daemon/src/main.rs"
SERVER_CMD = ROOT / "libs/rust/server/src/command.rs"
OUT = ROOT / "docs/reference/cli.md"


def kebab(name: str) -> str:
    s1 = re.sub(r"(.)([A-Z][a-z]+)", r"\1-\2", name)
    return re.sub(r"([a-z0-9])([A-Z])", r"\1-\2", s1).lower().replace("_", "-")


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
            elif nxt == "\\":
                out.append("\\")
            elif nxt == '"':
                out.append('"')
            else:
                out.append(nxt)
            i += 2
        else:
            out.append(s[i])
            i += 1
    return re.sub(r"\s+", " ", "".join(out)).strip()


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
        elif text[i : i + 3] == "///":
            nl = text.find("\n", i)
            end = len(text) if nl == -1 else nl
            buf.append(text[i:end])
            i = end
            continue
        elif text[i : i + 2] == "//":
            nl = text.find("\n", i)
            i = len(text) if nl == -1 else nl
            continue
        elif ch in "({[<":
            depth += 1
            buf.append(ch)
        elif ch in ")}]>":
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


def parse_consts(src: str) -> dict[str, str]:
    consts = {}
    for m in re.finditer(r'(?:pub(?:\([^)]*\))?\s+)?const\s+([A-Z0-9_]+)\s*:\s*&str\s*=\s*"((?:\\.|[^"\\])*)"\s*;', src):
        consts[m.group(1)] = unescape_rust_string(m.group(2))
    return consts


def parse_attrs_and_docs(prefix: str) -> tuple[str, list[tuple[str, str]]]:
    docs = []
    attrs = []
    i = 0
    n = len(prefix)
    while i < n:
        if prefix[i : i + 3] == "///":
            nl = prefix.find("\n", i)
            end = n if nl == -1 else nl
            docs.append(prefix[i + 3 : end].strip())
            i = end + 1
        elif prefix[i : i + 2] == "//":
            nl = prefix.find("\n", i)
            i = n if nl == -1 else nl + 1
        elif prefix[i : i + 2] == "#[":
            close = find_matching(prefix, i + 1, "[", "]")
            inner = prefix[i + 2 : close].strip()
            m = re.match(r"([a-zA-Z0-9_:]+)\s*\((.*)\)\s*$", inner, re.S)
            if m:
                attrs.append((m.group(1), m.group(2)))
            else:
                attrs.append((inner, ""))
            i = close + 1
        else:
            i += 1
    return re.sub(r"\s+", " ", " ".join(docs)).strip(), attrs


def extract_attr_value(body: str, key: str, consts: dict[str, str]) -> str | None:
    for item in split_top_level(body):
        m = re.match(rf"{key}\s*=\s*(.+)$", item.strip(), re.S)
        if not m:
            continue
        val = m.group(1).strip()
        sm = re.match(r'^"((?:\\.|[^"\\])*)"$', val, re.S)
        if sm:
            return unescape_rust_string(sm.group(1))
        if val in consts:
            return consts[val]
        return val
    return None


def has_flag(body: str, key: str) -> bool:
    for item in split_top_level(body):
        if item.strip() == key:
            return True
    return False


def parse_type_info(raw_type: str) -> tuple[str, bool, bool]:
    t = raw_type.strip()
    optional = False
    multiple = False
    m = re.match(r"Option<(.+)>$", t)
    if m:
        optional = True
        t = m.group(1).strip()
    m = re.match(r"Vec<(.+)>$", t)
    if m:
        multiple = True
        t = m.group(1).strip()
    return t, optional, multiple


def parse_fields(block: str, consts: dict[str, str]) -> list[dict]:
    fields = []
    pos = 0
    for item in split_top_level(block):
        idx = block.find(item, pos)
        pos = idx + len(item)
        # Separate leading doc comments / attributes from the field declaration.
        m = re.search(r"(?:^|\n)\s*(?:pub(?:\([^)]*\))?\s+)?([a-zA-Z_][a-zA-Z0-9_]*)\s*:\s*(.+)$", item, re.S)
        if not m:
            continue
        prefix = item[: m.start()]
        name = m.group(1)
        raw_type = m.group(2).strip()
        doc, attrs = parse_attrs_and_docs(prefix)
        arg_body = ""
        cmd_body = ""
        for ak, av in attrs:
            if ak == "arg":
                arg_body = (arg_body + ", " + av).strip(", ")
            elif ak == "command":
                cmd_body = (cmd_body + ", " + av).strip(", ")
        base_type, optional, multiple = parse_type_info(raw_type)
        fields.append(
            {
                "name": name,
                "flag_name": kebab(name),
                "type": base_type,
                "raw_type": raw_type,
                "optional": optional,
                "multiple": multiple,
                "doc": doc,
                "arg": arg_body,
                "command": cmd_body,
                "is_flatten": has_flag(cmd_body, "flatten"),
                "is_subcommand": has_flag(cmd_body, "subcommand"),
                "is_long": has_flag(arg_body, "long") or extract_attr_value(arg_body, "long", consts) is not None,
                "is_short": has_flag(arg_body, "short") or extract_attr_value(arg_body, "short", consts) is not None,
                "is_global": has_flag(arg_body, "global"),
                "help": extract_attr_value(arg_body, "help", consts) or doc,
                "value_name": extract_attr_value(arg_body, "value_name", consts),
                "default_value": extract_attr_value(arg_body, "default_value", consts),
            }
        )
    return fields


def parse_variants(block: str, consts: dict[str, str]) -> list[dict]:
    variants = []
    pos = 0
    for item in split_top_level(block):
        idx = block.find(item, pos)
        pos = idx + len(item)
        # Find where attributes/comments end and the variant identifier starts.
        scan = 0
        while scan < len(item):
            if item[scan].isspace():
                scan += 1
            elif item[scan : scan + 2] == "//":
                nl = item.find("\n", scan)
                scan = len(item) if nl == -1 else nl + 1
            elif item[scan : scan + 2] == "#[":
                close = find_matching(item, scan + 1, "[", "]")
                scan = close + 1
            else:
                break
        prefix = item[:scan]
        rest = item[scan:].strip()
        if not rest:
            continue
        doc, attrs = parse_attrs_and_docs(prefix)
        cmd_body = ", ".join(av for ak, av in attrs if ak == "command")
        val_body = ", ".join(av for ak, av in attrs if ak == "value")
        if has_flag(cmd_body, "external_subcommand"):
            continue
        m = re.match(r"([A-Z][a-zA-Z0-9_]*)\s*(.*)$", rest, re.S)
        if not m:
            continue
        vname = m.group(1)
        tail = m.group(2).strip()
        cli_name = extract_attr_value(cmd_body, "name", consts) or extract_attr_value(val_body, "name", consts) or kebab(vname)
        about = extract_attr_value(cmd_body, "about", consts) or doc
        fields = []
        tuple_type = None
        if tail.startswith("{"):
            end = find_matching(tail, 0, "{", "}")
            fields = parse_fields(tail[1:end], consts)
        elif tail.startswith("("):
            end = find_matching(tail, 0, "(", ")")
            tuple_type = tail[1:end].strip()
        variants.append(
            {
                "variant": vname,
                "name": cli_name,
                "doc": about,
                "fields": fields,
                "tuple_type": tuple_type,
                "is_flatten": has_flag(cmd_body, "flatten"),
            }
        )
    return variants


def parse_file(path: Path) -> tuple[dict[str, dict], dict[str, str]]:
    src = path.read_text(encoding="utf-8")
    consts = parse_consts(src)
    items: dict[str, dict] = {}
    i = 0
    pattern = re.compile(r"(?:pub(?:\([^)]*\))?\s+)?(enum|struct)\s+([A-Z][a-zA-Z0-9_]*)\s*\{")
    while True:
        m = pattern.search(src, i)
        if not m:
            break
        kind, name = m.group(1), m.group(2)
        brace_start = m.end() - 1
        brace_end = find_matching(src, brace_start, "{", "}")
        # Scan backward for contiguous #[...] and /// lines.
        line_start = src.rfind("\n", 0, m.start())
        attr_start = m.start()
        while line_start >= 0:
            prev_end = line_start
            prev_start = src.rfind("\n", 0, prev_end)
            line = src[prev_start + 1 : prev_end].strip()
            if not line or line.startswith(("#[", "///", "//", "]")) or "=" in line or "," in line or line.endswith("(") or line.endswith(")"):
                attr_start = prev_start + 1
                if not line:
                    # Stop at blank line once we've seen a derive.
                    if "#[derive" in src[attr_start : m.start()]:
                        break
                if prev_start < 0:
                    break
                line_start = prev_start
            else:
                break
        header = src[attr_start : m.start()]
        derives = re.findall(r"#\[derive\(([^)]+)\)\]", header)
        derive_set = {d.strip() for grp in derives for d in grp.split(",")}
        body = src[brace_start + 1 : brace_end]
        if kind == "enum":
            items[name] = {
                "kind": "enum",
                "derives": derive_set,
                "variants": parse_variants(body, consts),
            }
        else:
            items[name] = {
                "kind": "struct",
                "derives": derive_set,
                "fields": parse_fields(body, consts),
            }
        i = brace_end + 1
    return items, consts


def expand_fields(fields: list[dict], items: dict[str, dict]) -> list[dict]:
    result = []
    for f in fields:
        if f["is_subcommand"]:
            continue
        if f["is_flatten"] and f["type"] in items and items[f["type"]]["kind"] == "struct":
            result.extend(expand_fields(items[f["type"]]["fields"], items))
        else:
            result.append(f)
    return result


def format_arg_spec(f: dict, items: dict[str, dict]) -> tuple[str, str, bool]:
    base_type = f["type"]
    enum_vals = None
    if base_type in items and "ValueEnum" in items[base_type]["derives"]:
        enum_vals = [v["name"] for v in items[base_type]["variants"]]
    required = not f["optional"] and f["default_value"] is None and base_type != "bool"
    if f["is_long"]:
        long_name = f"--{f['flag_name']}"
        if base_type == "bool":
            spec = f"`{long_name}`"
            required = False
        else:
            vn = f["value_name"] or ("PATH" if base_type == "PathBuf" else kebab(base_type).upper())
            if enum_vals:
                spec = f"`{long_name} <{'|'.join(enum_vals)}>`"
            else:
                spec = f"`{long_name} <{vn}>`"
    else:
        vn = f["value_name"] or f["flag_name"].upper()
        if enum_vals:
            spec = f"`<{'|'.join(enum_vals)}>`"
        else:
            spec = f"`<{vn}>`"
        if f["multiple"]:
            spec = spec.rstrip("`") + "...`"
    help_text = f["help"].replace("|", "\\|")
    help_text = re.sub(r"(?<!`)(<[a-z0-9_-]+>(?:/<[a-z0-9_-]+>)?)", r"`\1`", help_text)
    if f["default_value"] is not None:
        suffix = f" Default: `{f['default_value']}`."
        help_text = (help_text + suffix).strip()
    return spec, help_text, required


def collect_commands(enum_name: str, prefix: str, items: dict[str, dict]) -> list[dict]:
    out = []
    spec = items[enum_name]
    for v in spec["variants"]:
        if v["is_flatten"] and v["tuple_type"] in items:
            out.extend(collect_commands(v["tuple_type"], prefix, items))
            continue
        full_name = f"{prefix} {v['name']}".strip()
        sub_enum = None
        for f in v["fields"]:
            if f["is_subcommand"] and f["type"] in items:
                sub_enum = f["type"]
                break
        if sub_enum:
            out.append(
                {
                    "name": full_name,
                    "doc": v["doc"],
                    "is_group": True,
                    "fields": [],
                    "children": collect_commands(sub_enum, full_name, items),
                }
            )
            continue
        fields = expand_fields(v["fields"], items)
        if not fields and v["tuple_type"] and v["tuple_type"] in items:
            target = items[v["tuple_type"]]
            if target["kind"] == "struct":
                fields = expand_fields(target["fields"], items)
        out.append(
            {
                "name": full_name,
                "doc": v["doc"],
                "is_group": False,
                "fields": fields,
                "children": [],
            }
        )
    return out


def md_escape(text: str) -> str:
    return text.replace("|", "\\|").strip()


def render_leaf(lines: list[str], binary: str, cmd: dict, items: dict[str, dict], heading: str) -> None:
    lines.append(f"{heading} `{binary} {cmd['name']}`")
    lines.append("")
    if cmd["doc"]:
        lines.append(cmd["doc"])
        lines.append("")
    if not cmd["fields"]:
        lines.append("Takes no command-specific flags or arguments.")
        lines.append("")
        return
    lines.append("| Argument or flag | Required | Description |")
    lines.append("| --- | --- | --- |")
    for f in cmd["fields"]:
        spec, desc, required = format_arg_spec(f, items)
        req = "Yes" if required else "No"
        lines.append(f"| {spec} | {req} | {desc} |")
    lines.append("")


def generate() -> str:
    items, _ = parse_file(ARGS_RS)
    cli_fields = expand_fields(items["Cli"]["fields"], items)
    commands = collect_commands("Command", "", items)

    daemon_items, _ = parse_file(DAEMON_MAIN)
    server_items, _ = parse_file(SERVER_CMD)
    daemon_all = {**server_items, **daemon_items}
    daemon_commands = collect_commands("Command", "", daemon_all)

    lines = [
        "# CLI reference",
        "",
        "Generated from `apps/cli/src/args.rs`, `services/daemon/src/main.rs`, and",
        "`libs/rust/server/src/command.rs`. Do not edit by hand; run",
        "`bash ci/docs/gen-cli.sh` to regenerate.",
        "",
        "## Global flags (`lorebay`)",
        "",
        "Pass these flags with any `lorebay` command.",
        "",
        "| Flag | Required | Description |",
        "| --- | --- | --- |",
    ]
    for f in cli_fields:
        spec, desc, required = format_arg_spec(f, items)
        lines.append(f"| {spec} | {'Yes' if required else 'No'} | {desc} |")
    lines.extend(
        [
            "",
            "## Command summary (`lorebay`)",
            "",
            "| Command | Description |",
            "| --- | --- |",
        ]
    )
    for cmd in commands:
        anchor = f"lorebay-{cmd['name'].replace(' ', '-')}"
        lines.append(f"| [`lorebay {cmd['name']}`](#{anchor}) | {md_escape(cmd['doc'])} |")
    lines.append("")

    for cmd in commands:
        if cmd["is_group"]:
            lines.append(f"## `lorebay {cmd['name']}`")
            lines.append("")
            if cmd["doc"]:
                lines.append(cmd["doc"])
                lines.append("")
            for child in cmd["children"]:
                render_leaf(lines, "lorebay", child, items, "###")
        else:
            render_leaf(lines, "lorebay", cmd, items, "##")

    lines.extend(
        [
            "## Server executable (`lorebayd`)",
            "",
            "Global flags on `lorebayd`:",
            "",
            "| Flag | Required | Description |",
            "| --- | --- | --- |",
        ]
    )
    for f in expand_fields(daemon_all["Args"]["fields"], daemon_all):
        spec, desc, required = format_arg_spec(f, daemon_all)
        lines.append(f"| {spec} | {'Yes' if required else 'No'} | {desc} |")
    lines.append("")
    for cmd in daemon_commands:
        if cmd["is_group"]:
            lines.append(f"### `lorebayd {cmd['name']}`")
            lines.append("")
            if cmd["doc"]:
                lines.append(cmd["doc"])
                lines.append("")
            for child in cmd["children"]:
                render_leaf(lines, "lorebayd", child, daemon_all, "####")
        else:
            render_leaf(lines, "lorebayd", cmd, daemon_all, "###")

    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    content = generate()
    if "--check" in sys.argv[1:]:
        current = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if current != content:
            print(f"{OUT.relative_to(ROOT)} is stale; run bash ci/docs/gen-cli.sh", file=sys.stderr)
            return 1
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(content, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
