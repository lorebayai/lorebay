#!/usr/bin/env python3
"""Generate docs/reference/scripts/web-api.md from dump-reference's assembled OpenAPI JSON."""

from pathlib import Path
import json
import os
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent.parent
OUT = ROOT / "docs/reference/scripts/web-api.md"
METHOD_ORDER = {"GET": 0, "POST": 1, "PUT": 2, "PATCH": 3, "DELETE": 4, "HEAD": 5, "OPTIONS": 6}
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
    "Audit",
    "Exports",
    "Live updates",
    "Other",
]
SPECIAL_HEADERS = {
    ("POST", "/v1/me/sign-in-attempts"): "Required `Idempotency-Key`; forbids `Idempotency-Item`",
    ("PATCH", "/v1/me/password"): "Required `Idempotency-Key`",
    ("PATCH", "/v1/me/profile"): "`Idempotency-Key` required when changing email (with database accounts and email changes enabled)",
    ("POST", "/v1/server/accounts/{account}/setup-links"): "Required `Idempotency-Key`",
    ("DELETE", "/v1/me/account"): "`Idempotency-Key` required when confirming deletion",
    ("DELETE", "/v1/namespaces/{namespace}/people/{person}"): "`Idempotency-Key` required when a fresh sign-in is required",
    ("POST", "/v1/namespaces/{namespace}/step-ups"): "Accepts recent browser proof under `sign_in.fresh_for` (default `1h`). `Idempotency-Key` required for accounts without a password.",
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context"): "Forbids `Idempotency-Item`",
    ("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/personal-context"): "Forbids `Idempotency-Item`",
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals"): "Forbids `Idempotency-Item`",
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/approve"): "Forbids `Idempotency-Item`",
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/decline"): "Forbids `Idempotency-Item`",
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context/propose"): "Forbids `Idempotency-Item`",
}
SPECIAL_AUTH = {
    ("POST", "/v1/me/sessions"): "None (password/email_link/recovery) or Bearer (hosted)",
    ("PATCH", "/v1/me/notification-settings"): "Bearer or none (`unsubscribe_token` only)",
    ("GET", "/v1/me/setup-links/by-code"): "None (original code) or Bearer (confirm code)",
    ("PATCH", "/v1/me/password"): "Bearer or setup code in body",
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload"): "Bearer (for a person's store, from the sign-in that started it); an agent's upload address key also works for parts and progress",
}


def md_cell(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip().replace("|", "\\|")


def group_for(path: str) -> str:
    if path in ("/v1/discovery", "/v1/skill", "/v1/openapi.json"):
        return "Server metadata"
    if path.startswith("/v1/me/") or path == "/v1/sign-in" or path.endswith(("/step-ups", "/tokens")):
        return "Account and sign-in"
    if "/audit-events" in path:
        return "Audit"
    if "/exports" in path:
        return "Exports"
    if "/notification-settings" in path or "/inbox" in path or path.endswith("/since-you-looked"):
        return "Inbox and notifications"
    if "/comments" in path:
        return "Comments"
    if "/pins" in path:
        return "Pins"
    if "/personal-context" in path:
        return "Personal context"
    if "/knowledge" in path:
        return "Knowledge"
    if "/requests" in path:
        return "Requests"
    if "/files" in path or "/previews" in path or "/preview-grants" in path:
        return "Files and previews"
    if "/goals" in path:
        return "Goals"
    if path.endswith("/changes") or path.endswith("/viewers"):
        return "Live updates"
    if "/tasks" in path:
        return "Tasks"
    if "/agents" in path or "/sign-ins" in path or "/join" in path or "/links/" in path or path.endswith("/session-start"):
        return "Agents and sign-ins"
    if "/people" in path or "/users" in path or "/cli-sign-ins" in path or "/setup-links" in path:
        return "People and namespace administration"
    if "/spaces" in path or path in ("/v1/namespaces", "/v1/namespaces/{namespace}") or "/home" in path or "/feed" in path or "/mark-seen" in path or "/search" in path or "/figures" in path or "/views/" in path:
        return "Namespaces and spaces"
    return "Other"


def auth_label(method: str, path: str, operation: dict) -> str:
    if (method, path) in SPECIAL_AUTH:
        return SPECIAL_AUTH[(method, path)]
    security = operation.get("security")
    if security is None:
        return "Bearer"
    if not security:
        return "None"
    schemes = []
    has_none = False
    for requirement in security:
        if not requirement:
            has_none = True
        else:
            for key in requirement:
                label = "Bearer" if key == "bearer" else key
                if label not in schemes:
                    schemes.append(label)
    if has_none and schemes:
        return "None or " + " / ".join(schemes)
    if has_none:
        return "None"
    return " or ".join(schemes) if schemes else "Bearer"


def format_prereq(name: str) -> str:
    if name == "AccountJoinPrompt":
        return "host-provided `AccountJoinPrompt`"
    return f"`{name}`"


def notes_for(method: str, path: str, operation: dict, prereqs: list[str], in_default: bool) -> str:
    parts = []
    if not in_default:
        needs = ", ".join(format_prereq(p) for p in prereqs) if prereqs else "disabled by default"
        parts.append(f"Conditional ({needs})")
    if special := SPECIAL_HEADERS.get((method, path)):
        parts.append(special)
    else:
        for param in operation.get("parameters") or []:
            if isinstance(param, dict) and param.get("in") == "header" and param.get("name") == "Idempotency-Key" and param.get("required"):
                parts.append("Required `Idempotency-Key`")
                break
    if operation.get("operationId") in ("get_task", "get_namespace_task"):
        parts.append("`stepped_in` beside `result`: addressed suggestions and person-decided answers; shared-channel sign-ins receive generic notices")
    return "; ".join(parts)


def collect_ops(doc: dict) -> dict[tuple[str, str], dict]:
    ops: dict[tuple[str, str], dict] = {}
    for path, item in (doc.get("paths") or {}).items():
        if not isinstance(item, dict):
            continue
        for method, operation in item.items():
            upper = method.upper()
            if upper in METHOD_ORDER and isinstance(operation, dict):
                ops[(upper, path)] = operation
    return ops


def load_openapi() -> dict:
    if json_path := os.environ.get("DUMP_REFERENCE_JSON"):
        return json.loads(Path(json_path).read_text(encoding="utf-8"))["openapi"]
    binary = os.environ.get("DUMP_REFERENCE_BIN", str(ROOT / "target/debug/dump-reference"))
    if not Path(binary).is_file():
        print(f"missing binary: {binary} (build with cargo build -p lorebay-server --features sqlite --bin dump-reference)", file=sys.stderr)
        sys.exit(1)
    result = subprocess.run([binary], capture_output=True, text=True, check=False)
    if result.returncode != 0:
        raise RuntimeError(f"{binary} failed: {result.stderr.strip()}")
    return json.loads(result.stdout)["openapi"]


def generate() -> str:
    bundle = load_openapi()
    default_full = collect_ops(bundle["default_full"])
    default_public = set(collect_ops(bundle["default_public"]).keys())
    all_full = collect_ops(bundle["all_full"])
    all_public = set(collect_ops(bundle["all_public"]).keys())
    prerequisites = bundle.get("prerequisites") or {}

    def_pub_count = len(default_public)
    def_int_count = len(default_full) - def_pub_count
    cond_count = len(all_full) - len(default_full)

    grouped: dict[str, list[tuple[str, str, dict]]] = {}
    for (method, path), op in all_full.items():
        grouped.setdefault(group_for(path), []).append((method, path, op))

    lines = [
        "# Web API",
        "",
        "**Applies to:** Lorebay Cloud and self-hosted.",
        "",
        "Every HTTP endpoint for scripts and programs that talk to Lorebay",
        "directly, with authentication, scope, status codes, and header rules.",
        "For error codes, problem fields, and stable IDs, see",
        "[Exact rules, codes and errors](../agent-builders/rules.md).",
        "",
        "Check the address in your browser: **lorebay.ai** is Lorebay Cloud;",
        "any other address is a company or self-hosted server.",
        "",
        "## On Lorebay Cloud (lorebay.ai)",
        "",
        "Call endpoints marked **Public** under your Lorebay Cloud API base",
        "(for example, `/api/v1/openapi.json`). Endpoints marked **Internal**",
        "are for self-hosted server internals and are not exposed on Lorebay",
        "Cloud.",
        "",
        "## On a company or self-hosted server",
        "",
        "Endpoints marked **Public** are mounted under `bases.api` (which",
        "defaults to `<web>/api`, so `/v1/openapi.json` is served at",
        "`/api/v1/openapi.json`). Endpoints marked **Internal** (such as",
        "`POST /v1/me/sessions` and `/openapi.json`) are mounted directly at",
        "the Internal listener root.",
        "",
        f"Default endpoints enabled in `lorebayd`: **{len(default_full)}** ({def_pub_count} public, {def_int_count} internal).",
        f"Conditional endpoints (disabled by default): **{cond_count}** (labeled in Notes with their prerequisite surface or host-provided capability).",
        "",
        "Endpoints requiring `Bearer` expect `Authorization: Bearer <token>`.",
        "Most write requests accept optional `Idempotency-Key` (UUIDv7) and",
        "`Idempotency-Item`; operations that require or forbid these headers are",
        "called out in Notes. Errors return `application/problem+json`.",
        "",
        "## Sections",
        "",
    ]
    present = [g for g in GROUP_ORDER if g in grouped]
    for g in present:
        anchor = g.lower().replace(" ", "-")
        lines.append(f"- [{g}](#{anchor}) ({len(grouped[g])})")
    lines.append("")

    for g in present:
        items = sorted(grouped[g], key=lambda item: (item[1], METHOD_ORDER.get(item[0], 99)))
        lines.extend([f"## {g}", "", "| Method | Path | Operation | Auth | Scope | Statuses | Notes |", "| --- | --- | --- | --- | --- | --- | --- |"])
        for method, path, op in items:
            op_id = f"`{op['operationId']}`" if op.get("operationId") else "—"
            auth = md_cell(auth_label(method, path, op))
            in_default = (method, path) in default_full
            scope = "Public" if (method, path) in (default_public if in_default else all_public) else "Internal"
            statuses = ", ".join(sorted((op.get("responses") or {}).keys(), key=lambda c: (0, int(c)) if c.isdigit() else (1, c))) or "—"
            prereqs = prerequisites.get(f"{method} {path}", [])
            notes = md_cell(notes_for(method, path, op, prereqs, in_default)) or "—"
            lines.append(f"| `{method}` | `{path}` | {op_id} | {auth} | {scope} | {statuses} | {notes} |")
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
