#!/usr/bin/env python3
"""Generate docs/reference/web-api.md from utoipa annotations in the server crates."""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent.parent
SCAN_DIRS = [
    ("web-api", ROOT / "libs/rust/web-api/src"),
    ("auth", ROOT / "libs/rust/auth/src"),
    ("audit", ROOT / "libs/rust/audit/src"),
    ("notifications", ROOT / "libs/rust/notifications/src"),
    ("live", ROOT / "libs/rust/live/src"),
]
SERVER_FILES = [
    ROOT / "libs/rust/server/src/discovery.rs",
    ROOT / "libs/rust/server/src/skill.rs",
    ROOT / "libs/rust/server/src/openapi.rs",
]
OUT = ROOT / "docs/reference/web-api.md"
METHODS = {"get", "post", "put", "patch", "delete", "head", "options"}
METHOD_ORDER = {"GET": 0, "POST": 1, "PUT": 2, "PATCH": 3, "DELETE": 4, "HEAD": 5, "OPTIONS": 6}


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


def parse_params(raw: str) -> list[str]:
    out = []
    for item in split_top_level(raw):
        item = item.strip()
        if item.startswith("("):
            m = re.match(r'\(\s*"([^"]+)"', item)
            if m:
                out.append(m.group(1))
        elif re.match(r"^[A-Z][a-zA-Z0-9_]*$", item):
            out.append(item)
    return out


def parse_responses(raw: str) -> list[str]:
    codes = []
    for item in split_top_level(raw):
        m = re.search(r"status\s*=\s*(\d{3}|[A-Z_]+)", item)
        if m:
            codes.append(m.group(1))
    return sorted(set(codes), key=lambda c: (0, int(c)) if c.isdigit() else (1, c))


def parse_utoipa_block(crate: str, body: str, source: str) -> dict:
    method = None
    path = None
    operation_id = ""
    anonymous = False
    internal = False
    params: list[str] = []
    statuses: list[str] = []

    for item in split_top_level(body):
        item = item.strip()
        low = item.lower()
        if low in METHODS and method is None:
            method = low.upper()
        elif m := re.match(r'^path\s*=\s*"([^"]+)"$', item):
            path = m.group(1)
        elif m := re.match(r'^operation_id\s*=\s*"([^"]+)"$', item):
            operation_id = m.group(1)
        elif re.sub(r"\s+", "", item) == "security(())":
            anonymous = True
        elif item.startswith("extensions(") and "x-internal" in item:
            internal = True
        elif item.startswith("params(") and item.endswith(")"):
            params = parse_params(item[7:-1])
        elif item.startswith("responses(") and item.endswith(")"):
            statuses = parse_responses(item[10:-1])

    if not method or not path:
        raise ValueError(f"Could not parse utoipa path in {source}: {body[:120]}")
    return {
        "crate": crate,
        "method": method,
        "path": path,
        "operation_id": operation_id,
        "anonymous": anonymous,
        "internal": internal,
        "params": params,
        "statuses": statuses,
    }


def extract_routes_from_file(crate: str, path: Path) -> list[dict]:
    src = path.read_text(encoding="utf-8")
    routes = []
    rel = path.relative_to(ROOT).as_posix()
    for m in re.finditer(r"#\[utoipa::path\s*\(", src):
        paren_start = m.end() - 1
        paren_end = find_matching(src, paren_start, "(", ")")
        body = src[paren_start + 1 : paren_end]
        routes.append(parse_utoipa_block(crate, body, rel))
    return routes


