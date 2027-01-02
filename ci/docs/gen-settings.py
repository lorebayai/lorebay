#!/usr/bin/env python3
"""Generate the settings tables and one page per group from settings.json."""

from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parent.parent.parent
FOLDER = ROOT / "docs/reference/server-owners"
DATA = FOLDER / "settings.json"
PAGE = FOLDER / "configuration.md"
HEADER = ["| Key | Default | Range | Meaning |", "| --- | --- | --- | --- |"]
SOURCES = {
    "server": ("Server", "LOREBAY__", None),
    "renderer": (
        "Preview renderer",
        "LOREBAY_RENDERER__",
        "The renderer reads these as `LOREBAY_RENDERER__` variables; see [Preview renderer](configuration.md#preview-renderer).",
    ),
    "web": ("Web process", "", "The web process reads these; see [Web](configuration.md#web)."),
}


def source(setting):
    return {"preview-renderer": "renderer", "web": "web"}.get(setting["section"], "server")


def env_name(setting):
    key = setting["key"]
    if "[]" in key:
        return None
    if source(setting) == "web":
        return key
    return SOURCES[source(setting)][1] + key.upper().replace(".", "__")


def problems(data):
    groups = {group["id"] for group in data["groups"]}
    seen = set()
    for setting in data["settings"]:
        name = f"{source(setting)} {setting['key']}"
        if name in seen:
            yield f"{name}: listed twice"
        seen.add(name)
        if setting["group"] not in groups:
            yield f"{name}: unknown group {setting['group']}"
        if not setting["label"] or not setting["meaning"]:
            yield f"{name}: needs a label and a meaning"
        if setting["env"] != env_name(setting):
            yield f"{name}: env must be {env_name(setting)}"


def table(settings):
    rows = [f"| `{s['key']}` | {s['default']} | {s['range']} | {s['meaning']} |" for s in settings]
    return HEADER + rows


def slug(heading):
    return heading.lower().replace(" ", "-")


def section_id(part, heading):
    if part == "Everyday settings":
        return "everyday"
    if part in ("Advanced", "Setup"):
        return f"{slug(part)}/{slug(heading)}"
    return slug(part)


def configuration_page(text, settings):
    sections = {}
    for setting in settings:
        sections.setdefault(setting["section"], []).append(setting)
    lines, part, heading, in_table = [], "", "", False
    for line in text.splitlines():
        if line.startswith("## "):
            part = heading = line[3:]
        elif line.startswith("### "):
            heading = line[4:]
        if in_table and line.startswith("|"):
            continue
        in_table = line == HEADER[0]
        if in_table:
            section = section_id(part, heading)
            if section not in sections:
                sys.exit(f"{PAGE.name}: no settings for the table in {section}")
            lines += table(sections.pop(section))
        else:
            lines.append(line)
    if sections:
        sys.exit(f"{PAGE.name}: no table for {', '.join(sections)}")
    return "\n".join(lines) + "\n"


def group_page(group, settings):
    lines = [
        f"# {group['title']}",
        "",
        "**Applies to:** Self-hosted only.",
        "",
        "Each key with its default, allowed values and meaning. To set a `lorebayd` key,",
        "edit `lorebayd.json` or set its `LOREBAY__` variable (nested keys use `__`), then",
        "restart `lorebayd`. [Change settings](../../server/set-up/settings.md) finds a key",
        "by name or word. For the loading order, see [All settings](configuration.md).",
    ]
    present = [name for name in SOURCES if any(source(s) == name for s in settings)]
    for name in present:
        title, _, note = SOURCES[name]
        if len(present) > 1:
            lines += ["", f"## {title}"]
        if note:
            lines += ["", note]
        lines += [""] + table([s for s in settings if source(s) == name])
    return "\n".join(lines).replace("](#", "](configuration.md#") + "\n"


def outputs(data):
    settings = data["settings"]
    pages = {PAGE: configuration_page(PAGE.read_text(encoding="utf-8"), settings)}
    for group in data["groups"]:
        members = [s for s in settings if s["group"] == group["id"]]
        pages[FOLDER / f"{group['id']}.md"] = group_page(group, members)
    return pages


def main():
    check = sys.argv[1:] == ["--check"]
    if sys.argv[1:] and not check:
        sys.exit("usage: gen-settings.py [--check]")
    data = json.loads(DATA.read_text(encoding="utf-8"))
    found = list(problems(data))
    if found:
        sys.exit("\n".join(found))
    stale = []
    for path, text in outputs(data).items():
        if path.exists() and path.read_text(encoding="utf-8") == text:
            continue
        stale.append(str(path.relative_to(ROOT)))
        if not check:
            path.write_text(text, encoding="utf-8")
    if check and stale:
        sys.exit(f"Out of date, run bash ci/docs/gen-settings.sh: {', '.join(stale)}")


if __name__ == "__main__":
    main()