def expand_dynamic_routes(routes: list[dict]) -> list[dict]:
    extra = []
    # Matches describe_space_mark in libs/rust/web-api/src/openapi.rs.
    for r in routes:
        if r["path"] == "/v1/namespaces/{namespace}/mark-seen" and r["method"] == "POST":
            clone = dict(r)
            clone["path"] = "/v1/namespaces/{namespace}/spaces/{space}/mark-seen"
            clone["operation_id"] = "mark_space_seen"
            clone["params"] = list(r["params"]) + ["space"]
            extra.append(clone)
    # Matches describe_comments in libs/rust/web-api/src/openapi.rs.
    result_base = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments"
    targets = [
        ("file", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments", "file"),
        ("entry", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments", "key"),
        ("proposal", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments", "proposal"),
    ]
    for r in routes:
        for suffix in ("", "/{comment}", "/{comment}/text"):
            if r["path"] == result_base + suffix:
                for kind, target_base, param_name in targets:
                    clone = dict(r)
                    clone["path"] = target_base + suffix
                    clone["operation_id"] = r["operation_id"].replace("_result_", f"_{kind}_")
                    clone["params"] = [param_name if p == "task" else p for p in r["params"]]
                    extra.append(clone)
    return routes + extra


def group_for(route: dict) -> str:
    p = route["path"]
    if p in ("/v1/discovery", "/v1/skill", "/v1/openapi.json"):
        return "Server metadata"
    if p.startswith("/v1/me/") or p == "/v1/sign-in" or p.endswith(("/step-ups", "/tokens")):
        return "Account and sign-in"
    if "/audit-events" in p:
        return "Audit"
    if "/exports" in p:
        return "Exports"
    if "/notification-settings" in p or "/inbox" in p or p.endswith("/since-you-looked"):
        return "Inbox and notifications"
    if "/comments" in p:
        return "Comments"
    if "/pins" in p:
        return "Pins"
    if "/personal-context" in p:
        return "Personal context"
    if "/knowledge" in p:
        return "Knowledge"
    if "/requests" in p:
        return "Requests"
    if "/files" in p or "/previews" in p or "/preview-grants" in p:
        return "Files and previews"
    if "/goals" in p:
        return "Goals"
    if p.endswith("/changes") or p.endswith("/viewers"):
        return "Live updates"
    if "/tasks" in p:
        return "Tasks"
    if "/agents" in p or "/sign-ins" in p or "/join" in p or "/links/" in p or p.endswith("/session-start"):
        return "Agents and sign-ins"
    if "/people" in p or "/users" in p or "/cli-sign-ins" in p or "/setup-links" in p:
        return "People and namespace administration"
    if "/spaces" in p or p in ("/v1/namespaces", "/v1/namespaces/{namespace}") or "/home" in p or "/feed" in p or "/mark-seen" in p or "/search" in p or "/figures" in p or "/views/" in p:
        return "Namespaces and spaces"
    return "Other"


GROUP_ORDER = [
    "Server metadata",
    "Account and sign-in",
    "People and namespace administration",
    "Agents and sign-ins",
    "Namespaces and spaces",
    "Goals",
    "Tasks",
    "Files and previews",
    "Knowledge",
    "Personal context",
    "Requests",
    "Comments",
    "Pins",
    "Inbox and notifications",
    "Feed",
    "Audit",
    "Exports",
    "Live updates",
    "Other",
]


def generate() -> str:
    routes: list[dict] = []
    for crate, directory in SCAN_DIRS:
        for rs in sorted(directory.rglob("*.rs")):
            routes.extend(extract_routes_from_file(crate, rs))
    for rs in SERVER_FILES:
        routes.extend(extract_routes_from_file("server", rs))

    routes = expand_dynamic_routes(routes)

    # Deduplicate by (method, path).
    unique: dict[tuple[str, str], dict] = {}
    for r in routes:
        unique[(r["method"], r["path"])] = r
    all_routes = list(unique.values())

    grouped: dict[str, list[dict]] = {}
    for r in all_routes:
        grouped.setdefault(group_for(r), []).append(r)

    public_count = sum(1 for r in all_routes if not r["internal"])
    internal_count = sum(1 for r in all_routes if r["internal"])

    lines = [
        "# Web API reference",
        "",
        "Generated from `#[utoipa::path]` definitions in `libs/rust/web-api`,",
        "`libs/rust/auth`, `libs/rust/audit`, `libs/rust/notifications`,",
        "`libs/rust/live`, and `libs/rust/server`. Do not edit by hand; run",
        "`bash ci/docs/gen-web-api.sh` to regenerate.",
        "",
        "The live server serves its filtered OpenAPI document at",
        "`GET /api/v1/openapi.json` (Public listener) and `GET /openapi.json`",
        "(Internal listener, including `x-internal` routes).",
        "",
        f"Total endpoints: **{len(all_routes)}** ({public_count} public, {internal_count} internal).",
        "",
        "All non-anonymous endpoints expect `Authorization: Bearer <token>`. Write",
        "requests accept optional `Idempotency-Key` (UUIDv7) and `Idempotency-Item`.",
        "Errors return `application/problem+json`.",
        "",
        "## Sections",
        "",
    ]
    present_groups = [g for g in GROUP_ORDER if g in grouped]
    for g in present_groups:
        anchor = g.lower().replace(" ", "-")
        lines.append(f"- [{g}](#{anchor}) ({len(grouped[g])})")
    lines.append("")

    for g in present_groups:
        items = sorted(grouped[g], key=lambda r: (r["path"], METHOD_ORDER.get(r["method"], 99)))
        lines.append(f"## {g}")
        lines.append("")
        lines.append("| Method | Path | Operation | Auth | Scope | Statuses |")
        lines.append("| --- | --- | --- | --- | --- | --- |")
        for r in items:
            op = f"`{r['operation_id']}`" if r["operation_id"] else "—"
            auth = "None" if r["anonymous"] else "Bearer"
            scope = "Internal" if r["internal"] else "Public"
            statuses = ", ".join(r["statuses"]) if r["statuses"] else "—"
            lines.append(f"| `{r['method']}` | `{r['path']}` | {op} | {auth} | {scope} | {statuses} |")
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    content = generate()
    if "--check" in sys.argv[1:]:
        current = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if current != content:
            print(f"{OUT.relative_to(ROOT)} is stale; run bash ci/docs/gen-web-api.sh", file=sys.stderr)
            return 1
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(content, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
