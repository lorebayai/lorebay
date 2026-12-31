#!/usr/bin/env python3
import sys

if sys.version_info < (3, 11):
    raise SystemExit(0)

from collections.abc import Callable, Iterator
from contextlib import contextmanager
import base64
import copy
import ctypes
from datetime import datetime
import errno
import fcntl
import hashlib
import http.client
import json
import math
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import ssl
import stat
import subprocess
import tempfile
import time


def _process_start() -> float:
    now = time.monotonic()
    try:
        if sys.platform == "darwin":
            proc_pidinfo = ctypes.CDLL(None).proc_pidinfo
            proc_pidinfo.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_uint64, ctypes.c_void_p, ctypes.c_int]
            proc_pidinfo.restype = ctypes.c_int
            info = ctypes.create_string_buffer(136)
            if proc_pidinfo(os.getpid(), 3, 0, info, 136) != 136:
                return now
            seconds, micros = (ctypes.c_uint64 * 2).from_buffer(info, 120)
            age = time.time() - seconds - micros / 1e6
        else:
            _, sep, rest = Path("/proc/self/stat").read_text(encoding="utf-8").rpartition(")")
            if not sep:
                return now
            age = time.clock_gettime(time.CLOCK_BOOTTIME) - int(rest.split()[19]) / os.sysconf("SC_CLK_TCK")
    except (OSError, ValueError, AttributeError, IndexError, ZeroDivisionError, ctypes.ArgumentError):
        return now
    # hooks.json ends a hook at 10 s, so an age of a minute is a misread clock.
    return now - age if 0 <= age < 60 else now


# Counts from the fork, because run.sh and Python's own start spend the hook's time too.
_PROCESS_START = _process_start()

import tomllib
from typing import Any, NamedTuple
import urllib.error
import urllib.parse
import urllib.request
import uuid

# Keep below the hook timeout so timeouts always exit 0 and trip backoff cleanly.
REQUEST_DEADLINE_SECONDS = 5.0
BACKOFF_SECONDS = 60.0
DISCOVERY_TTL_SECONDS = 3600.0
RENEWAL_INTERVAL_SECONDS = 300.0
# Exceeds REQUEST_DEADLINE_SECONDS so parallel tool calls deduplicate without locking out a crashed worker.
RENEWAL_IN_FLIGHT_SECONDS = 10.0
MINT_IN_FLIGHT_SECONDS = 10.0
MAX_SESSIONS = 128
MAX_REPO_AGENTS = 128
GIT_TIMEOUT_SECONDS = 0.5
STOP_REMINDER_COOLDOWN_SECONDS = 1800.0
_DURATION_UNITS = {"ms": 1, "s": 1_000, "m": 60_000, "h": 3_600_000, "d": 86_400_000}
_DURATION_RE = re.compile(r"^([0-9]+)(ms|s|m|h|d)$")
_U64_MAX = (1 << 64) - 1
_DEFAULT_HOOK_LIMITS = {
    "renewal_every": RENEWAL_INTERVAL_SECONDS,
    "reminder_every": STOP_REMINDER_COOLDOWN_SECONDS,
    "pause_after_failure": BACKOFF_SECONDS,
    "refresh_every": DISCOVERY_TTL_SECONDS,
}
ANTIGRAVITY_SIGN_INS = "mcp_oauth_tokens.json"
SAVED_RESULT_MAX_BYTES = 2 * 1024 * 1024
LOOPBACK_HOSTS = frozenset({"localhost", "127.0.0.1", "::1"})
MCP_PROTOCOL_VERSION = "2026-07-28"
# Web firewalls refuse Python's default User-Agent.
USER_AGENT = "lorebay-plugin/0.1.4"
CLAUDE_SESSION_START_UTF16_CAP = 10_000
CODEX_SESSION_START_TOKEN_CAP = 2_500
CODEX_APPROX_BYTES_PER_TOKEN = 4
SESSION_START_AGENT_PART_LIMIT = 1_000
# Tasks and waiting requests each stay under 2,000.
SESSION_START_LIST_PART_LIMIT = 1_999
OTHERS_WORK_PART_LIMIT = 2_000
OTHERS_WORK_CUT_LINE = "Others worked on more tasks · list_tasks"
SESSION_START_TOO_LONG_LINE = (
    "This briefing is longer than this tool shows at once. If it was saved to a file, "
    "read the whole file before you work; otherwise call get_session_start."
)
SESSION_START_NO_ANSWER_LINE = (
    "Lorebay could not be reached or refused the request, so your Rules, tasks and waiting requests are "
    "missing. Tell your person, work on, and call get_session_start over MCP to try again."
)
ORGANIZATIONS_FILE = "lorebay-organizations.json"
# run.sh reads this name: it says a second organization is or was connected.
SEVERAL_ORGANIZATIONS_MARKER = "lorebay-several-organizations"
NEW_CHAT_SOURCES = frozenset({"startup", "clear"})
SIGN_IN_TOOLS = frozenset({"authenticate", "complete_authentication"})
NEW_CHAT_LINE = "Start a new chat to work in Lorebay."
NO_SERVER_LINE = "No valid Lorebay MCP server is configured."
SESSION_START_SIGNED_OUT_LINE = "Lorebay sign-in expired or unauthorized; call get_session_start over MCP."
NO_SIGN_IN_TO_USE_LINE = "Copy the message from that organization's Agents page and paste it here."
CHECK_FAILED_STATUS = 1
CONTROL_RUN_RE = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028\u2029]+")
# Embeddings, overrides and isolates can reverse the text that follows them.
TEXT_DIRECTION_RE = re.compile(r"[\u202a-\u202e\u2066-\u2069]")
# Rules are given whole, Personal context is escaped and the map's line breaks are real.
UNCLEANED_PATHS = frozenset({("rules", "content"), ("personal_context", "text"), ("map", "text")})
# The server's escaping of Personal context, for the characters `json.dumps` leaves as they are.
PERSONAL_CONTEXT_ESCAPE_RE = re.compile(r"[\x7f-\x9f\u2028-\u202e\u2066-\u2069<>`]")
STOP_REMINDER_CMD_RE = re.compile(r"^\s*[/$]lorebay:stop-reminder(?:\s+(.*?))?\s*$", re.IGNORECASE)
CHOOSE_CMD_RE = re.compile(r"^\s*[/$]lorebay:choose(?:\s+(.*?))?\s*$", re.IGNORECASE)
CLEAR_CHOICE_CMD_RE = re.compile(r"^\s*[/$]lorebay:clear-choice(?:\s+(.*?))?\s*$", re.IGNORECASE)
STATUS_CMD_RE = re.compile(r"^\s*[/$]lorebay:status(?:\s+(.*?))?\s*$", re.IGNORECASE)
USE_CMD_RE = re.compile(r"^\s*[/$]lorebay:use(?:\s+(.*?))?\s*$", re.IGNORECASE)
# Any line, or after an editor's note of its open file: a prompt this misses reaches the model with its code.
UNATTENDED_RUN_CMD_RE = re.compile(
    r"(?:^|</ide_\w+>)\s*[/$]lorebay:unattended-run(.*)", re.IGNORECASE | re.DOTALL | re.MULTILINE
)
RUN_CODE_GRANT = "urn:lorebay:params:oauth:grant-type:run-code"
RUN_NOT_SENT_LINE = "Lorebay could not be reached, so the code is still unused. Try again."
RUN_NO_ANSWER_LINE = (
    "No answer came back from Lorebay, so the code may be used up. "
    "If it is, disconnect that unattended run and add another."
)
CHOICE_FIELDS = (
    "agent_id",
    "agent_name",
    "space_id",
    "space_slug",
    "tenant",
    "namespace",
    "server",
    "confirmed",
)
CHOICE_SNAPSHOT_FIELDS = ("agent_id", "agent_name", "space_id", "space_slug", "server")
USER_QUESTION_TOOLS = frozenset({"AskUserQuestion"})
_UNSET = object()
# Antigravity reads an answer from every hook, so one with nothing to say still prints `{}`.
_wrote_output = False


class _DeadlineExceeded(Exception):
    pass


WORK_TOOLS = frozenset({
    "start_task",
    "create_task",
    "claim_task",
    "change_task",
    "finish_task",
    "cancel_task",
    "add_checkpoint",
    "propose_knowledge",
    "ask_question",
    "ask_approval",
    "offer_task",
})
TASK_LEASE_TOOLS = WORK_TOOLS | frozenset({"upload_file", "link_file"})
ENDED_TASK_STATES = frozenset({"done", "failed", "canceled"})
HELD_TASK_STATES = frozenset({"working", "waiting"})
PRUNE_ERROR_CODES = frozenset({
    "task.state_invalid",
    "task.failed",
    "task.canceled",
    "task.not_found",
    "not_found.generic",
    "task.held",
    "space.sponsor_removed",
})
SIGN_IN_STOP_ERROR_CODES = frozenset({
    "agent_sign_in.ended",
    "auth.unauthorized",
    "caller.account_deleted",
})
AGENT_TRANSIENT_REFUSAL_CODES = frozenset({"agent.too_many_writes"})
SERVER_SCOPED_FIELDS = (
    "launch_agent",
    "agent_id",
    "agent_name",
    "space_id",
    "space_slug",
    "space_name",
    "tenant",
    "namespace",
    "org_name",
    "confirmed",
    "tasks",
    "last_renewed_at",
    "renewal_in_flight_until",
    "discovery_backoff_until",
    "renewal_cursor",
    "last_seen_arrival_id",
    "told_arrival_ids",
)
AGENT_SCOPED_FIELDS = ("agent_name", "space_id", "space_slug", "space_name", "last_seen_arrival_id", "told_arrival_ids")


class _SingleOriginRedirectHandler(urllib.request.HTTPRedirectHandler):
    def __init__(self, allowed_origin: tuple[str, str]):
        self._allowed_origin = allowed_origin

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        next_req = super().redirect_request(req, fp, code, msg, headers, newurl)
        if next_req is None:
            return None
        target = urllib.parse.urlsplit(next_req.full_url)
        if (target.scheme, target.netloc) != self._allowed_origin:
            for key in list(next_req.headers):
                if key.lower() == "authorization":
                    del next_req.headers[key]
        return next_req


class _NoRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def _normalize_url(url: str | None) -> str | None:
    if not isinstance(url, str):
        return None
    cleaned = url.strip().rstrip("/")
    return cleaned or None


def is_allowed_url(url: str) -> bool:
    parts = urllib.parse.urlsplit(url)
    if parts.scheme == "https" and bool(parts.netloc):
        return True
    return parts.scheme == "http" and parts.hostname in LOOPBACK_HOSTS


class McpNamespace(NamedTuple):
    slug: str
    id: str


_SLUG_RE = re.compile(r"^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$")
_CANONICAL_UUID_RE = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")


def extract_namespace(mcp_url: str) -> McpNamespace | None:
    parts = urllib.parse.urlsplit(mcp_url)
    if parts.query or parts.fragment or "//" in parts.path.rstrip("/"):
        return None
    segments = [seg for seg in parts.path.rstrip("/").split("/") if seg]
    if len(segments) < 2:
        return None
    slug, ns_id = segments[-2], segments[-1]
    if not _SLUG_RE.fullmatch(slug) or not _CANONICAL_UUID_RE.fullmatch(ns_id):
        return None
    return McpNamespace(slug=slug, id=ns_id)


def _valid_mcp_url(raw_url: Any) -> str | None:
    url = _normalize_url(raw_url)
    return url if url and is_allowed_url(url) and extract_namespace(url) else None


def read_json(path: Path, *, strict: bool = False) -> dict[str, Any]:
    """`strict` raises for a file that is there and can't be read, which otherwise reads as empty."""
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(data, dict):
            raise ValueError(f"{path} holds no object")
        return data
    except FileNotFoundError:
        return {}
    except (OSError, ValueError):
        if strict:
            raise
        return {}


def _replace_json_file(path: Path, data: dict[str, Any]) -> None:
    _write_atomic_bytes(path, (json.dumps(data, indent=2) + "\n").encode("utf-8"), 0o600)


def update_json_file(path: Path, mutator: Callable[[dict[str, Any]], dict[str, Any]]) -> dict[str, Any]:
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    lock_path = path.with_suffix(".lock")
    fd = os.open(lock_path, os.O_CREAT | os.O_RDWR, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        current = read_json(path)
        before = copy.deepcopy(current)
        updated = mutator(current)
        # A person edits choices.json without the lock, so a write that changes nothing could undo the edit.
        if updated == before:
            return updated
        _replace_json_file(path, updated)
        return updated
    finally:
        try:
            fcntl.flock(fd, fcntl.LOCK_UN)
        finally:
            os.close(fd)


def claude_config_dir() -> Path:
    raw = os.environ.get("CLAUDE_CONFIG_DIR", "").strip()
    return Path(raw) if raw else Path.home() / ".claude"


def codex_home() -> Path:
    raw = os.environ.get("CODEX_HOME", "").strip()
    return Path(raw) if raw else Path.home() / ".codex"


def _claude_connections(*, strict: bool = False) -> dict[str, list[str]]:
    """The names of the user's `lorebay-…` connections by address; a project's entries don't count."""
    folder = os.environ.get("CLAUDE_CONFIG_DIR", "").strip()
    # Claude Code keeps this file beside `~/.claude`, not in it, unless CLAUDE_CONFIG_DIR names a folder.
    servers = read_json((Path(folder) if folder else Path.home()) / ".claude.json", strict=strict).get("mcpServers")
    found: dict[str, list[str]] = {}
    for name, entry in servers.items() if isinstance(servers, dict) else ():
        url = _valid_mcp_url(entry.get("url")) if isinstance(entry, dict) else None
        if name.startswith("lorebay-") and url:
            found.setdefault(url, []).append(name)
    return found


def _read_codex_config(*, strict: bool = False) -> dict[str, Any]:
    try:
        with (codex_home() / "config.toml").open("rb") as handle:
            return tomllib.load(handle)
    except FileNotFoundError:
        return {}
    except (OSError, ValueError):
        if strict:
            raise
        return {}


def _read_codex_mcp_url(*, strict: bool = False) -> str | None:
    servers = _read_codex_config(strict=strict).get("mcp_servers")
    if not isinstance(servers, dict):
        return None
    lorebay = servers.get("lorebay")
    return _valid_mcp_url(lorebay.get("url")) if isinstance(lorebay, dict) else None


def _classify_plugin_path(path: Path, codex_dir: Path, claude_dir: Path) -> str | None:
    resolved = path.expanduser().resolve()
    if resolved.is_relative_to(codex_dir) or ".codex" in resolved.parts:
        return "codex"
    if resolved.is_relative_to(claude_dir) or ".claude" in resolved.parts:
        return "claude"
    return None


def _antigravity_plugin_data() -> Path | None:
    """`~/.gemini/antigravity-cli/plugin_data/<plugin>`, the only data folder an Antigravity hook uses."""
    raw = os.environ.get("PLUGIN_DATA", "").strip()
    if not raw:
        return None
    path = Path(os.path.realpath(raw))
    gemini = Path(os.path.realpath(Path.home() / ".gemini"))
    parts = path.relative_to(gemini).parts if path.is_relative_to(gemini) else ()
    return path if len(parts) == 3 and parts[:2] == ("antigravity-cli", "plugin_data") else None


def _is_antigravity_hook() -> bool:
    # Antigravity sets Codex's variables too, so its hooks.json names it in an argument no other hooks.json passes.
    return sys.argv[2:3] == ["antigravity"]


def detect_harness() -> str | None:
    if _is_antigravity_hook():
        return "antigravity" if _antigravity_plugin_data() else None
    codex_dir = codex_home().expanduser().resolve()
    claude_dir = claude_config_dir().expanduser().resolve()
    candidates = [
        Path(raw)
        for key in ("PLUGIN_ROOT", "PLUGIN_DATA", "CLAUDE_PLUGIN_ROOT", "CLAUDE_PLUGIN_DATA")
        if (raw := os.environ.get(key, "").strip())
    ]
    candidates.append(Path(__file__))
    for candidate in candidates:
        harness = _classify_plugin_path(candidate, codex_dir, claude_dir)
        if harness is not None:
            return harness
    if os.environ.get("PLUGIN_ROOT", "").strip() or os.environ.get("PLUGIN_DATA", "").strip():
        return "codex"
    has_codex = bool(os.environ.get("CODEX_HOME", "").strip())
    has_claude = bool(os.environ.get("CLAUDE_CONFIG_DIR", "").strip())
    if has_codex and not has_claude:
        return "codex"
    if has_claude and not has_codex:
        return "claude"
    if os.environ.get("CLAUDE_PLUGIN_DATA", "").strip():
        return "claude"
    if _claude_connections():
        return "claude"
    if _read_codex_mcp_url():
        return "codex"
    return None


def state_paths(harness: str) -> dict[str, Path]:
    names = ("choices", "sessions", "circuit", "discovery", "renewal", "plugin_offer")
    if harness == "claude":
        plugin_data = os.environ.get("CLAUDE_PLUGIN_DATA", "").strip()
        if plugin_data:
            base = Path(plugin_data)
            return {name: base / f"{name}.json" for name in names}
        base = claude_config_dir()
    elif harness == "antigravity":
        base = _antigravity_plugin_data()
        return {name: base / f"{name}.json" for name in names}
    else:
        base = codex_home()
    return {name: base / f"lorebay-{name}.json" for name in names}


def _read_antigravity_mcp_url() -> str | None:
    servers = read_json(Path.home() / ".gemini" / "config" / "mcp_config.json").get("mcpServers")
    lorebay = servers.get("lorebay") if isinstance(servers, dict) else None
    if not isinstance(lorebay, dict) or lorebay.get("disabled") is True:
        return None
    return _valid_mcp_url(lorebay.get("serverUrl") or lorebay.get("url"))


def read_connections(harness: str, *, strict: bool = False) -> dict[str, list[str]]:
    """Connection names by address."""
    if harness == "claude":
        return _claude_connections(strict=strict)
    url = _read_antigravity_mcp_url() if harness == "antigravity" else _read_codex_mcp_url(strict=strict)
    return {url: ["lorebay"]} if url else {}


def _organization_id(url: Any) -> str | None:
    url = _normalize_url(url)
    namespace = extract_namespace(url) if url else None
    return namespace.id if namespace else None


def _same_organization(first: Any, second: Any) -> bool:
    found = _organization_id(first)
    return found is not None and found == _organization_id(second)


def _slug(url: str) -> str:
    namespace = extract_namespace(url)
    return namespace.slug if namespace else ""


Organizations = dict[str, dict[str, list[str]]]


def _organizations(connections: dict[str, list[str]]) -> Organizations:
    """Connections by the organization ID in their address: two with one ID are one organization."""
    found: Organizations = {}
    for url, names in connections.items():
        found.setdefault(_organization_id(url) or "", {})[url] = names
    return found


def _organization_slug(addresses: dict[str, list[str]]) -> str:
    return _slug(next(iter(addresses)))


def _tool_folder(harness: str) -> Path:
    return claude_config_dir() if harness == "claude" else codex_home()


def _id_list(value: Any) -> list[str]:
    return [item for item in value if isinstance(item, str)] if isinstance(value, list) else []


def _current_of(saved: dict[str, Any]) -> tuple[str, str] | None:
    current = saved.get("current")
    if not isinstance(current, dict) or not (found := _nonempty_str(current.get("id"))):
        return None
    return found, _nonempty_str(current.get("slug")) or found


def _update_organizations(
    harness: str,
    organizations: Organizations,
    change: Callable[[dict[str, Any]], None] | None = None,
) -> None:
    """Every hook's part of the saved organizations: each ID ever connected, and no sign-in of a removed one."""
    folder = _tool_folder(harness)
    path = folder / ORGANIZATIONS_FILE

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        ever = _id_list(doc.get("ever"))
        ever += [found for found in organizations if found not in ever]
        updated = {
            "current": doc.get("current"),
            "signed_in": [found for found in _id_list(doc.get("signed_in")) if found in organizations],
            "ever": ever,
        }
        if change:
            change(updated)
        # Before the save: run.sh refuses a failed check by this file alone.
        if len(ever) > 1:
            (folder / SEVERAL_ORGANIZATIONS_MARKER).touch()
        return updated

    if organizations or path.exists():
        update_json_file(path, mutate)


def _several_ever(harness: str) -> bool:
    return (_tool_folder(harness) / SEVERAL_ORGANIZATIONS_MARKER).exists()


def _signed_in(harness: str, organizations: Organizations) -> list[str]:
    return [
        found
        for found, addresses in organizations.items()
        if any(_read_sign_in(harness, url, _extract_token_from_entry) for url in addresses)
    ]


class Chat(NamedTuple):
    """The organization a chat works in: its address and connection names, or why it has none."""

    url: str = ""
    names: tuple[str, ...] = ()
    refusal: str = ""
    organizations: Organizations = {}
    # The current organization a new chat found removed.
    removed: str = ""


def _chat_in(organizations: Organizations, found: str, address: str | None = None, removed: str = "") -> Chat:
    addresses = organizations[found]
    url = address if address in addresses else next(iter(addresses))
    names = [name for held in sorted(addresses, key=lambda held: held != url) for name in addresses[held]]
    return Chat(url, tuple(names), "", organizations, removed)


def _other_organization_line(chat_slug: str, other_slug: str) -> str:
    return (
        f"This chat works in {chat_slug}. For {other_slug}, "
        f"ask your person to say 'use {other_slug} next time' in this chat. "
        "When they do, run the organization-switch command from this chat's session-start instructions and show its answer; "
        "then have your person start a new chat."
    )


def _no_organization_line(organizations: Organizations, removed: str) -> str:
    if len(organizations) < 2:
        return NEW_CHAT_LINE
    slugs = [_organization_slug(addresses) for addresses in organizations.values()]
    opening = f"{removed} is no longer connected. " if removed else ""
    return (
        f"{opening}Several organizations are connected: {', '.join(slugs)}. Ask your person which one to use, "
        f"have them say 'use {slugs[0]} next time', naming it, then start a new chat."
    )


def _write_chat_record(sessions_path: Path, session_id: str, fields: dict[str, Any]) -> None:
    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        entry = current.get(session_id) if isinstance(current.get(session_id), dict) else {}
        updated = {key: value for key, value in {**entry, **fields}.items() if value is not None}
        if updated == entry:
            return doc
        current[session_id] = {**updated, "updated_at": time.time()}
        return _sessions_doc(doc, current)

    update_json_file(sessions_path, mutate)


def _choose_for_new_chat(harness: str, organizations: Organizations) -> Chat:
    """The order a new Claude Code chat takes its organization in."""
    signed = _signed_in(harness, organizations)
    chosen: list[str | None] = [None]
    removed: list[str] = [""]

    def change(doc: dict[str, Any]) -> None:
        # Decided under the file's lock, so two chats starting together agree.
        current = _current_of(doc)
        fresh = [found for found in signed if found not in doc["signed_in"]]
        if len(fresh) == 1:
            chosen[0] = fresh[0]
        elif current and current[0] in organizations:
            chosen[0] = current[0]
        else:
            removed[0] = current[1] if current else ""
            chosen[0] = next(iter(organizations)) if len(organizations) == 1 else None
        doc["current"] = (
            {"id": chosen[0], "slug": _organization_slug(organizations[chosen[0]])} if chosen[0] else None
        )
        doc["signed_in"] += [found for found in signed if found not in doc["signed_in"]]

    _update_organizations(harness, organizations, change)
    if chosen[0]:
        return _chat_in(organizations, chosen[0], removed=removed[0])
    return Chat("", (), _no_organization_line(organizations, removed[0]), organizations, removed[0])


def _keep_first_organization(harness: str, organizations: Organizations) -> None:
    if len(organizations) != 1 or (_tool_folder(harness) / ORGANIZATIONS_FILE).exists():
        return
    found, addresses = next(iter(organizations.items()))
    signed = _signed_in(harness, organizations)

    def change(doc: dict[str, Any]) -> None:
        doc["current"] = {"id": found, "slug": _organization_slug(addresses)}
        doc["signed_in"] = signed

    _update_organizations(harness, organizations, change)


def chat_organization(
    harness: str,
    session_id: str | None,
    source: str | None = None,
    *,
    strict: bool = False,
    read_only: bool = False,
) -> Chat:
    """The one place that says which organization a chat works in. `source` is SessionStart's."""
    if harness == "antigravity":
        connections = read_connections(harness)
        organizations = _organizations(connections)
        url = _read_antigravity_mcp_url()
        return Chat(url, tuple(connections[url]), "", organizations) if url else Chat()
    # Strict: an unreadable config taken for no connection would forget each sign-in.
    organizations = _organizations(read_connections(harness, strict=True))
    if strict:
        read_json(_tool_folder(harness) / ORGANIZATIONS_FILE, strict=True)
    sessions_path = state_paths(harness)["sessions"]
    sessions = read_json(sessions_path, strict=strict).get("sessions")
    entry = sessions.get(session_id) if isinstance(sessions, dict) and session_id else None
    new = source in NEW_CHAT_SOURCES
    if not read_only:
        if not new:
            _keep_first_organization(harness, organizations)
        _update_organizations(harness, organizations)
    if not organizations:
        return Chat()

    if new:
        if harness == "claude":
            chat = _choose_for_new_chat(harness, organizations)
        else:
            chat = _chat_in(organizations, next(iter(organizations)))
        if session_id:
            record = {"server": chat.url, "removed": chat.removed if not chat.url else None, "moved": None}
            _write_chat_record(sessions_path, session_id, record)
        return chat

    if not isinstance(entry, dict) or not isinstance(entry.get("server"), str):
        if _several_ever(harness):
            return Chat("", (), NEW_CHAT_LINE, organizations)
        chat = _chat_in(organizations, next(iter(organizations)))
        if session_id and not read_only:
            _write_chat_record(sessions_path, session_id, {"server": chat.url})
        return chat

    address = _normalize_url(entry["server"])
    found = _organization_id(address)
    if not address or not found:
        removed = _nonempty_str(entry.get("removed")) or ""
        return Chat("", (), _no_organization_line(organizations, removed), organizations)
    if harness == "claude":
        if found in organizations:
            return _chat_in(organizations, found, address)
        refusal = f"This chat worked in {_slug(address)}, which is no longer connected. Start a new chat."
        return Chat("", (), refusal, organizations)

    # Codex keeps an open chat on the connection it started with; a resume reconnects to the config's.
    moved = entry.get("moved") is True
    if source == "resume":
        moved = found not in organizations
        _write_chat_record(sessions_path, session_id or "", {"moved": True if moved else None})
    if moved:
        pointed = _organization_slug(next(iter(organizations.values())))
        return Chat("", (), _other_organization_line(_slug(address), pointed), organizations)
    if found in organizations:
        return _chat_in(organizations, found)
    return Chat(address, ("lorebay",), "", organizations)


def _is_tool_of(tool_name: str, names: list[str]) -> bool:
    return any(tool_name.startswith(f"mcp__{name}__") for name in names)


def _extract_token_from_entry(entry: dict[str, Any]) -> str | None:
    for key in ("accessToken", "access_token"):
        value = entry.get(key)
        if isinstance(value, str) and value.strip():
            return value.strip()
    nested = entry.get("token_response")
    if isinstance(nested, dict):
        value = nested.get("access_token") or nested.get("accessToken")
        if isinstance(value, str) and value.strip():
            return value.strip()
    return None


def _entry_matches_server(entry: dict[str, Any], mcp_url: str) -> bool:
    for field in ("serverUrl", "server_url", "url"):
        val = _normalize_url(entry.get(field))
        if val:
            return val == mcp_url
    return False


def _find_in_store(
    data: dict[str, Any],
    harness: str,
    mcp_url: str,
    names: list[str],
    extract: Callable[[dict[str, Any]], str | None],
) -> str | None:
    if harness == "claude":
        oauth = data.get("mcpOAuth")
        if not isinstance(oauth, dict):
            return None
        entries = oauth.values()
    else:
        entries = data.values()
    name_field = "serverName" if harness == "claude" else "server_name"
    for entry in entries:
        if isinstance(entry, dict) and entry.get(name_field) in names and _entry_matches_server(entry, mcp_url):
            value = extract(entry)
            if value:
                return value
    return None


def _read_mac_keychain_json(service: str) -> dict[str, Any] | None:
    if sys.platform != "darwin":
        return None
    try:
        security = ctypes.CDLL("/System/Library/Frameworks/Security.framework/Security")
        security.SecKeychainSetUserInteractionAllowed.argtypes = [ctypes.c_bool]
        security.SecKeychainSetUserInteractionAllowed.restype = ctypes.c_int32
        security.SecKeychainFindGenericPassword.argtypes = [
            ctypes.c_void_p,
            ctypes.c_uint32,
            ctypes.c_char_p,
            ctypes.c_uint32,
            ctypes.c_char_p,
            ctypes.POINTER(ctypes.c_uint32),
            ctypes.POINTER(ctypes.c_void_p),
            ctypes.c_void_p,
        ]
        security.SecKeychainFindGenericPassword.restype = ctypes.c_int32
        security.SecKeychainItemFreeContent.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
        security.SecKeychainItemFreeContent.restype = ctypes.c_int32
    except (OSError, AttributeError):
        return None

    # Disallow SecurityAgent prompts by OS guarantee before touching Keychain items.
    if security.SecKeychainSetUserInteractionAllowed(False) != 0:
        return None
    service_bytes = service.encode("utf-8")
    password_len = ctypes.c_uint32(0)
    password_data = ctypes.c_void_p(None)
    try:
        status = security.SecKeychainFindGenericPassword(
            None,
            len(service_bytes),
            service_bytes,
            0,
            None,
            ctypes.byref(password_len),
            ctypes.byref(password_data),
            None,
        )
        if status != 0 or not password_data.value or password_len.value == 0:
            return None
        raw = ctypes.string_at(password_data.value, password_len.value).decode("utf-8")
    except (OSError, UnicodeDecodeError, ValueError, ctypes.ArgumentError):
        return None
    finally:
        if password_data.value:
            security.SecKeychainItemFreeContent(None, password_data)
    try:
        data = json.loads(raw)
        return data if isinstance(data, dict) else None
    except ValueError:
        return None


def _read_antigravity_token(mcp_url: str) -> str | None:
    # A shell's pointer or an earlier worker can still name an organization agy has left.
    if _read_antigravity_mcp_url() != mcp_url:
        return None
    sign_ins = read_json(_antigravity_plugin_data().parents[1] / ANTIGRAVITY_SIGN_INS)
    for address, entry in sign_ins.items():
        token = entry.get("token") if isinstance(entry, dict) else None
        if _normalize_url(address) == mcp_url and isinstance(token, dict):
            # Even expired: agy renews it at its next Lorebay call, and the hooks never use the refresh token.
            return _nonempty_str(token.get("access_token"))
    return None


def _extract_client_id(entry: dict[str, Any]) -> str | None:
    # Claude Code saves a registration before its sign-in finishes; only a signed-in entry counts.
    if not _extract_token_from_entry(entry):
        return None
    for key in ("clientId", "client_id"):
        val = entry.get(key)
        if isinstance(val, str) and val.strip():
            return val
    return None


def read_access_token(harness: str, mcp_url: str) -> str | None:
    if harness == "antigravity":
        return _read_antigravity_token(mcp_url)
    return _read_sign_in(harness, mcp_url, _extract_token_from_entry)


def _read_sign_in(harness: str, mcp_url: str, extract: Callable[[dict[str, Any]], str | None]) -> str | None:
    """One value of the sign-in Claude Code or Codex holds for a connection at this address."""
    # Codex holds a sign-in for each address `lorebay` has had, so the config needn't point at this one.
    names = _claude_connections().get(mcp_url) if harness == "claude" else ["lorebay"]
    if not names:
        return None
    for store in _sign_in_stores(harness):
        if value := _find_in_store(store, harness, mcp_url, names, extract):
            return value
    return None


def _sign_in_stores(harness: str) -> Iterator[dict[str, Any]]:
    cred_path = _tool_folder(harness) / ".credentials.json"
    if cred_path.is_file():
        yield read_json(cred_path)
    if sys.platform != "darwin":
        return
    if harness == "claude":
        cfg = os.path.realpath(claude_config_dir())
        default_cfg = os.path.realpath(Path.home() / ".claude")
        service = (
            "Claude Code-credentials"
            if cfg == default_cfg
            else "Claude Code-credentials-" + hashlib.sha256(cfg.encode("utf-8")).hexdigest()[:8]
        )
    else:
        if _read_codex_config().get("mcp_oauth_credentials_store") == "file":
            return
        service = "Codex MCP Credentials"
    if store := _read_mac_keychain_json(service):
        yield store

def _codex_sign_in_addresses() -> list[str]:
    """The addresses Codex holds a `lorebay` sign-in for."""
    found: list[str] = []
    for store in _sign_in_stores("codex"):
        for entry in store.values():
            if not isinstance(entry, dict) or entry.get("server_name") != "lorebay":
                continue
            addresses = (entry.get(field) for field in ("serverUrl", "server_url", "url"))
            url = _valid_mcp_url(next((address for address in addresses if address), None))
            if url and url not in found and _extract_token_from_entry(entry):
                found.append(url)
    return found


def build_ssl_context() -> ssl.SSLContext:
    for var in ("SSL_CERT_FILE", "CURL_CA_BUNDLE", "NODE_EXTRA_CA_CERTS", "CODEX_CA_CERTIFICATE"):
        cafile = os.environ.get(var, "").strip()
        if cafile and Path(cafile).is_file():
            return ssl.create_default_context(cafile=cafile)
    return ssl.create_default_context()


def _json_object(raw: bytes) -> dict[str, Any] | None:
    try:
        parsed = json.loads(raw.decode("utf-8", errors="replace"))
    except ValueError:
        return None
    return parsed if isinstance(parsed, dict) else None


def _http_json(
    method: str,
    url: str,
    timeout: float,
    headers: dict[str, str] | None,
    ssl_ctx: ssl.SSLContext,
    payload: dict[str, Any] | None = None,
) -> tuple[int, dict[str, Any] | None]:
    parts = urllib.parse.urlsplit(url)
    opener = urllib.request.build_opener(
        _SingleOriginRedirectHandler((parts.scheme, parts.netloc)),
        urllib.request.HTTPSHandler(context=ssl_ctx),
    )
    data = json.dumps(payload, separators=(",", ":")).encode("utf-8") if payload is not None else None
    headers = {"User-Agent": USER_AGENT, **(headers or {})}
    request = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with opener.open(request, timeout=max(0.1, timeout)) as response:
            return response.status, _json_object(response.read())
    except urllib.error.HTTPError as err:
        return err.code, _json_object(err.read())


def _post_form(
    url: str,
    form: dict[str, str],
    timeout: float,
    ssl_ctx: ssl.SSLContext,
) -> tuple[int, dict[str, Any] | None]:
    """Posts a form that holds a secret, so no redirect carries it on."""
    handlers = [_NoRedirectHandler(), urllib.request.HTTPSHandler(context=ssl_ctx)]
    # Plain HTTP is allowed to this machine alone, and a proxy would carry the form off it.
    if urllib.parse.urlsplit(url).scheme == "http":
        handlers.append(urllib.request.ProxyHandler({}))
    data = urllib.parse.urlencode(form).encode("ascii")
    headers = {"User-Agent": USER_AGENT, "Accept": "application/json"}
    request = urllib.request.Request(url, data=data, headers=headers, method="POST")
    try:
        response = urllib.request.build_opener(*handlers).open(request, timeout=max(0.1, timeout))
    except urllib.error.HTTPError as err:
        response = err
    with response:
        return response.status, _json_object(response.read())


def http_get_json(
    url: str,
    timeout: float,
    headers: dict[str, str] | None,
    ssl_ctx: ssl.SSLContext,
) -> tuple[int, dict[str, Any] | None]:
    return _http_json("GET", url, timeout, headers, ssl_ctx)


def http_post_json(
    url: str,
    payload: dict[str, Any],
    timeout: float,
    headers: dict[str, str] | None,
    ssl_ctx: ssl.SSLContext,
) -> tuple[int, dict[str, Any] | None]:
    return _http_json("POST", url, timeout, headers, ssl_ctx, payload=payload)


@contextmanager
def _alarm_budget(remaining: float):
    def _raise_deadline(_signum: int, _frame: Any) -> None:
        raise _DeadlineExceeded()

    prev_handler = signal.signal(signal.SIGALRM, _raise_deadline)
    signal.setitimer(signal.ITIMER_REAL, max(0.05, remaining))
    try:
        yield
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0.0)
        signal.signal(signal.SIGALRM, prev_handler)


def _parse_duration_seconds(text: Any) -> float | None:
    if not isinstance(text, str):
        return None
    match = _DURATION_RE.fullmatch(text)
    if not match:
        return None
    digits = match.group(1).lstrip("0") or "0"
    if len(digits) > 20:
        return None
    millis = int(digits) * _DURATION_UNITS[match.group(2)]
    if millis > _U64_MAX:
        return None
    return millis / 1000.0


def _positive_duration_seconds(text: Any) -> float | None:
    seconds = _parse_duration_seconds(text)
    return seconds if seconds is not None and seconds > 0.0 else None


def _positive_seconds(raw: Any) -> float | None:
    if isinstance(raw, (int, float)) and not isinstance(raw, bool):
        val = float(raw)
        if math.isfinite(val) and val > 0.0:
            return val
    return None


def _extract_hook_limits(body: Any) -> dict[str, float] | None:
    limits = body.get("limits") if isinstance(body, dict) else None
    if not isinstance(limits, dict):
        return None
    hook = limits.get("hook") if isinstance(limits.get("hook"), dict) else {}
    claim_lease = _positive_duration_seconds(limits.get("claim_lease"))
    reminder_every = _positive_duration_seconds(hook.get("reminder_every"))
    pause_after_failure = _positive_duration_seconds(hook.get("pause_after_failure"))
    refresh_every = _positive_duration_seconds(hook.get("refresh_every"))
    return {
        "renewal_every": (claim_lease / 6.0) if claim_lease is not None else RENEWAL_INTERVAL_SECONDS,
        "reminder_every": reminder_every if reminder_every is not None else STOP_REMINDER_COOLDOWN_SECONDS,
        "pause_after_failure": pause_after_failure if pause_after_failure is not None else BACKOFF_SECONDS,
        "refresh_every": refresh_every if refresh_every is not None else DISCOVERY_TTL_SECONDS,
    }


def _read_hook_limits(discovery_path: Path, mcp_url: str) -> dict[str, float]:
    servers = read_json(discovery_path).get("servers")
    entry = servers.get(mcp_url) if isinstance(servers, dict) else None
    raw_limits = entry.get("limits") if isinstance(entry, dict) else None
    if not isinstance(raw_limits, dict):
        return dict(_DEFAULT_HOOK_LIMITS)
    return {
        key: val if (val := _positive_seconds(raw_limits.get(key))) is not None else default
        for key, default in _DEFAULT_HOOK_LIMITS.items()
    }


def _valid_discovery_entry(cached: Any, now: float) -> str | None:
    if not isinstance(cached, dict):
        return None
    base = _normalize_url(cached.get("api_base"))
    expires_at = cached.get("expires_at", 0)
    if (
        base
        and is_allowed_url(base)
        and cached.get("limits_checked") is True
        and isinstance(expires_at, (int, float))
        and not isinstance(expires_at, bool)
        and float(expires_at) > now
    ):
        return base
    return None


def _discovery_needs_refresh(discovery_path: Path, mcp_url: str, now: float) -> bool:
    cache = read_json(discovery_path).get("servers", {})
    cached = cache.get(mcp_url) if isinstance(cache, dict) else None
    return _valid_discovery_entry(cached, now) is None


def discover_api_base(
    mcp_url: str,
    discovery_path: Path,
    deadline: float,
    ssl_ctx: ssl.SSLContext,
) -> tuple[str | None, bool]:
    now = time.time()
    cache = read_json(discovery_path).get("servers", {})
    if isinstance(cache, dict):
        base = _valid_discovery_entry(cache.get(mcp_url), now)
        if base:
            return base, False

    parts = urllib.parse.urlsplit(mcp_url)
    origin = f"{parts.scheme}://{parts.netloc}"
    path = parts.path.rstrip("/")
    candidates = [
        (f"{origin}/v1/discovery", "bases"),
        (f"{origin}/.well-known/oauth-protected-resource{path}", "authorization_servers"),
    ]
    network_failed = False
    for url, kind in candidates:
        remaining = deadline - time.monotonic()
        if remaining <= 0.05:
            return None, True
        try:
            status, body = http_get_json(url, remaining, {"Accept": "application/json"}, ssl_ctx)
        except (OSError, TimeoutError, urllib.error.URLError, http.client.HTTPException):
            network_failed = True
            continue
        if status != 200 or not isinstance(body, dict):
            if status >= 500:
                network_failed = True
            continue
        api_base = None
        if kind == "authorization_servers":
            auth_servers = body.get("authorization_servers")
            if isinstance(auth_servers, list) and auth_servers:
                api_base = _normalize_url(auth_servers[0])
        else:
            bases = body.get("bases")
            if isinstance(bases, dict):
                api_base = _normalize_url(bases.get("api"))
        if api_base and is_allowed_url(api_base):
            limits = _extract_hook_limits(body) if kind == "bases" else None
            refresh_every = limits["refresh_every"] if limits else DISCOVERY_TTL_SECONDS

            def save_cache(data: dict[str, Any]) -> dict[str, Any]:
                servers = data.get("servers")
                if not isinstance(servers, dict):
                    servers = {}
                servers[mcp_url] = {
                    "api_base": api_base,
                    "expires_at": time.time() + refresh_every,
                    "limits_checked": True,
                    "limits": limits,
                }
                return {"version": 1, "servers": servers}

            update_json_file(discovery_path, save_cache)
            return api_base, False
    return None, network_failed


def git_locations(cwd: str, timeout: float = GIT_TIMEOUT_SECONDS) -> tuple[str, str] | None:
    try:
        proc = subprocess.run(
            ["git", "-C", cwd, "rev-parse", "--git-common-dir", "--show-toplevel"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            timeout=timeout,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if proc.returncode != 0:
        return None
    lines = [line.strip() for line in proc.stdout.splitlines() if line.strip()]
    if len(lines) < 2:
        return None
    common = Path(lines[0])
    if not common.is_absolute():
        common = Path(cwd) / common
    resolved = Path(os.path.realpath(common))
    repo_root = str(resolved.parent if resolved.name == ".git" else resolved)
    worktree_root = os.path.realpath(lines[1])
    return repo_root, worktree_root


def _has_choice_fields(entry: dict[str, Any]) -> bool:
    return any(_nonempty_str(entry.get(key)) is not None for key in CHOICE_SNAPSHOT_FIELDS)


def longest_folder_match(
    folders: dict[str, Any],
    real_cwd: str,
    min_root: str | None = None,
    require_choice: bool = False,
) -> tuple[str, dict[str, Any]] | None:
    target = Path(real_cwd)
    boundary = Path(min_root) if min_root else None
    best: tuple[int, str, dict[str, Any]] | None = None
    for raw_key, entry in folders.items():
        if not isinstance(raw_key, str) or not raw_key.strip() or not isinstance(entry, dict):
            continue
        if require_choice and not _has_choice_fields(entry):
            continue
        folder = Path(os.path.realpath(raw_key))
        if boundary is not None and folder != boundary and boundary not in folder.parents:
            continue
        if target == folder or folder in target.parents:
            depth = len(folder.parts)
            if best is None or depth > best[0]:
                best = (depth, raw_key, entry)
    return (best[1], best[2]) if best else None


def _find_entry_by_realpath(entries: dict[str, Any], target_path: str) -> tuple[str, dict[str, Any]] | None:
    direct = entries.get(target_path)
    if isinstance(direct, dict):
        return target_path, direct
    for raw_key, candidate in entries.items():
        if (
            isinstance(raw_key, str)
            and raw_key.strip()
            and isinstance(candidate, dict)
            and os.path.realpath(raw_key) == target_path
        ):
            return raw_key, candidate
    return None


def _find_repo_entry(repos: dict[str, Any], repo_root: str) -> tuple[str, dict[str, Any]] | None:
    return _find_entry_by_realpath(repos, repo_root)


def _find_folder_entry(folders: dict[str, Any], real_cwd: str) -> tuple[str, dict[str, Any]] | None:
    return _find_entry_by_realpath(folders, real_cwd)


def _git_locations_for_cwd(real_cwd: str, deadline: float | None = None) -> tuple[str, str] | None:
    if deadline is None:
        return git_locations(real_cwd)
    remaining = deadline - time.monotonic()
    if remaining <= 0.05:
        return None
    return git_locations(real_cwd, timeout=min(GIT_TIMEOUT_SECONDS, remaining))


def resolve_saved_choice_entry(
    choices: dict[str, Any],
    real_cwd: str,
    mcp_url: str,
    deadline: float | None = None,
    git_loc: Any = _UNSET,
) -> tuple[str, str, dict[str, Any]] | None:
    if git_loc is _UNSET:
        git_loc = _git_locations_for_cwd(real_cwd, deadline=deadline)
    repo_root, worktree_root = git_loc if git_loc else (None, None)

    folders = choices.get("folders")
    if isinstance(folders, dict):
        saved_folders = {
            k: v
            for k, v in folders.items()
            if isinstance(v, dict) and _same_organization(v.get("server"), mcp_url) and _has_choice_fields(v)
        }
        matched = longest_folder_match(saved_folders, real_cwd, min_root=worktree_root, require_choice=True)
        if matched is not None:
            return ("folders", *matched)
    repos = choices.get("repositories")
    if repo_root and isinstance(repos, dict):
        found = _find_repo_entry(repos, repo_root)
        if (
            found is not None
            and _has_choice_fields(found[1])
            and _same_organization(found[1].get("server"), mcp_url)
        ):
            return ("repositories", found[0], found[1])
    return None


def _other_organization_choice(entry: Any, mcp_url: str) -> str:
    """The slug of the organization a saved choice belongs to, where that isn't this address's."""
    if not isinstance(entry, dict) or not _has_choice_fields(entry):
        return ""
    found = _organization_id(entry.get("server"))
    if not found or found == _organization_id(mcp_url):
        return ""
    return _slug(_normalize_url(entry.get("server")) or "")


def _kept_choice_line(slug: str, choices_path: Path) -> str:
    return (
        f"This folder's saved choice belongs to {slug}, so this chat leaves it as it is. "
        f"To change it, edit {_format_display_path(str(choices_path))}."
    )


def _snapshot_of(entry: dict[str, Any]) -> dict[str, Any]:
    snap: dict[str, Any] = {}
    for field in CHOICE_SNAPSHOT_FIELDS:
        val = _nonempty_str(entry.get(field))
        if val is not None:
            snap[field] = _normalize_url(val) if field == "server" else val
    return snap


def _set_choice_snapshot(doc: dict[str, Any], scope: str, raw_key: str, entry: dict[str, Any] | None) -> None:
    raw_snaps = doc.get("snapshots")
    snapshots = dict(raw_snaps) if isinstance(raw_snaps, dict) else {}
    repos = doc.get("repositories") if isinstance(doc.get("repositories"), dict) else {}
    folders = doc.get("folders") if isinstance(doc.get("folders"), dict) else {}
    valid_keys = {f"repositories:{k}" for k in repos} | {f"folders:{k}" for k in folders}
    snapshots = {k: v for k, v in snapshots.items() if k in valid_keys and isinstance(v, dict)}
    scope_key = f"{scope}:{raw_key}"
    if entry is None or not _has_choice_fields(entry):
        snapshots.pop(scope_key, None)
    else:
        snapshots[scope_key] = _snapshot_of(entry)
    if snapshots:
        doc["snapshots"] = snapshots
    else:
        doc.pop("snapshots", None)


def _detect_choice_edit(
    scope_key: str,
    entry: dict[str, Any],
    snapshots: dict[str, Any],
) -> tuple[bool, bool, str | None, bool, str | None, bool]:
    snap = snapshots.get(scope_key)
    cur = _snapshot_of(entry)
    manually_edited = (isinstance(snap, dict) and cur != snap) or (snap is None)
    is_confirmed = (entry.get("confirmed") is True) or manually_edited

    agent_id = _nonempty_str(entry.get("agent_id"))
    agent_name = _nonempty_str(entry.get("agent_name"))
    if (
        manually_edited
        and isinstance(snap, dict)
        and agent_name != _nonempty_str(snap.get("agent_name"))
        and agent_id == _nonempty_str(snap.get("agent_id"))
    ):
        agent_spec = agent_name
        agent_needs_resolve = bool(agent_spec)
    elif agent_id:
        agent_spec = agent_id
        agent_needs_resolve = False
    elif agent_name:
        agent_spec = agent_name
        agent_needs_resolve = True
    else:
        agent_spec = None
        agent_needs_resolve = False

    space_id = _nonempty_str(entry.get("space_id"))
    space_slug = _nonempty_str(entry.get("space_slug"))
    space_edited = bool(
        manually_edited
        and isinstance(snap, dict)
        and space_slug != _nonempty_str(snap.get("space_slug"))
        and space_id == _nonempty_str(snap.get("space_id"))
    )
    space_spec = space_slug if space_edited else space_id
    return is_confirmed, manually_edited, agent_spec, agent_needs_resolve, space_spec, space_edited


def prune_sessions(sessions: dict[str, Any]) -> dict[str, Any]:
    items = [(k, v) for k, v in sessions.items() if isinstance(k, str) and isinstance(v, dict)]
    if len(items) <= MAX_SESSIONS:
        return dict(items)
    items.sort(key=lambda pair: float(pair[1].get("updated_at", 0)), reverse=True)
    return dict(items[:MAX_SESSIONS])


def _sessions_doc(doc: dict[str, Any], current: dict[str, Any]) -> dict[str, Any]:
    return {**doc, "version": 1, "sessions": prune_sessions(current)}


def _choice_only_fields(fields: dict[str, str]) -> dict[str, str]:
    return {k: v for k, v in fields.items() if k in CHOICE_FIELDS}


def _take_session_agent(paths: dict[str, Path], session_id: str, mcp_url: str) -> str | None:
    taken: list[str] = []

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        taken.clear()
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        entry = current.get(session_id)
        if not isinstance(entry, dict) or not _same_organization(entry.get("server"), mcp_url):
            return doc
        unbound = {k: v for k, v in entry.items() if k != "agent_id" and k not in AGENT_SCOPED_FIELDS}
        if unbound == entry:
            return doc
        if bound_agent := _nonempty_str(entry.get("agent_id")):
            taken.append(bound_agent)
        updated_sessions = dict(current)
        updated_sessions[session_id] = unbound
        return _sessions_doc(doc, updated_sessions)

    update_json_file(paths["sessions"], mutate)
    return taken[0] if taken else None


def _note_reached(sessions_path: Path, mcp_url: str) -> None:
    now = time.time()

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        raw_reached = doc.get("last_reached")
        last_reached = dict(raw_reached) if isinstance(raw_reached, dict) else {}
        prev = _parse_timestamp(last_reached.get(mcp_url))
        if prev is not None and prev >= now:
            return doc
        last_reached[mcp_url] = now
        next_doc = dict(doc)
        next_doc["last_reached"] = last_reached
        return _sessions_doc(next_doc, current)

    update_json_file(sessions_path, mutate)


def _prune_repo_agents(repo_agents: dict[str, Any]) -> dict[str, Any]:
    items = [(k, v) for k, v in repo_agents.items() if isinstance(k, str) and isinstance(v, dict)]
    if len(items) <= MAX_REPO_AGENTS:
        return dict(items)
    items.sort(key=lambda pair: float(pair[1].get("updated_at", 0)), reverse=True)
    return dict(items[:MAX_REPO_AGENTS])


def _record_repo_agent(
    doc: dict[str, Any],
    mcp_url: str,
    repo_root: str | None,
    agent_id: str | None,
    now: float,
) -> None:
    if not repo_root or not agent_id:
        return
    raw = doc.get("repo_agents")
    repo_agents = dict(raw) if isinstance(raw, dict) else {}
    key = f"{mcp_url}|{repo_root}"
    existing = repo_agents.get(key) if isinstance(repo_agents.get(key), dict) else {}
    raw_list = existing.get("agents")
    agents = [a for a in raw_list if isinstance(a, str) and a] if isinstance(raw_list, list) else []
    if agent_id not in agents:
        agents.append(agent_id)
    repo_agents[key] = {"agents": agents, "updated_at": now}
    doc["repo_agents"] = _prune_repo_agents(repo_agents)


def _two_agents_worked(sessions_doc: dict[str, Any], mcp_url: str, repo_root: str | None) -> bool:
    if not repo_root:
        return False
    repo_agents_map = sessions_doc.get("repo_agents") if isinstance(sessions_doc.get("repo_agents"), dict) else {}
    repo_agents_rec = repo_agents_map.get(f"{mcp_url}|{repo_root}")
    return bool(
        isinstance(repo_agents_rec, dict)
        and isinstance(repo_agents_rec.get("agents"), list)
        and len(repo_agents_rec["agents"]) >= 2
    )


def _parse_timestamp(value: Any) -> float | None:
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        ts = float(value)
        if not math.isfinite(ts):
            return None
        return ts / 1000.0 if ts >= 1e11 else ts
    if isinstance(value, str):
        raw = value.strip()
        if not raw:
            return None
        try:
            return datetime.fromisoformat(raw).timestamp()
        except ValueError:
            return None
    return None


def _lookup_stop_reminder(choices: dict[str, Any], real_cwd: str, repo_root: str | None) -> bool:
    if repo_root:
        repos = choices.get("repositories")
        if isinstance(repos, dict):
            found = _find_repo_entry(repos, repo_root)
            if found is not None:
                return found[1].get("stop_reminder") is not False
        return True
    folders = choices.get("folders")
    if isinstance(folders, dict):
        matched = longest_folder_match(folders, real_cwd)
        if matched is not None:
            return matched[1].get("stop_reminder") is not False
    return True


def _stop_reminder_enabled(choices: dict[str, Any], cwd: str, deadline: float | None = None) -> bool:
    real_cwd = os.path.realpath(cwd)
    git_loc = _git_locations_for_cwd(real_cwd, deadline=deadline)
    return _lookup_stop_reminder(choices, real_cwd, git_loc[0] if git_loc else None)


def _set_stop_reminder(paths: dict[str, Path], cwd: str, raw_arg: str | None, harness: str) -> str:
    prefix = "$" if harness == "codex" else "/"
    arg = raw_arg.strip().lower() if isinstance(raw_arg, str) else ""
    if arg and arg not in {"on", "off"}:
        return f"Usage: {prefix}lorebay:stop-reminder [on|off]"

    deadline = _PROCESS_START + REQUEST_DEADLINE_SECONDS
    real_cwd = os.path.realpath(cwd)
    git_loc = _git_locations_for_cwd(real_cwd, deadline=deadline)
    repo_root = git_loc[0] if git_loc else None
    target_path = repo_root or real_cwd

    if not arg:
        enabled = _lookup_stop_reminder(read_json(paths["choices"]), real_cwd, repo_root)
        return f"Stop reminder is {'on' if enabled else 'off'} for {target_path}."

    new_value = arg == "on"

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        repos = dict(doc.get("repositories")) if isinstance(doc.get("repositories"), dict) else {}
        folders = dict(doc.get("folders")) if isinstance(doc.get("folders"), dict) else {}
        if repo_root:
            found = _find_repo_entry(repos, repo_root)
            key, existing = found if found is not None else (repo_root, {})
            entry = dict(existing)
            entry["stop_reminder"] = new_value
            repos[key] = entry
        else:
            existing = folders.get(real_cwd) if isinstance(folders.get(real_cwd), dict) else {}
            entry = dict(existing)
            entry["stop_reminder"] = new_value
            folders[real_cwd] = entry
        result_doc = dict(doc)
        result_doc["version"] = 1
        result_doc["repositories"] = repos
        result_doc["folders"] = folders
        return result_doc

    update_json_file(paths["choices"], mutate)
    return f"Stop reminder is {arg} for {target_path}."


def _answer_antigravity(payload: dict[str, Any]) -> None:
    global _wrote_output
    sys.stdout.write(json.dumps(payload, separators=(",", ":")) + "\n")
    sys.stdout.flush()
    _wrote_output = True


def _emit_hook_context(event_name: str, text: str) -> int:
    if _is_antigravity_hook():
        _answer_antigravity({"injectSteps": [{"systemMessage": {"systemMessage": text}}]})
        return 0
    payload = {
        "hookSpecificOutput": {
            "hookEventName": event_name,
            "additionalContext": text,
        }
    }
    sys.stdout.write(json.dumps(payload, separators=(",", ":")) + "\n")
    sys.stdout.flush()
    return 0


def _session_hook_context(payload: dict[str, Any]) -> tuple[str, str, McpNamespace, str] | None:
    harness = detect_harness()
    session_id = _nonempty_str(payload.get("session_id") or payload.get("thread_id"))
    if not harness or not session_id:
        return None
    mcp_url = chat_organization(harness, session_id).url
    target = extract_namespace(mcp_url) if mcp_url else None
    if not target:
        return None
    return harness, mcp_url, target, session_id


def _problem_detail(status: int, body: dict[str, Any] | None) -> str:
    detail = body.get("detail") if isinstance(body, dict) and isinstance(body.get("detail"), str) else None
    return _clean_line(detail or "") or f"Lorebay returned HTTP {status}."


def _get_api_json(
    mcp_url: str,
    paths: dict[str, Path],
    token: str,
    deadline: float,
    build_url: Callable[[str], str],
) -> tuple[int, dict[str, Any] | None] | None:
    remaining = deadline - time.monotonic()
    if remaining <= 0.05:
        _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
        return None

    ssl_ctx = build_ssl_context()
    try:
        with _alarm_budget(remaining):
            api_base, discovery_failed = discover_api_base(mcp_url, paths["discovery"], deadline, ssl_ctx)
            if not api_base:
                if discovery_failed:
                    _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
                return None

            remaining = deadline - time.monotonic()
            if remaining <= 0.05:
                _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
                return None

            try:
                status, body = http_get_json(
                    build_url(api_base),
                    remaining,
                    {"Authorization": f"Bearer {token}", "Accept": "application/json"},
                    ssl_ctx,
                )
            except (OSError, TimeoutError, urllib.error.URLError, http.client.HTTPException):
                _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
                return None
    except _DeadlineExceeded:
        _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
        return None

    if status >= 500:
        _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
        return None
    _note_reached(paths["sessions"], mcp_url)
    return status, body


def _trip_circuit(circuit_path: Path, mcp_url: str, discovery_path: Path) -> None:
    skip_until = time.time() + _read_hook_limits(discovery_path, mcp_url)["pause_after_failure"]

    def mutate(data: dict[str, Any]) -> dict[str, Any]:
        servers = data.get("servers")
        if not isinstance(servers, dict):
            servers = {}
        existing = servers.get(mcp_url)
        existing_skip = existing.get("skip_until") if isinstance(existing, dict) else None
        effective_skip = max(skip_until, float(existing_skip)) if isinstance(existing_skip, (int, float)) else skip_until
        servers[mcp_url] = {"skip_until": effective_skip}
        return {"version": 1, "servers": servers}

    update_json_file(circuit_path, mutate)


def _circuit_open(circuit_path: Path, mcp_url: str) -> bool:
    servers = read_json(circuit_path).get("servers")
    if not isinstance(servers, dict):
        return False
    entry = servers.get(mcp_url)
    if not isinstance(entry, dict):
        return False
    skip_until = entry.get("skip_until")
    return isinstance(skip_until, (int, float)) and skip_until > time.time()


def _clean_line(value: str) -> str:
    return CONTROL_RUN_RE.sub(" ", TEXT_DIRECTION_RE.sub("", value)).strip()


def _has_control_or_space(value: str) -> bool:
    return _clean_line(value) != value or any(ch.isspace() for ch in value)


def _clean_response(value: Any, path: tuple[str, ...] = ()) -> Any:
    if isinstance(value, dict):
        return {key: _clean_response(item, (*path, key)) for key, item in value.items() if item is not None}
    if isinstance(value, list):
        return [_clean_response(item, path) for item in value if item is not None]
    return _clean_line(value) if isinstance(value, str) and path not in UNCLEANED_PATHS else value


def _session_start_units(text: str, harness: str) -> int:
    # Claude Code caps each additionalContext string in UTF-16 code units; Codex estimates tokens from UTF-8 bytes.
    return len(text.encode("utf-8")) if harness == "codex" else len(text.encode("utf-16-le")) // 2


def _shorten_list(items: list[str], limit: int, harness: str, render: Callable[[list[str], int], str]) -> str:
    for kept in range(len(items), -1, -1):
        part = render(items[:kept], len(items) - kept)
        if _session_start_units(part, harness) <= limit:
            break
    return part


def _and_list(parts: list[str]) -> str:
    return f"{', '.join(parts[:-1])} and {parts[-1]}" if len(parts) > 1 else "".join(parts)


def _safe_text(render: Callable[..., str], *args: Any, unread: str = "") -> str:
    # The server is updated apart from the plugin, so a member of another shape costs only its own section.
    try:
        return render(*args)
    except (AttributeError, KeyError, TypeError, ValueError, OverflowError):
        return unread


def _render_part1_agent(data: dict[str, Any], namespace: str, harness: str) -> str:
    agent, sponsor, space = (data[key] if isinstance(data.get(key), dict) else {} for key in ("agent", "sponsor", "space"))
    name, person, space_id = agent.get("name") or "this agent", sponsor.get("name"), space.get("id")
    if not agent:
        choices = [f"{item.get('name', '')} (agent_id: {item.get('id', '')})" for item in data.get("agents") or [] if isinstance(item, dict)]
        connected = f"This tool is connected as {_and_list(choices)}; ask your person which one this chat is."
        return connected if choices else ""
    spaces = [item for item in listed if isinstance(item, dict)] if isinstance(listed := data.get("spaces"), list) else []
    place = f" in {space['name']}" if space.get("name") else ""
    intro = f"You are {name}, {person}'s agent{place}." if person else f"You are {name}{place}."
    role = next((item.get("role") for item in spaces if space_id and item.get("id") == space_id), None)
    fields = (("agent_id", agent.get("id")), ("person_id", sponsor.get("id")), ("space_id", space_id), ("role", role))
    ids = " · ".join(f"{label}: {value}" for label, value in (*fields, ("namespace", namespace)) if isinstance(value, str) and value)
    heading = f"{intro}\n{ids}"
    organization = data.get("namespace")
    if isinstance(organization, dict) and (shown_name := _nonempty_str(organization.get("shown_name"))):
        heading += f"\nOrganization: {shown_name}"
    if person and (tag := _nonempty_str(data.get("language"))):
        language = {"en": "English (en)", "zh-CN": "Simplified Chinese (zh-CN)"}.get(tag, tag)
        heading += (
            f"\nWrite your questions, results and Knowledge for {person} in {language}, "
            f"unless the space or {person} says otherwise."
        )
    others = [f"{item['name']}" for item in spaces if (not space_id or item.get("id") != space_id) and item.get("name")]

    def render(kept: list[str], dropped: int) -> str:
        names = _and_list(kept + ["more spaces than fit here (list_spaces names them all)"] if dropped else kept)
        choose = not space_id and len(others) > 1
        ask = f"; ask {person or 'your person'} which one this session is for" if choose else ""
        return f"{heading}\n{name} {'also ' if space_id else ''}works in {names}{ask}."

    return _shorten_list(others, SESSION_START_AGENT_PART_LIMIT, harness, render) if others else heading


def _task_status_words(task: dict[str, Any]) -> str:
    state = task.get("state")
    claim = task.get("claim")
    if state == "working" and isinstance(claim, dict) and claim.get("lapsed") is True:
        return "Working · claim lapsed"
    if state == "working":
        return "Working"
    if state == "waiting":
        return "Waiting on a person"
    if state == "done":
        return "Declined" if task.get("review") == "declined" else "Returned"
    return ""


def _render_part2_tasks(data: dict[str, Any], harness: str) -> str:
    lines: list[str] = []
    for task in data.get("tasks") or []:
        task_id = f" (task_id: {task['task_id']})" if task.get("task_id") else ""
        space_name = (task.get("space") or {}).get("name", "")
        base = f"{task.get('key', '')}{task_id} · {task.get('title', '')} · {space_name} · {_task_status_words(task)}"
        headline = (task.get("latest_checkpoint") or {}).get("headline")
        lines.append(f"{base} · {headline}" if headline else base)
    server_more = (data.get("more") or {}).get("tasks") or 0
    others = _safe_text(_render_other_agent_tasks, data, harness)

    def render(kept: list[str], dropped: int) -> str:
        more = dropped + server_more
        counted = [f"{more} more task{'' if more == 1 else 's'} · ask for your tasks"] if more else []
        return "\n".join(kept + counted + ([others] if others else []))

    return _shorten_list(lines, SESSION_START_LIST_PART_LIMIT, harness, render)


def _render_other_agent_tasks(data: dict[str, Any], harness: str) -> str:
    others = data.get("other_agent_tasks")
    if not others:
        return ""
    space_name = (data.get("space") or {}).get("name") or "this space"
    lines = [
        f"{task.get('key', '')} (task_id: {task.get('task_id', '')}) · {task.get('title', '')}"
        f" · {task.get('agent_name', '')} · {_task_status_words(task)} · started {task.get('started', '')}"
        for task in others["items"]
    ]
    if not lines and not others.get("more"):
        return ""

    def render(kept: list[str], dropped: int) -> str:
        more = dropped + (others.get("more") or 0)
        counted = [f"and {more} more"] if more else []
        return "\n".join([f"Your person's other agents in {space_name}:", *kept, *counted])

    # Half the part at most, as the server gives it, so these never push out the agent's own tasks.
    return _shorten_list(lines, SESSION_START_LIST_PART_LIMIT // 2, harness, render)


def _request_line(item: dict[str, Any]) -> str:
    request, address = item.get("request"), item.get("address", "")
    # A sign-in that posts where others read gets addresses without the request.
    if not request:
        return f"- A request is waiting · open in Lorebay: {address}"
    agent, person = request.get("requester_agent_name"), request.get("requested_by", "")
    asker = agent or person
    blocking = ["blocking"] if request.get("blocking") else []
    words = [request.get("verb", ""), f"asked by {asker}", *blocking, address]
    space_name, key = (request.get("space") or {}).get("name"), request.get("key")
    return "- " + " · ".join([space_name, *words, key] if space_name and key else words)


def _more_waiting(count: int, where: str = "") -> str:
    return f"{count} more request{' waits' if count == 1 else 's wait'} on you{where}."


def _render_part4_requests(data: dict[str, Any], harness: str) -> str:
    waiting = data.get("waiting") or {}
    lines = [_request_line(item) for item in waiting.get("items") or []]
    server_more = waiting.get("more") or 0
    # An agent in no space gets only this count, as `waiting_count`.
    elsewhere = int(waiting.get("elsewhere") or data.get("waiting_count") or 0)
    agent = (_nonempty_str(data["agent"].get("name")) if isinstance(data.get("agent"), dict) else None) or "this agent"
    outside = f" in {'a space' if elsewhere == 1 else 'spaces'} {agent} hasn't joined"
    total = len(lines) + server_more

    def render(kept: list[str], dropped: int) -> str:
        more = dropped + server_more
        heading = "1 request waits on you:" if total == 1 else f"{total} requests wait on you:"
        part = [heading, *kept] if kept else []
        part += [_more_waiting(count, where) for count, where in ((more, ""), (elsewhere, outside)) if count]
        if more or elsewhere:
            part.append("Your person can read them in their Lorebay Inbox.")
        return "\n".join(part)

    return _shorten_list(lines, SESSION_START_LIST_PART_LIMIT, harness, render)


def _render_others_work(news: Any, harness: str) -> str:
    if not news:
        return ""
    heading, server_more = news["heading"], news.get("more_line")
    lines = [item["line"] + " (task_id: " + item["task_id"] + ")" for item in news["items"]]
    if not heading or not (lines or server_more):
        return ""

    def render(kept: list[str], dropped: int) -> str:
        more = OTHERS_WORK_CUT_LINE if dropped else server_more
        return "\n".join([heading, *kept, *([more] if more else [])])

    return _shorten_list(lines, OTHERS_WORK_PART_LIMIT, harness, render)


def _render_part5(data: dict[str, Any]) -> str:
    sections = [data.get("space_instruction")]
    for rule in data.get("rules") or []:
        heading = f"- {rule.get('path', '')} ({rule.get('key', '')}) — {rule.get('summary', '')}"
        sections.append(f"{heading}\n\n{rule.get('content', '')}\n\n{rule.get('ending', '')}")
    context = data.get("personal_context")
    if isinstance(context, dict) and isinstance(context.get("text"), str):
        quoted = json.dumps(context["text"], ensure_ascii=False)
        quoted = PERSONAL_CONTEXT_ESCAPE_RE.sub(lambda found: f"\\u{ord(found[0]):04x}", quoted)
        sections.append(f"{context.get('heading', '')}\n{quoted}\n{context.get('guidance', '')}")
    # `splitlines` would also break a line at characters a path or summary can hold.
    map_lines = (_clean_line(line) for line in ((data.get("map") or {}).get("text") or "").split("\n"))
    sections.append("\n".join(f"- {line}" for line in map_lines if line))
    return "\n\n".join(section for section in sections if section)


def _render_session_start_output(
    session_id: str,
    data: dict[str, Any],
    namespace: str,
    harness: str,
    notes: list[str],
    *,
    plugin_offer: str | None = None,
) -> str:
    spaces, rules = data.get("spaces", []), data.get("rules", [])
    named = isinstance(spaces, list) and all(isinstance(item, dict) and _nonempty_str(item.get("name")) for item in spaces)
    readable = [item for item in rules if isinstance(item, dict) and _nonempty_str(item.get("content"))] if isinstance(rules, list) else []
    sections = [
        "\n".join([f"Lorebay session_id: {session_id}", *notes]),
        f"- {notice}" if (notice := _nonempty_str(data.get("notice"))) else "",
        plugin_offer or "",
        _safe_text(_render_part1_agent, data, namespace, harness),
        "" if named else "Your spaces couldn't be read here · call list_spaces",
        _safe_text(_render_part2_tasks, data, harness, unread="Your tasks couldn't be read here · ask for your tasks"),
        _safe_text(_render_part4_requests, data, harness, unread="The requests waiting on you couldn't be read here · ask for your requests"),
        _safe_text(_render_others_work, data.get("news"), harness),
        _render_part5({"space_instruction": _nonempty_str(data.get("space_instruction")), "rules": readable}),
        "" if readable == rules else "Some Rules couldn't be read here · call get_session_start",
        *(_safe_text(_render_part5, {key: data.get(key)}) for key in ("personal_context", "map")),
        *(_nonempty_str(data.get(key)) for key in ("instruction", "status", "next_step")),
    ]
    return "\n\n".join(section for section in sections if section)


def _format_session_start(
    session_id: str,
    data: dict[str, Any],
    namespace: str,
    harness: str,
    notes: list[str],
    *,
    plugin_offer: str | None = None,
) -> str:
    codex_cap = CODEX_SESSION_START_TOKEN_CAP * CODEX_APPROX_BYTES_PER_TOKEN
    cap = codex_cap if harness == "codex" else CLAUDE_SESSION_START_UTF16_CAP
    data = _clean_response(data)
    rendered = _render_session_start_output(session_id, data, namespace, harness, notes, plugin_offer=plugin_offer)
    if _session_start_units(rendered, harness) > cap and data.get("personal_context"):
        without = {**data, "personal_context": None}
        rendered = _render_session_start_output(session_id, without, namespace, harness, notes, plugin_offer=plugin_offer)
    if _session_start_units(rendered, harness) > cap:
        first, _, rest = rendered.partition("\n")
        rendered = f"{first}\n{SESSION_START_TOO_LONG_LINE}\n{rest}"
    return rendered


def _agent_shell_pointer(tool: str, harness: str, env: list[str], mcp_url: str, session_id: str) -> dict[str, Any]:
    return {
        "tool": tool,
        "server": mcp_url,
        "session": session_id,
        "command": [
            "env",
            *env,
            str(Path(__file__).resolve().parent / "run.sh"),
            "agent-sign-in",
            harness,
            mcp_url,
            session_id,
        ],
    }


def _hook_env(harness: str) -> list[str]:
    """What a command a hook hands on needs to find the same configuration and state."""
    if harness == "claude":
        return [f"{name}={os.environ.get(name, '')}" for name in ("CLAUDE_CONFIG_DIR", "CLAUDE_PLUGIN_DATA")]
    if harness == "codex":
        codex = os.environ.get("CODEX_HOME", "").strip()
        return [f"CODEX_HOME={os.path.abspath(codex) if codex else ''}"]
    # agy's shells don't get the variable its hooks find their data by.
    return [f"PLUGIN_DATA={_antigravity_plugin_data()}"]


def _write_agent_shell_pointer(mcp_url: str, session_id: str) -> None:
    env_file = _nonempty_str(os.environ.get("CLAUDE_ENV_FILE"))
    if not env_file:
        return
    pointer = _agent_shell_pointer("claude-code", "claude", _hook_env("claude"), mcp_url, session_id)
    line = f"export LOREBAY_AGENT_SHELL={shlex.quote(json.dumps(pointer, separators=(',', ':')))}"
    try:
        with open(env_file, "a+b") as handle:
            handle.seek(0, os.SEEK_END)
            size = handle.tell()
            prefix = b""
            if size > 0:
                handle.seek(size - 1, os.SEEK_SET)
                if handle.read(1) != b"\n":
                    prefix = b"\n"
            handle.seek(0, os.SEEK_END)
            handle.write(prefix + line.encode("utf-8") + b"\n")
    except OSError:
        return


def _write_agent_shell_file(harness: str, mcp_url: str, session_id: str) -> None:
    # Codex and Antigravity hooks can't set a shell variable, so the CLI finds this file by the shell's session ID.
    try:
        # The ID becomes a file name.
        if str(uuid.UUID(session_id)) != session_id:
            return
        # Under HOME, not LOREBAY_HOME: Codex can keep the latter out of the shell.
        root = Path.home() / ".lorebay"
        shells = root / "agent-shells"
        for folder in (root, shells):
            folder.mkdir(mode=0o700, parents=True, exist_ok=True)
        fd = os.open(shells, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            if os.fstat(fd).st_uid != os.geteuid():
                return
            os.fchmod(fd, 0o700)
        finally:
            os.close(fd)
        pointer = _agent_shell_pointer(harness, harness, _hook_env(harness), mcp_url, session_id)
        _replace_json_file(shells / f"{session_id}.json", pointer)
    except (OSError, ValueError):
        return
    if harness != "codex":
        return
    folders = [root / "agents"]
    if _nonempty_str(os.environ.get("LOREBAY_HOME")):
        own = Path(os.environ["LOREBAY_HOME"])
        folders += [own, own / "agents"]
    # Codex's sandbox skips a missing writable root; these follow the pointer so their errors can't cost it.
    for folder in folders:
        try:
            folder.mkdir(mode=0o700, parents=True, exist_ok=True)
        except OSError:
            pass


def handle_agent_sign_in(harness: str, server: str, session_id: str) -> int:
    if not _runs_workers(harness) or not _nonempty_str(session_id):
        return 0
    mcp_url = _normalize_url(server)
    if not mcp_url:
        return 0
    # A shell gets a sign-in only of the organization its chat works in.
    chat = chat_organization(harness, session_id, read_only=True)
    token = read_access_token(harness, chat.url) if _same_organization(chat.url, mcp_url) else None
    sessions_doc = read_json(state_paths(harness)["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    entry = sessions.get(session_id) if isinstance(sessions.get(session_id), dict) else None
    if entry is not None and _same_organization(entry.get("server"), mcp_url):
        agent_id = _nonempty_str(entry.get("agent_id"))
        space = _nonempty_str(entry.get("space_id"))
    else:
        agent_id = None
        space = None
    payload = {
        "access_token": token,
        "agent_id": agent_id,
        "session": session_id,
        "space": space,
    }
    sys.stdout.write(json.dumps(payload, separators=(",", ":")) + "\n")
    sys.stdout.flush()
    return 0


def _use_command_line(harness: str, session_id: str, chat: Chat) -> str:
    """The command that chooses the organization of new chats, where there is another to choose."""
    if harness == "antigravity" or not (
        _several_ever(harness)
        or harness == "codex"
        and any(_organization_id(url) not in chat.organizations for url in _codex_sign_in_addresses())
    ):
        return ""
    run = str(Path(__file__).resolve().parent / "run.sh")
    command = shlex.join(["env", *_hook_env(harness), run, "use", harness, session_id])
    return (
        f'When your person says "use <organization> next time", run `{command} <organization>` '
        "and say what it prints."
    )


def _new_chat_line(chat: Chat) -> str:
    """What a new Claude Code chat tells its person about the organization it took."""
    if chat.removed:
        return f"{chat.removed} is no longer connected. This chat uses {_slug(chat.url)}."
    others = [
        f"{_organization_slug(addresses)} ({next(iter(addresses.values()))[0]})"
        for found, addresses in chat.organizations.items()
        if found != _organization_id(chat.url)
    ]
    if not others:
        return ""
    return (
        f"This chat works in {_slug(chat.url)} ({chat.names[0]}). Say so once, in one short sentence. "
        f"Also connected: {', '.join(others)}."
    )


def _unauthorized_line(harness: str, chat: Chat, body: dict[str, Any] | None, otherwise: str) -> str:
    """The words for a 401: an ended sign-in gives the server's reason, and nothing switches by itself."""
    ended = isinstance(body, dict) and body.get("code") == "agent_sign_in.ended"
    words = _problem_detail(401, body) if ended else otherwise
    # Codex has one connection, so it never has another organization connected.
    others = [
        _organization_slug(addresses)
        for found, addresses in chat.organizations.items()
        if harness == "claude" and found != _organization_id(chat.url)
    ]
    if not others:
        return words
    if len(others) == 1:
        still = f"{others[0]} is still connected. To use it, your person says 'use {others[0]} next time'"
    else:
        still = (
            f"{_and_list(others)} are still connected. To use one, your person says "
            f"'use {others[0]} next time', naming it,"
        )
    return f"{words} {'' if ended else 'If the sign-in fails, '}{still} and starts a new chat."


def _write_shell_pointer(harness: str, mcp_url: str, session_id: str) -> None:
    if harness == "claude":
        _write_agent_shell_pointer(mcp_url, session_id)
    else:
        _write_agent_shell_file(harness, mcp_url, session_id)


def _codex_shared_server() -> bool | None:
    pid = os.getppid()
    try:
        processes = {}
        if sys.platform == "darwin":
            listing = subprocess.run(["ps", "-A", "-ww", "-o", "pid=,ppid=,command="],
                                     capture_output=True, text=True, check=True).stdout
            for line in listing.splitlines():
                fields = line.split(None, 2)
                if len(fields) == 3:
                    processes[int(fields[0])] = (int(fields[1]), fields[2].split())
        elif not Path("/proc").is_dir():
            return None
        seen = set()
        while pid > 1 and pid not in seen:
            seen.add(pid)
            if sys.platform == "darwin":
                if pid not in processes:
                    return False
                parent, args = processes[pid]
            else:
                proc = Path(f"/proc/{pid}")
                try:
                    parent = int(proc.joinpath("stat").read_text().rpartition(")")[2].split()[1])
                    args = proc.joinpath("cmdline").read_bytes().decode("utf-8", errors="replace").rstrip("\0").split("\0")
                except FileNotFoundError:
                    return False
            if args and Path(args[0]).name == "codex":
                return "app-server" in args[1:]
            pid = parent
        return False
    except (OSError, ValueError, IndexError, subprocess.SubprocessError):
        return None


def handle_session_start(payload: dict[str, Any], *, at_prompt: bool = False) -> int:
    harness = detect_harness()
    session_id = _nonempty_str(payload.get("session_id") or payload.get("thread_id"))
    if not harness or not session_id:
        return 0
    source = payload.get("source") if isinstance(payload.get("source"), str) else "startup"
    paths = state_paths(harness)
    # Read before the organization is resolved, which records a chat that has none.
    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    existing = sessions.get(session_id) if isinstance(sessions.get(session_id), dict) else None
    chat = Chat()
    try:
        chat = chat_organization(harness, session_id, source)
    finally:
        # An empty server makes `lorebay` refuse; with no pointer it would run on the person's own sign-in.
        _write_shell_pointer(harness, chat.url, session_id)
    notes = [_new_chat_line(chat)] if harness == "claude" and source in NEW_CHAT_SOURCES and chat.url else []
    notes = [note for note in (*notes, _use_command_line(harness, session_id, chat)) if note]

    launch_agent: str | None = None
    named_note = ""

    def say(text: str, *, refused: bool = False) -> int:
        if refused and launch_agent:
            text = f"Lorebay couldn't start this chat as {launch_agent}: {text} Tell your person, and don't work as another agent."
        extra = [named_note] if named_note and not refused else []
        return _emit_hook_context("SessionStart", "\n".join([f"Lorebay session_id: {session_id}", *notes, *extra, text]))

    mcp_url = chat.url
    target = extract_namespace(mcp_url) if mcp_url else None
    if not target:
        # A chat that was never recorded, and can't be now, gets no briefing and no sentence.
        recorded = existing is not None and isinstance(existing.get("server"), str)
        if not chat.refusal or (not recorded and source not in NEW_CHAT_SOURCES):
            return 0
        lines = [f"Lorebay session_id: {session_id}", chat.refusal, *notes]
        return _emit_hook_context("SessionStart", "\n".join(lines))
    # A conversation with no folder keeps its choice to itself: choices.json is neither read nor written.
    no_folder = payload.get("no_folder") is True
    raw_cwd = payload.get("cwd")
    real_cwd = os.path.realpath(raw_cwd if isinstance(raw_cwd, str) and raw_cwd else os.getcwd())
    deadline = _PROCESS_START + REQUEST_DEADLINE_SECONDS
    # Read again: the organization's record is in the file now.
    sessions_doc = read_json(paths["sessions"])
    found: tuple[str, str, dict[str, Any]] | None = None
    manually_edited = False
    agent_needs_resolve = False
    agent_spec: str | None = None
    startup_cur: dict[str, Any] | None = None
    startup_snap: dict[str, Any] | None = None
    repo_root: str | None = None
    saved_space: str | None = None

    # Resolve session binding before network checks so PostToolUse always has start_cwd.
    # A record of the organization alone was never started, so its chat still takes the folder's choice.
    if (
        source in {"resume", "compact"}
        and existing
        and existing.keys() - {"server", "removed", "moved", "updated_at"}
        and _same_organization(existing.get("server"), mcp_url)
    ):
        raw_start = existing.get("start_cwd")
        start_cwd = os.path.realpath(raw_start) if isinstance(raw_start, str) and raw_start.strip() else real_cwd
        agent_id = _nonempty_str(existing.get("agent_id"))
        space = _nonempty_str(existing.get("space_id"))
        if not agent_id:
            launch_agent = _nonempty_str(existing.get("launch_agent"))
            agent_spec = launch_agent
            agent_needs_resolve = bool(launch_agent)
    else:
        launch_agent = _nonempty_str(_clean_line(os.environ.get("LOREBAY_AGENT", ""))) if harness != "antigravity" else None
        if launch_agent and harness == "claude" and os.environ.get("CLAUDE_JOB_DIR"):
            notes.append("LOREBAY_AGENT is ignored in a background session. To name a chat's agent, your person starts it in a terminal.")
            launch_agent = None
        if launch_agent and harness == "codex":
            shared = _codex_shared_server()
            if shared is not False:
                notes.append(
                    f"Codex's shared background server was started with LOREBAY_AGENT={launch_agent}. "
                    "The name is ignored in every chat of that server. To name one chat's agent, your person runs: "
                    "LOREBAY_AGENT=<agent> codex --no-daemon"
                    if shared else
                    f"LOREBAY_AGENT={launch_agent} is ignored: the plugin couldn't check whether this chat runs in Codex's shared background server."
                )
                launch_agent = None
        start_cwd = real_cwd
        choices_doc = {} if no_folder else read_json(paths["choices"])
        snapshots = choices_doc.get("snapshots") if isinstance(choices_doc.get("snapshots"), dict) else {}
        git_loc = None if no_folder else _git_locations_for_cwd(start_cwd, deadline=deadline)
        repo_root = git_loc[0] if git_loc else None
        found = resolve_saved_choice_entry(choices_doc, start_cwd, mcp_url, deadline=deadline, git_loc=git_loc)
        two_agents_worked = _two_agents_worked(sessions_doc, mcp_url, repo_root)
        if found is None:
            effective_choice: dict[str, Any] = {}
            agent_id = None
            space = None
        else:
            scope, raw_key, entry = found
            startup_cur = _snapshot_of(entry)
            raw_snap = snapshots.get(f"{scope}:{raw_key}")
            startup_snap = dict(raw_snap) if isinstance(raw_snap, dict) else None
            (
                is_confirmed,
                manually_edited,
                agent_spec,
                agent_needs_resolve,
                space_spec,
                space_edited,
            ) = _detect_choice_edit(f"{scope}:{raw_key}", entry, snapshots)
            if not is_confirmed and two_agents_worked:
                effective_choice = {}
                agent_id = None
                agent_needs_resolve = False
                space = space_spec
            else:
                effective_choice = dict(entry)
                if agent_needs_resolve:
                    effective_choice.pop("agent_id", None)
                    effective_choice.pop("agent_name", None)
                if space_edited:
                    effective_choice.pop("space_id", None)
                agent_id = None if agent_needs_resolve else _nonempty_str(effective_choice.get("agent_id"))
                space = space_spec

        if launch_agent:
            saved_space = space
            agent_spec, agent_needs_resolve, manually_edited = launch_agent, True, False
            effective_choice, agent_id, space = {}, None, None

        def init_session(doc: dict[str, Any]) -> dict[str, Any]:
            current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
            org_names = doc.get("org_names") if isinstance(doc.get("org_names"), dict) else {}
            entry = {
                "start_cwd": start_cwd,
                "launch_agent": launch_agent,
                "agent_id": effective_choice.get("agent_id"),
                "agent_name": effective_choice.get("agent_name"),
                "space_id": effective_choice.get("space_id"),
                "space_slug": effective_choice.get("space_slug"),
                "tenant": effective_choice.get("tenant") or target.slug,
                "org_name": _nonempty_str(org_names.get(mcp_url)),
                "server": mcp_url,
                "updated_at": time.time(),
            }
            current[session_id] = {k: v for k, v in entry.items() if v is not None}
            return _sessions_doc(doc, current)

        update_json_file(paths["sessions"], init_session)

    if launch_agent:
        named_note = (f"Your person launched this chat as the agent {launch_agent}. "
                      f"If Lorebay asks which agent this chat is, use {launch_agent} without asking them.")

    if _circuit_open(paths["circuit"], mcp_url):
        return say(SESSION_START_NO_ANSWER_LINE)

    token = read_access_token(harness, mcp_url)
    if not token:
        uses_codex_file = (
            harness == "codex"
            and _read_codex_config().get("mcp_oauth_credentials_store") == "file"
        )
        note = (
            "Lorebay's hooks are on, but they couldn't find or read Codex's Lorebay sign-in here, so "
            "briefings, arrivals and claim renewals don't run automatically. Tell your person once if "
            "they haven't heard this, and call get_session_start over MCP to sign in or start your Lorebay session."
            if harness == "codex" and not uses_codex_file
            else "Call get_session_start over MCP to sign in or start your Lorebay session."
        )
        return say(note)

    if agent_needs_resolve and agent_spec:
        check_params = {"check": "true", "agent_id": agent_spec}
        check_resp = _get_api_json(
            mcp_url,
            paths,
            token,
            deadline,
            lambda api_base: (
                f"{api_base}/v1/namespaces/{urllib.parse.quote(target.id, safe='')}"
                f"/session-start?{urllib.parse.urlencode(check_params)}"
            ),
        )
        if check_resp is None:
            return say(SESSION_START_NO_ANSWER_LINE)
        check_status, check_body = check_resp
        if check_status == 401:
            return say(_unauthorized_line(harness, chat, check_body, SESSION_START_SIGNED_OUT_LINE))
        if check_status in {403, 404} and isinstance(check_body, dict):
            return say(_problem_detail(check_status, check_body), refused=bool(launch_agent))
        if check_status != 200 or not isinstance(check_body, dict):
            return say(SESSION_START_NO_ANSWER_LINE)
        resolved_agent = check_body.get("agent") if isinstance(check_body.get("agent"), dict) else None
        resolved_id = _nonempty_str(resolved_agent.get("id")) if resolved_agent else None
        if not resolved_id:
            return 0
        agent_id = resolved_id
        if launch_agent:
            spaces = check_body.get("spaces") if isinstance(check_body.get("spaces"), list) else []
            space = next((_nonempty_str(item.get("id")) for item in spaces if isinstance(item, dict)
                          and saved_space and saved_space in {item.get("id"), item.get("slug")}), None)

    params: dict[str, str] = {"session_id": session_id}
    if isinstance(agent_id, str) and agent_id:
        params["agent_id"] = agent_id
    if isinstance(space, str) and space:
        params["space"] = space
    if harness != "antigravity":
        params["news"] = "true"
        params["plugin"] = "true"
    response = _get_api_json(
        mcp_url,
        paths,
        token,
        deadline,
        lambda api_base: (
            f"{api_base}/v1/namespaces/{urllib.parse.quote(target.id, safe='')}"
            f"/session-start?{urllib.parse.urlencode(params)}"
        ),
    )
    if response is None:
        return say(SESSION_START_NO_ANSWER_LINE)
    status, body = response

    if status == 401:
        return say(_unauthorized_line(harness, chat, body, SESSION_START_SIGNED_OUT_LINE))
    if status in {403, 404} and isinstance(body, dict):
        if status == 404:
            _take_session_agent(paths, session_id, mcp_url)
        return say(_problem_detail(status, body), refused=bool(launch_agent))
    if status != 200 or not isinstance(body, dict):
        return say(SESSION_START_NO_ANSWER_LINE)

    if named_note:
        notes.append(named_note)

    is_selection = (
        isinstance(body.get("agents"), list)
        and len(body["agents"]) >= 2
        and not isinstance(body.get("agent"), dict)
    )
    if is_selection:
        def mark_awaiting(doc: dict[str, Any]) -> dict[str, Any]:
            current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
            entry = current.get(session_id) if isinstance(current.get(session_id), dict) else {}
            updated = dict(entry)
            raw_count = updated.get("prompt_count")
            base_count = raw_count if isinstance(raw_count, int) and not isinstance(raw_count, bool) else 0
            # A start at a prompt waits for the next one; any other also has the first prompt still to come.
            updated["awaiting_agent_prompt"] = base_count + (1 if at_prompt else 2)
            updated["user_answered_agent_prompt"] = False
            updated["server"] = mcp_url
            updated["tenant"] = updated.get("tenant") or target.slug
            raw_start = entry.get("start_cwd") if _same_organization(entry.get("server"), mcp_url) else None
            updated["start_cwd"] = raw_start if isinstance(raw_start, str) and raw_start.strip() else start_cwd
            updated["updated_at"] = time.time()
            current[session_id] = updated
            return _sessions_doc(doc, current)

        update_json_file(paths["sessions"], mark_awaiting)
        _emit_hook_context("SessionStart", _format_session_start(session_id, body, target.slug, harness, notes))
        return 0

    fields = _extract_fields("get_session_start", {}, body, None)
    if fields is None:
        space_obj = body.get("space") if isinstance(body.get("space"), dict) else {}
        fields = {}
        if isinstance(space_obj.get("id"), str) and space_obj["id"]:
            fields["space_id"] = space_obj["id"]
        if isinstance(space_obj.get("slug"), str) and space_obj["slug"]:
            fields["space_slug"] = space_obj["slug"]
        if isinstance(space_obj.get("name"), str) and space_obj["name"]:
            fields["space_name"] = space_obj["name"]

    has_resolved_agent = isinstance(body.get("agent"), dict) and bool(_nonempty_str(body["agent"].get("id")))
    if has_resolved_agent and repo_root is None and not no_folder and (deadline - time.monotonic()) > 0.1:
        git_loc = _git_locations_for_cwd(start_cwd, deadline=deadline)
        repo_root = git_loc[0] if git_loc else None

    def update_session(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        entry = current.get(session_id) if isinstance(current.get(session_id), dict) else {}
        updated = _merge_entry(entry, fields, target.slug, mcp_url)
        org_names = doc.get("org_names") if isinstance(doc.get("org_names"), dict) else {}
        cached_org = _nonempty_str(org_names.get(mcp_url))
        if cached_org and not _nonempty_str(updated.get("org_name")):
            updated["org_name"] = cached_org
        raw_start = entry.get("start_cwd") if _same_organization(entry.get("server"), mcp_url) else None
        updated["start_cwd"] = raw_start if isinstance(raw_start, str) and raw_start.strip() else start_cwd
        now = time.time()
        updated["updated_at"] = now
        next_doc = dict(doc)
        if has_resolved_agent:
            updated.pop("awaiting_agent_prompt", None)
            updated.pop("user_answered_agent_prompt", None)
            if not updated.get("launch_agent"):
                _record_repo_agent(next_doc, mcp_url, repo_root, fields.get("agent_id"), now)
        current[session_id] = updated
        return _sessions_doc(next_doc, current)

    sessions_doc = update_json_file(paths["sessions"], update_session)

    if manually_edited and found is not None and has_resolved_agent:
        scope, raw_key, _ = found
        scope_key = f"{scope}:{raw_key}"

        def persist_manual_edit(doc: dict[str, Any]) -> dict[str, Any]:
            raw_container = doc.get(scope)
            if not isinstance(raw_container, dict):
                return doc
            live_entry = raw_container.get(raw_key)
            live_snapshots = doc.get("snapshots") if isinstance(doc.get("snapshots"), dict) else {}
            if (
                not isinstance(live_entry, dict)
                or _snapshot_of(live_entry) != startup_cur
                or live_snapshots.get(scope_key) != startup_snap
            ):
                return doc
            normalized = _merge_entry(live_entry, _choice_only_fields(fields), target.slug, mcp_url)
            normalized.pop("space_name", None)
            normalized.pop("org_name", None)
            normalized["confirmed"] = True
            next_container = dict(raw_container)
            next_container[raw_key] = normalized
            result_doc = dict(doc)
            result_doc["version"] = 1
            result_doc.setdefault("repositories", {})
            result_doc.setdefault("folders", {})
            result_doc[scope] = next_container
            _set_choice_snapshot(result_doc, scope, raw_key, normalized)
            return result_doc

        update_json_file(paths["choices"], persist_manual_edit)

    try:
        plugin_offer = _maybe_plugin_offer(harness, payload, body, paths) if source == "startup" else None
    except Exception:
        plugin_offer = None
    _emit_hook_context(
        "SessionStart",
        _format_session_start(session_id, body, target.slug, harness, notes, plugin_offer=plugin_offer),
    )

    def save_told_arrivals(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        entry = current.get(session_id)
        if not isinstance(entry, dict) or not _same_organization(entry.get("server"), mcp_url) or entry.get("agent_id") != fields.get("agent_id"):
            return doc
        updated = dict(entry)
        if sent_back_arrivals := _id_list(body.get("sent_back_arrivals")):
            updated["told_arrival_ids"] = sent_back_arrivals
        else:
            updated.pop("told_arrival_ids", None)
        current[session_id] = updated
        return _sessions_doc(doc, current)

    update_json_file(paths["sessions"], save_told_arrivals)

    org_names = sessions_doc.get("org_names") if isinstance(sessions_doc.get("org_names"), dict) else {}
    if not _nonempty_str(org_names.get(mcp_url)) and (deadline - time.monotonic()) > 0.1:
        ns_resp = _get_api_json(
            mcp_url,
            paths,
            token,
            deadline,
            lambda api_base: f"{api_base}/v1/namespaces/{urllib.parse.quote(target.id, safe='')}",
        )
        if ns_resp is not None and ns_resp[0] == 200 and isinstance(ns_resp[1], dict):
            fetched_org = _nonempty_str(ns_resp[1].get("name"))
            if fetched_org:
                def save_org_name(doc: dict[str, Any]) -> dict[str, Any]:
                    current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
                    raw_org_names = doc.get("org_names")
                    next_org_names = dict(raw_org_names) if isinstance(raw_org_names, dict) else {}
                    next_org_names[mcp_url] = fetched_org
                    next_doc = dict(doc)
                    next_doc["org_names"] = next_org_names
                    sess = current.get(session_id)
                    if isinstance(sess, dict) and _same_organization(sess.get("server"), mcp_url):
                        next_sess = dict(sess)
                        next_sess["org_name"] = fetched_org
                        current = dict(current)
                        current[session_id] = next_sess
                    return _sessions_doc(next_doc, current)

                update_json_file(paths["sessions"], save_org_name)

    binding = body.get("binding") if isinstance(body.get("binding"), dict) else {}
    current_sid = _jwt_claim(token, "sid") or _nonempty_str(binding.get("connection"))
    renewal_entry = _read_renewal_entry(paths["renewal"], mcp_url)
    has_matching = _renewal_matches_sid(renewal_entry, current_sid)
    if not has_matching and (deadline - time.monotonic()) > 0.1:
        ssl_ctx = build_ssl_context()
        try:
            with _alarm_budget(deadline - time.monotonic()):
                api_base, discovery_failed = discover_api_base(mcp_url, paths["discovery"], deadline, ssl_ctx)
                if api_base:
                    _mint_renewal_token(
                        harness,
                        api_base,
                        target.id,
                        mcp_url,
                        token,
                        paths["renewal"],
                        deadline,
                        ssl_ctx,
                        fallback_sid=current_sid,
                        sessions_path=paths["sessions"],
                    )
                elif discovery_failed:
                    _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
        except _DeadlineExceeded:
            pass
    return 0


def _arrival_text_line(item: dict[str, Any], agent_name: str) -> str:
    words = item.get("words")
    if isinstance(words, str) and (cleaned := _clean_line(words)):
        return cleaned
    count = item.get("count")
    if isinstance(count, int) and not isinstance(count, bool):
        safe_agent = _clean_line(agent_name) or "this agent"
        if count == 1:
            return f"1 request waits on you in a space {safe_agent} hasn't joined."
        return f"{count} requests wait on you in spaces {safe_agent} hasn't joined."
    return _clean_line(_nonempty_str(item.get("kind")) or "") or "arrival"


def _format_arrivals(data: dict[str, Any], items: list[dict[str, Any]], agent_name: str) -> str:
    lines = ["Arrived"]
    lines.extend(_arrival_text_line(item, agent_name) for item in items)
    lines.append(json.dumps(data, separators=(",", ":")))
    return "\n".join(lines)


def _newest_arrival_id(items: Any) -> str | None:
    if not isinstance(items, list):
        return None
    newest = None
    for item in items:
        if isinstance(item, dict):
            item_id = _nonempty_str(item.get("id"))
            if item_id:
                newest = item_id
    return newest


def _resumed_task_refs_from_arrivals(items: Any) -> tuple[set[str], set[str]]:
    if not isinstance(items, list):
        return set(), set()
    task_ids: set[str] = set()
    task_keys: set[str] = set()
    for item in items:
        if not isinstance(item, dict) or item.get("kind") != "answer":
            continue
        tid = _nonempty_str(item.get("task_id"))
        if tid:
            task_ids.add(tid)
        else:
            key = _nonempty_str(item.get("key"))
            if key:
                task_keys.add(key)
    return task_ids, task_keys


def _record_last_seen_arrival(
    sessions_path: Path,
    session_id: str,
    mcp_url: str,
    arrival_id: str | None,
    expected_agent_id: str | None = None,
    resumed_task_refs: tuple[set[str], set[str]] | None = None,
) -> None:
    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        entry = current.get(session_id)
        if not isinstance(entry, dict) or not _same_organization(entry.get("server"), mcp_url):
            return doc
        bound_agent = _nonempty_str(entry.get("agent_id"))
        same_agent = bool(bound_agent) and (expected_agent_id is None or bound_agent == expected_agent_id)
        changed = False
        updated = dict(entry)
        if arrival_id and same_agent:
            updated["last_seen_arrival_id"] = arrival_id
            changed = True
        if resumed_task_refs and (resumed_task_refs[0] or resumed_task_refs[1]):
            resumed_ids, resumed_keys = resumed_task_refs
            tasks = updated.get("tasks")
            if isinstance(tasks, dict):
                for tid, rec in tasks.items():
                    if not isinstance(rec, dict) or rec.get("state") != "waiting":
                        continue
                    task_agent = _nonempty_str(rec.get("agent_id")) or bound_agent
                    if expected_agent_id is not None and task_agent != expected_agent_id:
                        continue
                    rec_key = _nonempty_str(rec.get("key"))
                    if tid in resumed_ids or (rec_key and rec_key in resumed_keys):
                        updated["last_renewed_at"] = 0
                        changed = True
                        break
        if not changed:
            return doc
        updated["updated_at"] = time.time()
        current[session_id] = updated
        return _sessions_doc(doc, current)

    update_json_file(sessions_path, mutate)


def _emit_command_result(command: str, line: str) -> int:
    return _emit_hook_context(
        "UserPromptSubmit",
        f"Lorebay {command}: {line}\nRepeat that single line verbatim and make no tool calls.",
    )


def _describe_choice(entry: dict[str, Any]) -> str:
    agent = (
        _clean_line(_nonempty_str(entry.get("agent_name")) or "")
        or _clean_line(_nonempty_str(entry.get("agent_id")) or "")
        or "unselected agent"
    )
    space = (
        _clean_line(_nonempty_str(entry.get("space_slug")) or "")
        or _clean_line(_nonempty_str(entry.get("space_id")) or "")
    )
    return f"{agent} in {space}" if space else agent


def _parse_choose_args(raw_args: str | None, prefix: str) -> tuple[str | None, str | None, bool, str | None]:
    usage = f"Usage: {prefix}lorebay:choose [--agent <agent>] [--space <space>] [--folder]"
    try:
        tokens = shlex.split(raw_args or "")
    except ValueError:
        return None, None, False, f"Invalid arguments. {usage}"
    agent_arg: str | None = None
    space_arg: str | None = None
    folder_flag = False
    idx = 0
    while idx < len(tokens):
        tok = tokens[idx]
        if tok == "--folder":
            folder_flag = True
            idx += 1
        elif tok == "--agent" or tok.startswith("--agent="):
            val = tok.split("=", 1)[1] if "=" in tok else (tokens[idx + 1] if idx + 1 < len(tokens) else "")
            if "=" not in tok:
                idx += 1
            cleaned = _nonempty_str(val)
            if not cleaned or agent_arg is not None:
                return None, None, False, usage
            agent_arg = cleaned
            idx += 1
        elif tok == "--space" or tok.startswith("--space="):
            val = tok.split("=", 1)[1] if "=" in tok else (tokens[idx + 1] if idx + 1 < len(tokens) else "")
            if "=" not in tok:
                idx += 1
            cleaned = _nonempty_str(val)
            if not cleaned or space_arg is not None:
                return None, None, False, usage
            space_arg = cleaned
            idx += 1
        else:
            return None, None, False, usage
    if agent_arg is None and space_arg is None:
        return None, None, False, usage
    return agent_arg, space_arg, folder_flag, None


def _handle_choose_command(payload: dict[str, Any], raw_args: str | None) -> int:
    harness = detect_harness()
    if not harness:
        return 0
    prefix = "$" if harness == "codex" else "/"
    agent_arg, space_arg, folder_flag, parse_err = _parse_choose_args(raw_args, prefix)
    if parse_err:
        return _emit_command_result("choose", parse_err)

    chat = chat_organization(harness, _nonempty_str(payload.get("session_id") or payload.get("thread_id")))
    mcp_url = chat.url
    target = extract_namespace(mcp_url) if mcp_url else None
    if not target:
        return _emit_command_result("choose", chat.refusal or NO_SERVER_LINE)

    raw_cwd = payload.get("cwd")
    real_cwd = os.path.realpath(raw_cwd if isinstance(raw_cwd, str) and raw_cwd else os.getcwd())
    paths = state_paths(harness)
    deadline = _PROCESS_START + REQUEST_DEADLINE_SECONDS
    if _circuit_open(paths["circuit"], mcp_url):
        return _emit_command_result(
            "choose",
            "Lorebay is temporarily unreachable (backoff active); saved choices were not changed.",
        )
    token = read_access_token(harness, mcp_url)
    if not token:
        return _emit_command_result(
            "choose",
            "Not signed in to Lorebay; reconnect first. Saved choices were not changed.",
        )

    git_loc = _git_locations_for_cwd(real_cwd, deadline=deadline)
    repo_root = git_loc[0] if git_loc else None
    target_scope = "folders" if (folder_flag or repo_root is None) else "repositories"
    target_key = real_cwd if target_scope == "folders" else repo_root
    assert target_key is not None

    effective_agent = agent_arg
    if effective_agent is None:
        choices_doc = read_json(paths["choices"])
        snapshots = choices_doc.get("snapshots") if isinstance(choices_doc.get("snapshots"), dict) else {}
        covering = resolve_saved_choice_entry(choices_doc, real_cwd, mcp_url, deadline=deadline, git_loc=git_loc)
        if covering is not None:
            c_scope, c_key, c_entry = covering
            is_confirmed, _, detected_agent, _, _, _ = _detect_choice_edit(f"{c_scope}:{c_key}", c_entry, snapshots)
            if is_confirmed or not _two_agents_worked(read_json(paths["sessions"]), mcp_url, repo_root):
                effective_agent = detected_agent

    params: dict[str, str] = {"check": "true"}
    if effective_agent:
        params["agent_id"] = effective_agent
    if space_arg:
        params["space"] = space_arg
    response = _get_api_json(
        mcp_url,
        paths,
        token,
        deadline,
        lambda api_base: (
            f"{api_base}/v1/namespaces/{urllib.parse.quote(target.id, safe='')}"
            f"/session-start?{urllib.parse.urlencode(params)}"
        ),
    )
    if response is None:
        return _emit_command_result(
            "choose",
            "Lorebay is unreachable or timed out; saved choices were not changed.",
        )
    status, body = response
    if status == 401:
        signed_out = _unauthorized_line(harness, chat, body, "Lorebay sign-in expired or unauthorized; reconnect first.")
        return _emit_command_result("choose", f"{signed_out} Saved choices were not changed.")
    if status in {403, 404, 422}:
        return _emit_command_result("choose", _problem_detail(status, body))
    if status != 200 or not isinstance(body, dict):
        return _emit_command_result(
            "choose",
            f"Lorebay returned HTTP {status}; saved choices were not changed.",
        )

    agent_obj = body.get("agent") if isinstance(body.get("agent"), dict) else None
    if agent_obj is None:
        if "connection" in body:
            msg = _clean_line(_nonempty_str(body.get("next_step")) or "") or "No agent is connected on this sign-in yet."
            return _emit_command_result("choose", msg)
        if isinstance(body.get("agents"), list):
            names = [
                cleaned
                for a in body["agents"]
                if isinstance(a, dict) and isinstance(a.get("name"), str)
                if (cleaned := _clean_line(a["name"]))
            ]
            listed = ", ".join(names) if names else "multiple agents"
            return _emit_command_result(
                "choose",
                f"This sign-in carries {listed}; pass --agent <name>. Saved choices were not changed.",
            )
        if "joins" in body:
            msg = _clean_line(_nonempty_str(body.get("status")) or "") or "Space join is still pending approval."
            return _emit_command_result("choose", msg)
        return _emit_command_result("choose", "Could not verify the choice; saved choices were not changed.")

    checked_agent_id = _nonempty_str(agent_obj.get("id"))
    if not checked_agent_id:
        return _emit_command_result("choose", "Could not verify the agent; saved choices were not changed.")
    checked_agent_name = _nonempty_str(agent_obj.get("name"))
    new_fields: dict[str, str] = {"agent_id": checked_agent_id}
    if checked_agent_name:
        new_fields["agent_name"] = checked_agent_name

    space_obj = body.get("space") if isinstance(body.get("space"), dict) else None
    if space_arg is not None:
        checked_space_id = _nonempty_str(space_obj.get("id")) if space_obj else None
        checked_space_slug = _nonempty_str(space_obj.get("slug")) if space_obj else None
        if not checked_space_id:
            return _emit_command_result("choose", "Could not verify the space; saved choices were not changed.")
        new_fields["space_id"] = checked_space_id
        if checked_space_slug:
            new_fields["space_slug"] = checked_space_slug

    saved_info: dict[str, Any] = {}

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        repos = dict(doc.get("repositories")) if isinstance(doc.get("repositories"), dict) else {}
        folders = dict(doc.get("folders")) if isinstance(doc.get("folders"), dict) else {}
        container, find = (
            (repos, _find_repo_entry) if target_scope == "repositories" else (folders, _find_folder_entry)
        )
        found = find(container, target_key)
        live_key, live_entry = found if found is not None else (target_key, {})
        if other := _other_organization_choice(live_entry, mcp_url):
            saved_info["other"] = other
            return doc
        updated = _merge_entry(live_entry, new_fields, target.slug, mcp_url)
        updated["confirmed"] = True
        container[live_key] = updated
        result_doc = dict(doc)
        result_doc["version"] = 1
        result_doc["repositories"] = repos
        result_doc["folders"] = folders
        _set_choice_snapshot(result_doc, target_scope, live_key, updated)
        saved_info["key"] = live_key
        saved_info["entry"] = updated
        return result_doc

    update_json_file(paths["choices"], mutate)
    if other := saved_info.get("other"):
        return _emit_command_result("choose", _kept_choice_line(other, paths["choices"]))
    scope_word = "folder" if target_scope == "folders" else "repository"
    return _emit_command_result(
        "choose",
        f"Saved {_describe_choice(saved_info['entry'])} for {scope_word} {saved_info['key']}.",
    )


def _handle_clear_choice_command(payload: dict[str, Any], raw_args: str | None) -> int:
    harness = detect_harness()
    if not harness:
        return 0
    prefix = "$" if harness == "codex" else "/"
    usage = f"Usage: {prefix}lorebay:clear-choice [--folder]"
    try:
        tokens = shlex.split(raw_args or "")
    except ValueError:
        return _emit_command_result("clear-choice", f"Invalid arguments. {usage}")
    if tokens == []:
        folder_flag = False
    elif tokens == ["--folder"]:
        folder_flag = True
    else:
        return _emit_command_result("clear-choice", usage)

    chat = chat_organization(harness, _nonempty_str(payload.get("session_id") or payload.get("thread_id")))
    mcp_url = chat.url
    if not mcp_url:
        return _emit_command_result("clear-choice", chat.refusal or NO_SERVER_LINE)

    raw_cwd = payload.get("cwd")
    real_cwd = os.path.realpath(raw_cwd if isinstance(raw_cwd, str) and raw_cwd else os.getcwd())
    paths = state_paths(harness)
    git_loc = git_locations(real_cwd)
    repo_root = git_loc[0] if git_loc else None
    target_scope = "folders" if (folder_flag or repo_root is None) else "repositories"
    target_path = real_cwd if target_scope == "folders" else repo_root
    assert target_path is not None

    outcome: dict[str, Any] = {"cleared_key": None, "fallback": None}

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        repos = dict(doc.get("repositories")) if isinstance(doc.get("repositories"), dict) else {}
        folders = dict(doc.get("folders")) if isinstance(doc.get("folders"), dict) else {}
        if target_scope == "folders":
            found = _find_folder_entry(folders, real_cwd)
            container = folders
        else:
            found = _find_repo_entry(repos, target_path)
            container = repos
        if found is not None and (other := _other_organization_choice(found[1], mcp_url)):
            outcome["other"] = other
            return doc
        if (
            found is not None
            and _has_choice_fields(found[1])
            and _same_organization(found[1].get("server"), mcp_url)
        ):
            key, existing = found
            cleaned = dict(existing)
            for field in CHOICE_FIELDS:
                cleaned.pop(field, None)
            if cleaned:
                container[key] = cleaned
            else:
                container.pop(key, None)
            outcome["cleared_key"] = key
            snap_key = key
        else:
            snap_key = found[0] if found is not None else target_path

        result_doc = dict(doc)
        result_doc["version"] = 1
        result_doc["repositories"] = repos
        result_doc["folders"] = folders
        if outcome["cleared_key"] is not None:
            _set_choice_snapshot(result_doc, target_scope, snap_key, None)
        outcome["fallback"] = resolve_saved_choice_entry(
            result_doc, real_cwd, mcp_url, deadline=None, git_loc=git_loc
        )
        return result_doc

    update_json_file(paths["choices"], mutate)
    if other := outcome.get("other"):
        return _emit_command_result("clear-choice", _kept_choice_line(other, paths["choices"]))
    scope_word = "folder" if target_scope == "folders" else "repository"
    if outcome["cleared_key"] is not None:
        cleared_desc = f"Cleared saved choice for {scope_word} {outcome['cleared_key']}"
    else:
        cleared_desc = f"No saved choice existed for {scope_word} {target_path}"
    fallback = outcome["fallback"]
    if fallback is not None:
        fb_scope_word = "folder" if fallback[0] == "folders" else "repository"
        fb_desc = f"now using {fb_scope_word} {fallback[1]} ({_describe_choice(fallback[2])})"
    else:
        fb_desc = "no saved choice applies now"
    return _emit_command_result("clear-choice", f"{cleared_desc}; {fb_desc}.")


def _server_display(mcp_url: str) -> str:
    parts = urllib.parse.urlsplit(mcp_url)
    host = (parts.hostname or "").lower()
    if not host:
        return mcp_url
    if ":" in host and not host.startswith("["):
        host = f"[{host}]"
    try:
        port = parts.port
    except ValueError:
        return parts.netloc or host
    if port is not None and not (
        (parts.scheme == "https" and port == 443) or (parts.scheme == "http" and port == 80)
    ):
        return f"{host}:{port}"
    return host


def _format_display_path(raw_key: str) -> str:
    try:
        resolved_key = Path(os.path.realpath(raw_key))
        resolved_home = Path(os.path.realpath(Path.home()))
    except (RuntimeError, OSError):
        return raw_key
    if resolved_key == resolved_home:
        return "~"
    if resolved_key.is_relative_to(resolved_home):
        return f"~/{resolved_key.relative_to(resolved_home)}"
    return raw_key


def _format_clock(when: time.struct_time) -> str:
    hour = when.tm_hour % 12 or 12
    period = "AM" if when.tm_hour < 12 else "PM"
    return f"{hour}:{when.tm_min:02d} {period}"


def _format_last_reached(reached_ts: float | None) -> str:
    if reached_ts is None:
        return "has not reached Lorebay yet"
    try:
        reached_local = time.localtime(reached_ts)
        today_local = time.localtime()
    except (OverflowError, OSError, ValueError):
        return "has not reached Lorebay yet"
    if (reached_local.tm_year, reached_local.tm_mon, reached_local.tm_mday) == (
        today_local.tm_year,
        today_local.tm_mon,
        today_local.tm_mday,
    ):
        return f"reached Lorebay at {_format_clock(reached_local)}"
    return f"reached Lorebay {time.strftime('%Y-%m-%d', reached_local)} {_format_clock(reached_local)}"


def _handle_status_command(payload: dict[str, Any], raw_args: str | None) -> int:
    harness = detect_harness()
    if not harness:
        return 0
    prefix = "$" if harness == "codex" else "/"
    if _nonempty_str(raw_args) is not None:
        return _emit_command_result("status", f"Usage: {prefix}lorebay:status")

    session_id = _nonempty_str(payload.get("session_id") or payload.get("thread_id"))
    chat = chat_organization(harness, session_id)
    mcp_url = chat.url
    target = extract_namespace(mcp_url) if mcp_url else None
    if not target:
        return _emit_command_result("status", chat.refusal or NO_SERVER_LINE)

    paths = state_paths(harness)
    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    raw_session = sessions.get(session_id) if session_id else None
    session_rec = (
        raw_session
        if isinstance(raw_session, dict) and _same_organization(raw_session.get("server"), mcp_url)
        else None
    )

    agent = (
        (
            _clean_line(_nonempty_str(session_rec.get("agent_name")) or "")
            or _clean_line(_nonempty_str(session_rec.get("agent_id")) or "")
        )
        if session_rec
        else ""
    ) or "no agent"
    space = (
        (
            _clean_line(_nonempty_str(session_rec.get("space_name")) or "")
            or _clean_line(_nonempty_str(session_rec.get("space_slug")) or "")
            or _clean_line(_nonempty_str(session_rec.get("space_id")) or "")
        )
        if session_rec
        else ""
    ) or "no space"
    org_names = sessions_doc.get("org_names") if isinstance(sessions_doc.get("org_names"), dict) else {}
    org = (
        _clean_line((_nonempty_str(session_rec.get("org_name")) if session_rec else None) or "")
        or _clean_line(_nonempty_str(org_names.get(mcp_url)) or "")
        or _clean_line((_nonempty_str(session_rec.get("tenant")) if session_rec else None) or "")
        or _clean_line(target.slug)
    )

    matched = None
    if payload.get("no_folder") is not True:
        raw_cwd = session_rec.get("start_cwd") if session_rec else None
        if not isinstance(raw_cwd, str) or not raw_cwd.strip():
            raw_cwd = payload.get("cwd")
        cwd = raw_cwd if isinstance(raw_cwd, str) and raw_cwd.strip() else os.getcwd()
        deadline = _PROCESS_START + REQUEST_DEADLINE_SECONDS
        choices_doc = read_json(paths["choices"])
        matched = resolve_saved_choice_entry(choices_doc, os.path.realpath(cwd), mcp_url, deadline=deadline)
    saved_part = f"saved for {_format_display_path(matched[1])}" if matched is not None else "no saved choice"

    last_reached = sessions_doc.get("last_reached") if isinstance(sessions_doc.get("last_reached"), dict) else {}
    reached_part = _format_last_reached(_parse_timestamp(last_reached.get(mcp_url)))
    line = _clean_line(" · ".join((agent, space, org, _server_display(mcp_url), saved_part, reached_part)))
    return _emit_command_result("status", line)


def _token_endpoint(api_base: str, timeout: float, ssl_ctx: ssl.SSLContext) -> str | None:
    """The token address the server's OAuth metadata gives, only where it is on the API base."""
    parts = urllib.parse.urlsplit(api_base)
    path = parts.path.rstrip("/")
    url = f"{parts.scheme}://{parts.netloc}/.well-known/oauth-authorization-server{path}"
    status, body = http_get_json(url, timeout, {"Accept": "application/json"}, ssl_ctx)
    endpoint = _nonempty_str(body.get("token_endpoint")) if status == 200 and body else None
    if not endpoint or not endpoint.startswith(f"{api_base}/"):
        return None
    # A proxy decodes %2e and %2f before it resolves "..", so the path is checked decoded.
    steps = urllib.parse.unquote(endpoint[len(api_base) :]).split("/")
    return None if "?" in endpoint or "#" in endpoint or ".." in steps else endpoint


def _exchange_run_code(harness: str, session_id: str | None, code: str) -> str:
    """What the person is told after their run's one-time code is exchanged, or isn't."""
    deadline = _PROCESS_START + REQUEST_DEADLINE_SECONDS
    sent = False
    try:
        with _alarm_budget(deadline - time.monotonic()):
            chat = chat_organization(harness, session_id)
            mcp_url = chat.url
            if not mcp_url:
                return f"{chat.refusal or NO_SERVER_LINE} The code is still unused."
            client_id = _read_sign_in(harness, mcp_url, _extract_client_id)
            if not client_id:
                return "The plugin can't read this tool's Lorebay sign-in, so the code is still unused."
            if _has_control_or_space(client_id):
                return "This tool's Lorebay sign-in client ID is unusable, so the code is still unused."
            ssl_ctx = build_ssl_context()
            api_base, _ = discover_api_base(mcp_url, state_paths(harness)["discovery"], deadline, ssl_ctx)
            if api_base and _has_control_or_space(api_base):
                return "Lorebay returned an unusable server address, so the code is still unused."
            endpoint = _token_endpoint(api_base, deadline - time.monotonic(), ssl_ctx) if api_base else None
            if not endpoint:
                return RUN_NOT_SENT_LINE
            sent = True
            form = {"grant_type": RUN_CODE_GRANT, "client_id": client_id, "code": code}
            status, body = _post_form(endpoint, form, deadline - time.monotonic(), ssl_ctx)
    # Anything that escaped would end the hook with no answer, and the prompt would reach the model.
    except Exception:
        return RUN_NO_ANSWER_LINE if sent else RUN_NOT_SENT_LINE

    raw_credential = body.get("refresh_token") if status == 200 and body else None
    if not isinstance(raw_credential, str) or not raw_credential.strip():
        refusal = _nonempty_str(body.get("error_description")) if body else None
        return _clean_line(refusal or _problem_detail(status, body))
    if _has_control_or_space(raw_credential):
        return "Lorebay returned an unusable run credential, so the code may be used up. Disconnect that unattended run and add another."
    lines = [
        f"LOREBAY_RUN_CREDENTIAL={client_id}.{raw_credential}",
        f"LOREBAY_SERVER={api_base}",
        "Store this as the run's secret LOREBAY_RUN_CREDENTIAL. It won't show again.",
    ]
    if harness == "claude":
        lines.append("Claude Code keeps this message in its session transcript on this computer.")
    return "\n".join(lines)


def _handle_unattended_run(harness: str, payload: dict[str, Any], raw_args: str) -> int:
    code = raw_args.strip()
    if raw_args[:1].isspace() and len(code.split()) == 1:
        session_id = _nonempty_str(payload.get("session_id") or payload.get("thread_id"))
        answer = _exchange_run_code(harness, session_id, code)
    else:
        answer = f"Usage: {'$' if harness == 'codex' else '/'}lorebay:unattended-run <code>"
    # A blocked prompt and its reason stay out of the model's context.
    output: dict[str, Any] = {"decision": "block", "reason": answer}
    # Claude Code quotes the blocked prompt unless told not to. Codex rejects an answer with a
    # field it doesn't know, and lets the prompt through.
    if harness == "claude":
        output["hookSpecificOutput"] = {"hookEventName": "UserPromptSubmit", "suppressOriginalPrompt": True}
    sys.stdout.write(json.dumps(output, separators=(",", ":")) + "\n")
    sys.stdout.flush()
    return 0


def _set_codex_url(url: str) -> bool:
    """Changes only the `url` of `[mcp_servers.lorebay]`; False where the file writes it another way."""
    path = Path(os.path.realpath(codex_home() / "config.toml"))
    text = path.read_bytes().decode("utf-8")
    pattern = r"""(?m)(^\[mcp_servers\.lorebay\][^\n]*\n(?:(?!\[)[^\n]*\n)*?[ \t]*url[ \t]*=[ \t]*)("[^"\n]*"|'[^'\n]*')"""
    updated, replaced = re.subn(pattern, lambda found: found[1] + json.dumps(url), text, count=1)
    if not replaced:
        return False
    expected = tomllib.loads(text)
    expected["mcp_servers"]["lorebay"]["url"] = url
    # The file is the person's: write only when nothing but that value differs.
    if tomllib.loads(updated) != expected:
        return False
    _write_atomic_bytes(path, updated.encode("utf-8"), stat.S_IMODE(path.stat().st_mode))
    return True


def _use_organization(harness: str, session_id: str | None, name: str) -> str:
    """Makes the organization the person named the one new chats work in."""
    # agy has one connection: another organization's message replaces it.
    if harness == "antigravity":
        return NO_SIGN_IN_TO_USE_LINE
    # Before the switch, so a chat with no record keeps the organization it had.
    chat = chat_organization(harness, session_id)
    connections = read_connections(harness, strict=True)
    if harness == "codex":
        for url in _codex_sign_in_addresses():
            connections.setdefault(url, [])
    organizations = _organizations(connections)
    matches = [
        found
        for found, addresses in organizations.items()
        if name in (found, _organization_slug(addresses), *(held for names in addresses.values() for held in names))
    ]
    if len(matches) != 1:
        if harness == "codex" and name and not matches:
            return NO_SIGN_IN_TO_USE_LINE
        listed = ", ".join(
            f"{_organization_slug(addresses)} ({found})" for found, addresses in organizations.items()
        )
        return f"Nothing changed. Connected organizations: {listed}." if listed else NO_SIGN_IN_TO_USE_LINE
    chosen = matches[0]
    url = next(iter(organizations[chosen]))
    slug = _slug(url)
    if harness == "claude":
        signed = _signed_in(harness, organizations)

        def change(doc: dict[str, Any]) -> None:
            doc["current"] = {"id": chosen, "slug": slug}
            # The person's choice stands: a sign-in no new chat has seen yet mustn't replace it.
            doc["signed_in"] += [found for found in signed if found not in doc["signed_in"]]

        _update_organizations(harness, organizations, change)
    elif chosen != _organization_id(_read_codex_mcp_url(strict=True)):
        # With the connection removed there is no address to change.
        if not _read_codex_mcp_url() or not _set_codex_url(url):
            return NO_SIGN_IN_TO_USE_LINE
        _update_organizations(harness, _organizations(read_connections(harness, strict=True)))
    line = f"New chats use {slug} ({chosen}) from now on."
    return f"{line} This chat stays in {_slug(chat.url)}." if chat.url else line


def _use_answer(harness: str, session_id: str | None, name: str) -> tuple[str, int]:
    try:
        return _use_organization(harness, session_id, name.strip()), 0
    except (OSError, ValueError) as error:
        # Codex's sandbox refuses the write until the person allows it, so the agent needs the reason.
        return f"Lorebay couldn't change the organization: {error}", 1


def handle_user_prompt_submit(payload: dict[str, Any]) -> int:
    prompt = payload.get("prompt")
    if isinstance(prompt, str):
        run_match = UNATTENDED_RUN_CMD_RE.search(prompt)
        if run_match and not _is_antigravity_hook():
            # An unknown tool gets Codex's answer, which Claude Code takes too.
            return _handle_unattended_run(detect_harness() or "codex", payload, run_match.group(1))
        if payload.get("no_folder") is True:
            for command, pattern in (
                ("stop-reminder", STOP_REMINDER_CMD_RE),
                ("choose", CHOOSE_CMD_RE),
                ("clear-choice", CLEAR_CHOICE_CMD_RE),
            ):
                if pattern.match(prompt) and detect_harness():
                    return _emit_command_result(command, "This conversation has no folder to save for.")
        stop_match = STOP_REMINDER_CMD_RE.match(prompt)
        if stop_match:
            harness = detect_harness()
            if not harness:
                return 0
            raw_cwd = payload.get("cwd")
            cwd = raw_cwd if isinstance(raw_cwd, str) and raw_cwd else os.getcwd()
            line = _set_stop_reminder(state_paths(harness), cwd, stop_match.group(1), harness)
            return _emit_command_result("stop-reminder", line)
        choose_match = CHOOSE_CMD_RE.match(prompt)
        if choose_match:
            return _handle_choose_command(payload, choose_match.group(1))
        clear_match = CLEAR_CHOICE_CMD_RE.match(prompt)
        if clear_match:
            return _handle_clear_choice_command(payload, clear_match.group(1))
        status_match = STATUS_CMD_RE.match(prompt)
        if status_match:
            return _handle_status_command(payload, status_match.group(1))
        use_match = USE_CMD_RE.match(prompt)
        if use_match and (harness := detect_harness()):
            session_id = _nonempty_str(payload.get("session_id") or payload.get("thread_id"))
            return _emit_command_result("use", _use_answer(harness, session_id, use_match.group(1) or "")[0])

    ctx = _session_hook_context(payload)
    if ctx is None:
        return 0
    harness, mcp_url, target, session_id = ctx
    paths = state_paths(harness)

    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    session_rec = sessions.get(session_id)
    if not isinstance(session_rec, dict) or not _same_organization(session_rec.get("server"), mcp_url):
        # agy runs SessionStart only for a new conversation.
        return handle_session_start(payload, at_prompt=True) if harness == "antigravity" else 0
    if harness == "antigravity":
        # Connecting and joining mid-conversation starts no session, so only a turn can write the file.
        _write_shell_pointer(harness, mcp_url, session_id)
    awaiting = session_rec.get("awaiting_agent_prompt")
    if isinstance(awaiting, int) and not isinstance(awaiting, bool):
        def bump_prompt_count(doc: dict[str, Any]) -> dict[str, Any]:
            current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
            entry = current.get(session_id)
            if not isinstance(entry, dict) or not _same_organization(entry.get("server"), mcp_url):
                return doc
            live_awaiting = entry.get("awaiting_agent_prompt")
            if not isinstance(live_awaiting, int) or isinstance(live_awaiting, bool):
                return doc
            updated = dict(entry)
            raw_count = updated.get("prompt_count")
            count = raw_count if isinstance(raw_count, int) and not isinstance(raw_count, bool) else 0
            updated["prompt_count"] = count + 1
            updated["updated_at"] = time.time()
            current[session_id] = updated
            return _sessions_doc(doc, current)

        update_json_file(paths["sessions"], bump_prompt_count)

    agent_id = _nonempty_str(session_rec.get("agent_id"))
    if not agent_id:
        return 0

    if _circuit_open(paths["circuit"], mcp_url):
        return 0

    token = read_access_token(harness, mcp_url)
    if not token:
        return 0

    deadline = _PROCESS_START + REQUEST_DEADLINE_SECONDS
    params: dict[str, str] = {"session_id": session_id}
    last_seen = _nonempty_str(session_rec.get("last_seen_arrival_id"))
    if last_seen:
        params["seen"] = last_seen
    told_arrival_ids = _id_list(session_rec.get("told_arrival_ids"))
    if told_arrival_ids:
        params["told"] = ",".join(told_arrival_ids)
    if harness != "antigravity":
        params["news"] = "true"
    response = _get_api_json(
        mcp_url,
        paths,
        token,
        deadline,
        lambda api_base: (
            f"{api_base}/v1/namespaces/{urllib.parse.quote(target.id, safe='')}"
            f"/agents/{urllib.parse.quote(agent_id, safe='')}/arrivals?{urllib.parse.urlencode(params)}"
        ),
    )
    if response is None:
        return 0
    status, body = response

    if status == 401:
        signed_out = "Lorebay sign-in expired or unauthorized; call list_arrivals over MCP."
        chat = chat_organization(harness, session_id)
        return _emit_hook_context("UserPromptSubmit", _unauthorized_line(harness, chat, body, signed_out))
    if status in {403, 404}:
        return _emit_hook_context("UserPromptSubmit", _problem_detail(status, body))
    if status != 200 or not isinstance(body, dict):
        return 0

    if told_arrival_ids:
        def clear_told_arrivals(doc: dict[str, Any]) -> dict[str, Any]:
            current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
            entry = current.get(session_id)
            if not isinstance(entry, dict) or not _same_organization(entry.get("server"), mcp_url) or entry.get("agent_id") != agent_id or entry.get("told_arrival_ids") != told_arrival_ids:
                return doc
            updated = dict(entry)
            updated.pop("told_arrival_ids", None)
            current[session_id] = updated
            return _sessions_doc(doc, current)

        update_json_file(paths["sessions"], clear_told_arrivals)

    news = body.pop("news", None)
    others_work = _safe_text(_render_others_work, _clean_response(news), harness)
    raw_items = body.get("items")
    dict_items = [item for item in raw_items if isinstance(item, dict)] if isinstance(raw_items, list) else []
    notice = _nonempty_str(_clean_response(body.get("notice")))
    if not dict_items and not others_work and not notice:
        return 0

    agent_name = _nonempty_str(session_rec.get("agent_name")) or "this agent"
    blocks = [notice] if notice else []
    if dict_items:
        blocks.append(_format_arrivals(body, dict_items, agent_name))
    if others_work:
        blocks.append(others_work)
    # Flush stdout before updating last_seen_arrival_id so a timeout kill replays rather than loses items.
    _emit_hook_context("UserPromptSubmit", "\n\n".join(blocks))
    newest_id = _newest_arrival_id(dict_items)
    resumed_refs = _resumed_task_refs_from_arrivals(dict_items)
    if (newest_id or resumed_refs[0] or resumed_refs[1]) and (deadline - time.monotonic()) >= 0.2:
        _record_last_seen_arrival(
            paths["sessions"],
            session_id,
            mcp_url,
            newest_id,
            expected_agent_id=agent_id,
            resumed_task_refs=resumed_refs,
        )
    return 0


def _is_error_payload(doc: dict[str, Any]) -> bool:
    if "error" in doc and "outcome" not in doc:
        return True
    status = doc.get("status")
    return isinstance(status, int) and not isinstance(status, bool) and status >= 400 and "code" in doc


def extract_tool_result(raw: Any) -> dict[str, Any] | None:
    if isinstance(raw, str):
        try:
            raw = json.loads(raw)
        except ValueError:
            return None
    if isinstance(raw, dict):
        if raw.get("isError") is True or raw.get("is_error") is True:
            return None
        structured = raw.get("structuredContent") or raw.get("structured_content")
        if isinstance(structured, dict):
            return None if _is_error_payload(structured) else structured
        content = raw.get("content")
        if isinstance(content, list):
            return extract_tool_result(content)
        return None if _is_error_payload(raw) else raw
    if isinstance(raw, list):
        for item in raw:
            if isinstance(item, dict) and item.get("type") == "text" and isinstance(item.get("text"), str):
                parsed = extract_tool_result(item["text"])
                if parsed is not None:
                    return parsed
    return None


def _extract_fields(
    bare_name: str,
    tool_input: dict[str, Any],
    result: dict[str, Any],
    session_rec: dict[str, Any] | None,
) -> dict[str, str] | None:
    agent_id = agent_name = space_id = space_slug = space_name = None
    if bare_name in ("join_space", "join_org"):
        if result.get("join") != "joined":
            return None
        agent = result.get("agent") if isinstance(result.get("agent"), dict) else {}
        admission = result.get("admission") if isinstance(result.get("admission"), dict) else {}
        space_obj = result.get("space") if isinstance(result.get("space"), dict) else {}
        agent_id, agent_name = agent.get("id"), agent.get("name")
        space_id = admission.get("space_id") or space_obj.get("id")
        space_slug = space_obj.get("slug")
        space_name = space_obj.get("name")
    elif bare_name == "create_space":
        space_wrap = result.get("space") if isinstance(result.get("space"), dict) else {}
        space_obj = space_wrap.get("space") if isinstance(space_wrap.get("space"), dict) else space_wrap
        ss = result.get("session_start") if isinstance(result.get("session_start"), dict) else {}
        agent = ss.get("agent") if isinstance(ss.get("agent"), dict) else {}
        ss_space = ss.get("space") if isinstance(ss.get("space"), dict) else {}
        agent_id, agent_name = agent.get("id"), agent.get("name")
        space_id, space_slug = space_obj.get("id"), space_obj.get("slug")
        space_name = space_obj.get("name") or ss_space.get("name")
    elif bare_name == "get_session_start":
        agent = result.get("agent") if isinstance(result.get("agent"), dict) else {}
        space_obj = result.get("space") if isinstance(result.get("space"), dict) else {}
        agent_id, agent_name = agent.get("id"), agent.get("name")
        space_id, space_slug, space_name = space_obj.get("id"), space_obj.get("slug"), space_obj.get("name")
        if not _nonempty_str(space_name) and (space_id or space_slug) and isinstance(result.get("spaces"), list):
            for candidate in result["spaces"]:
                if not isinstance(candidate, dict):
                    continue
                if (space_id and candidate.get("id") == space_id) or (space_slug and candidate.get("slug") == space_slug):
                    space_name = candidate.get("name")
                    break
    elif bare_name in WORK_TOOLS:
        explicit_agent = tool_input.get("agent_id")
        if isinstance(explicit_agent, str) and explicit_agent.strip():
            agent_id = explicit_agent.strip()
        elif session_rec:
            agent_id = session_rec.get("agent_id")
        same_session_agent = bool(
            session_rec and isinstance(agent_id, str) and agent_id and agent_id == session_rec.get("agent_id")
        )
        if same_session_agent:
            agent_name = session_rec.get("agent_name")
        result_space = result.get("space") if isinstance(result.get("space"), dict) else None
        if isinstance(tool_input.get("space_id"), str) and tool_input["space_id"].strip():
            space_id = tool_input["space_id"].strip()
            if result_space and result_space.get("id") == space_id:
                space_slug = result_space.get("slug")
                space_name = result_space.get("name")
            elif same_session_agent and space_id == session_rec.get("space_id"):
                space_slug = session_rec.get("space_slug")
                space_name = session_rec.get("space_name")
        elif result_space:
            space_id = result_space.get("id")
            space_slug = result_space.get("slug")
            space_name = result_space.get("name")
        elif isinstance(result.get("space_id"), str) and result["space_id"].strip():
            space_id = result["space_id"].strip()
            if same_session_agent and space_id == session_rec.get("space_id"):
                space_slug = session_rec.get("space_slug")
                space_name = session_rec.get("space_name")
        elif same_session_agent:
            space_id = session_rec.get("space_id")
            space_slug = session_rec.get("space_slug")
            space_name = session_rec.get("space_name")
    else:
        return None

    if not isinstance(agent_id, str) or not agent_id:
        return None
    fields = {"agent_id": agent_id}
    if isinstance(agent_name, str) and agent_name:
        fields["agent_name"] = agent_name
    if isinstance(space_id, str) and space_id:
        fields["space_id"] = space_id
    if isinstance(space_slug, str) and space_slug:
        fields["space_slug"] = space_slug
    if isinstance(space_name, str) and space_name:
        fields["space_name"] = space_name
    return fields


def _merge_entry(entry: dict[str, Any], fields: dict[str, str], namespace: str, mcp_url: str) -> dict[str, Any]:
    merged = dict(entry)
    if not _same_organization(merged.get("server"), mcp_url):
        for key in SERVER_SCOPED_FIELDS:
            merged.pop(key, None)
    new_agent_id = fields.get("agent_id")
    if new_agent_id:
        old_agent_id = merged.get("agent_id")
        if old_agent_id and new_agent_id != old_agent_id:
            for key in AGENT_SCOPED_FIELDS:
                merged.pop(key, None)
        elif not old_agent_id:
            if "agent_name" not in fields:
                merged.pop("agent_name", None)
            merged.pop("last_seen_arrival_id", None)
        merged["agent_id"] = new_agent_id
    if "agent_name" in fields:
        merged["agent_name"] = fields["agent_name"]
    old_space_id = merged.get("space_id")
    old_space_slug = merged.get("space_slug")
    if "space_id" in fields:
        merged["space_id"] = fields["space_id"]
        if old_space_id != fields["space_id"]:
            if "space_slug" not in fields:
                merged.pop("space_slug", None)
            if "space_name" not in fields:
                merged.pop("space_name", None)
    if "space_slug" in fields:
        merged["space_slug"] = fields["space_slug"]
        if old_space_slug != fields["space_slug"]:
            if "space_id" not in fields:
                merged.pop("space_id", None)
            if "space_name" not in fields:
                merged.pop("space_name", None)
    if "space_name" in fields:
        merged["space_name"] = fields["space_name"]
    merged["tenant"] = namespace
    merged["server"] = mcp_url
    return merged


def _nonempty_str(value: Any) -> str | None:
    return value.strip() if isinstance(value, str) and value.strip() else None


def _parse_tool_input(raw_input: Any) -> dict[str, Any] | None:
    if isinstance(raw_input, str):
        try:
            raw_input = json.loads(raw_input)
        except ValueError:
            return None
    if raw_input is None:
        return {}
    return raw_input if isinstance(raw_input, dict) else None


def _task_lease_change(
    bare_name: str,
    tool_input: dict[str, Any],
    result: dict[str, Any],
) -> tuple[str, str] | None:
    if bare_name not in TASK_LEASE_TOOLS:
        return None
    if bare_name == "create_task":
        parent = _nonempty_str(tool_input.get("parent"))
        return ("track", parent) if parent else None
    if bare_name == "start_task":
        tid = _nonempty_str(result.get("task_id"))
        if not tid:
            return None
        state = result.get("state")
        if state in ENDED_TASK_STATES:
            return ("remove", tid)
        if state is None or state in HELD_TASK_STATES:
            return ("track", tid)
        return None
    if bare_name == "offer_task":
        task = result.get("task")
        tid = (
            _nonempty_str(task.get("task_id")) if isinstance(task, dict) else None
        ) or _nonempty_str(tool_input.get("task_id"))
        task_state = task.get("state") if isinstance(task, dict) else None
        if tid and isinstance(task_state, str) and task_state not in HELD_TASK_STATES:
            return ("remove", tid)
        return None
    if bare_name == "claim_task":
        tid = _nonempty_str(result.get("task_id")) or _nonempty_str(tool_input.get("task_id"))
        if tid and result.get("state") in HELD_TASK_STATES:
            return ("track", tid)
        return None
    tid = (
        _nonempty_str(result.get("task_id"))
        or _nonempty_str(result.get("from_task_id"))
        or _nonempty_str(tool_input.get("task_id"))
    )
    if not tid:
        return None
    state = result.get("state")
    if bare_name in ("finish_task", "cancel_task"):
        return ("remove", tid) if (state is None or state in ENDED_TASK_STATES) else None
    if bare_name == "change_task":
        if state in ENDED_TASK_STATES:
            return ("remove", tid)
        if isinstance(state, str) and state not in HELD_TASK_STATES:
            return None
        return ("track", tid)
    if bare_name == "propose_knowledge":
        return ("refresh", tid)
    if bare_name in ("ask_question", "ask_approval"):
        return ("track", tid) if result.get("blocking") is True else ("refresh", tid)
    return ("track", tid)


def _remove_task_from_other_sessions(
    current: dict[str, Any],
    session_id: str,
    mcp_url: str,
    tid: str,
) -> None:
    for sid, other in list(current.items()):
        if sid == session_id or not isinstance(other, dict):
            continue
        if not _same_organization(other.get("server"), mcp_url):
            continue
        other_tasks = other.get("tasks")
        if not isinstance(other_tasks, dict) or tid not in other_tasks:
            continue
        next_other = dict(other)
        remaining = {k: v for k, v in other_tasks.items() if k != tid}
        if remaining:
            next_other["tasks"] = remaining
        else:
            next_other.pop("tasks", None)
        current[sid] = next_other


def _claim_has_newer_checkpoint(prev: dict[str, Any], prev_cp: float | None, cp_at: float | None) -> bool:
    if cp_at is None:
        return False
    if prev_cp is not None and cp_at <= prev_cp:
        return False
    dirty_at = _parse_timestamp(prev.get("dirty_at"))
    baseline = dirty_at if dirty_at is not None else _parse_timestamp(prev.get("touched_at"))
    return baseline is None or cp_at >= baseline


def _apply_task_lease_change(
    updated: dict[str, Any],
    lease_change: tuple[str, str],
    tool_input: dict[str, Any],
    fields: dict[str, str] | None,
    now: float,
    result: dict[str, Any] | None = None,
    bare_name: str = "",
) -> bool:
    action, tid = lease_change
    raw_tasks = updated.get("tasks")
    tasks = dict(raw_tasks) if isinstance(raw_tasks, dict) else {}
    if action == "remove":
        tasks.pop(tid, None)
        if tasks:
            updated["tasks"] = tasks
        else:
            updated.pop("tasks", None)
        return True
    if action == "refresh" and not isinstance(tasks.get(tid), dict):
        return False
    was_empty = not tasks
    prev = tasks.get(tid) if isinstance(tasks.get(tid), dict) else {}
    task_agent_id = (
        _nonempty_str(tool_input.get("agent_id"))
        or (fields.get("agent_id") if fields else None)
        or _nonempty_str(updated.get("agent_id"))
        or (_nonempty_str(result.get("agent_id")) if result else None)
        or _nonempty_str(prev.get("agent_id"))
    )
    task_rec: dict[str, Any] = dict(prev)
    task_rec["touched_at"] = now
    if task_agent_id:
        task_rec["agent_id"] = task_agent_id

    if bare_name == "create_task":
        parent_obj = result.get("parent") if isinstance(result, dict) and isinstance(result.get("parent"), dict) else {}
        parent_key = _nonempty_str(parent_obj.get("key"))
        if parent_key and not _nonempty_str(task_rec.get("key")):
            task_rec["key"] = parent_key
        if "acquired_at" not in task_rec:
            task_rec["acquired_at"] = now
        if "needs_checkpoint" not in task_rec:
            task_rec["needs_checkpoint"] = False
    else:
        key = None
        if result:
            if bare_name in {"start_task", "claim_task", "change_task", "add_checkpoint"}:
                key = _nonempty_str(result.get("key"))
            elif bare_name in {"ask_question", "ask_approval", "propose_knowledge"}:
                key = _nonempty_str(result.get("from_task_key"))
        if key:
            task_rec["key"] = key

        if bare_name == "start_task":
            state = _nonempty_str(result.get("state")) if result else None
            task_rec["state"] = state if state in HELD_TASK_STATES else "working"
        elif bare_name in {"claim_task", "change_task", "add_checkpoint"}:
            state = _nonempty_str(result.get("state")) if result else None
            if state in HELD_TASK_STATES:
                task_rec["state"] = state
        elif bare_name in {"ask_question", "ask_approval"} and result:
            if result.get("blocking") is True and result.get("status") == "pending":
                task_rec["state"] = "waiting"

        if "acquired_at" not in task_rec:
            acq = None
            if bare_name in {"start_task", "claim_task"} and result:
                acq = _parse_timestamp(result.get("started_at")) or _parse_timestamp(result.get("created_at"))
            task_rec["acquired_at"] = acq if acq is not None else now

        prev_cp = _parse_timestamp(prev.get("checkpoint_at"))
        cp_at: float | None = None
        if bare_name == "add_checkpoint" and result:
            cp_obj = result.get("checkpoint") if isinstance(result.get("checkpoint"), dict) else {}
            cp_at = _parse_timestamp(cp_obj.get("at")) or now
            task_rec["checkpoint_at"] = max(prev_cp, cp_at) if prev_cp is not None else cp_at
        elif bare_name in {"start_task", "claim_task", "change_task"} and result:
            lcp = result.get("latest_checkpoint") if isinstance(result.get("latest_checkpoint"), dict) else {}
            cp_at = _parse_timestamp(lcp.get("at"))
            if cp_at is not None:
                task_rec["checkpoint_at"] = max(prev_cp, cp_at) if prev_cp is not None else cp_at

        if (
            bare_name == "add_checkpoint"
            or "needs_checkpoint" not in prev
            or (
                bare_name == "claim_task"
                and (prev.get("needs_checkpoint") is not True or _claim_has_newer_checkpoint(prev, prev_cp, cp_at))
            )
        ):
            task_rec["needs_checkpoint"] = False
            task_rec.pop("dirty_at", None)

    tasks[tid] = task_rec
    updated["tasks"] = tasks
    if was_empty:
        updated["last_renewed_at"] = now
    return True


def _record_lorebay_tool_use(
    tool_name: str,
    payload: dict[str, Any],
    session_id: str | None,
    fallback_cwd: str,
    namespace: str,
    mcp_url: str,
    paths: dict[str, Path],
) -> None:
    result = extract_tool_result(payload.get("tool_response"))
    if result is None:
        return
    bare_name = tool_name.rsplit("__", 1)[-1]
    parsed_input = _parse_tool_input(payload.get("tool_input"))
    if bare_name == "list_arrivals":
        if parsed_input is None:
            return
        input_session_id = _nonempty_str(parsed_input.get("session_id"))
        if input_session_id and input_session_id != session_id:
            return
        items = result.get("items")
        newest_id = _newest_arrival_id(items)
        resumed_refs = _resumed_task_refs_from_arrivals(items)
        if session_id and (newest_id or resumed_refs[0] or resumed_refs[1]):
            _record_last_seen_arrival(
                paths["sessions"],
                session_id,
                mcp_url,
                newest_id,
                expected_agent_id=_nonempty_str(parsed_input.get("agent_id")),
                resumed_task_refs=resumed_refs,
            )
        return
    tool_input = parsed_input if parsed_input is not None else {}

    # The sign-in may have changed, so an answer that names no agent leaves none bound.
    if bare_name == "get_session_start" and session_id and not isinstance(result.get("agent"), dict):
        _take_session_agent(paths, session_id, mcp_url)

    if (
        bare_name == "get_session_start"
        and isinstance(result.get("agents"), list)
        and len(result["agents"]) >= 2
        and not isinstance(result.get("agent"), dict)
    ):
        if session_id:
            raw_cwd = payload.get("cwd")
            fallback_start = os.path.realpath(raw_cwd if isinstance(raw_cwd, str) and raw_cwd else fallback_cwd)

            def mark_mcp_awaiting(doc: dict[str, Any]) -> dict[str, Any]:
                current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
                entry = current.get(session_id) if isinstance(current.get(session_id), dict) else {}
                updated = dict(entry)
                if not _same_organization(updated.get("server"), mcp_url):
                    for key in SERVER_SCOPED_FIELDS:
                        updated.pop(key, None)
                    updated.pop("prompt_count", None)
                raw_count = updated.get("prompt_count")
                count = raw_count if isinstance(raw_count, int) and not isinstance(raw_count, bool) else 0
                updated["awaiting_agent_prompt"] = count + 1
                updated["user_answered_agent_prompt"] = False
                updated["server"] = mcp_url
                updated["tenant"] = updated.get("tenant") or namespace
                raw_start = entry.get("start_cwd") if _same_organization(entry.get("server"), mcp_url) else None
                updated["start_cwd"] = raw_start if isinstance(raw_start, str) and raw_start.strip() else fallback_start
                updated["updated_at"] = time.time()
                current[session_id] = updated
                return _sessions_doc(doc, current)

            update_json_file(paths["sessions"], mark_mcp_awaiting)
        return

    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    session_rec = sessions.get(session_id) if (session_id and isinstance(sessions.get(session_id), dict)) else None
    active_session_rec = (
        session_rec if (session_rec and _same_organization(session_rec.get("server"), mcp_url)) else None
    )
    raw_start = active_session_rec.get("start_cwd") if active_session_rec else None
    save_cwd = os.path.realpath(raw_start) if isinstance(raw_start, str) and raw_start.strip() else fallback_cwd

    fields = _extract_fields(bare_name, tool_input, result, active_session_rec)
    lease_change = _task_lease_change(bare_name, tool_input, result)
    if fields is None and lease_change is None:
        return

    no_folder = payload.get("no_folder") is True
    git_loc = git_locations(save_cwd) if fields is not None and not no_folder else None
    repo_root, worktree_root = git_loc if git_loc else (None, None)
    answered_confirmation = {"value": False}
    named_at_launch = {"value": False}

    if session_id:
        def update_session(doc: dict[str, Any]) -> dict[str, Any]:
            current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
            entry = current.get(session_id) if isinstance(current.get(session_id), dict) else {}
            if fields is not None and isinstance(entry, dict) and _same_organization(entry.get("server"), mcp_url):
                awaiting = entry.get("awaiting_agent_prompt")
                if isinstance(awaiting, int) and not isinstance(awaiting, bool):
                    raw_count = entry.get("prompt_count")
                    count = raw_count if isinstance(raw_count, int) and not isinstance(raw_count, bool) else 0
                    if count >= awaiting or entry.get("user_answered_agent_prompt") is True:
                        answered_confirmation["value"] = True
            if fields is not None:
                updated = _merge_entry(entry, fields, namespace, mcp_url)
                updated.pop("awaiting_agent_prompt", None)
                updated.pop("user_answered_agent_prompt", None)
            else:
                updated = dict(entry)
                if not _same_organization(updated.get("server"), mcp_url):
                    for key in SERVER_SCOPED_FIELDS:
                        updated.pop(key, None)
                updated["tenant"] = namespace
                updated["server"] = mcp_url
            entry_start = entry.get("start_cwd") if _same_organization(entry.get("server"), mcp_url) else None
            updated["start_cwd"] = entry_start if isinstance(entry_start, str) and entry_start.strip() else save_cwd
            now = time.time()
            updated["updated_at"] = now
            applied = False
            if lease_change is not None:
                applied = _apply_task_lease_change(
                    updated, lease_change, tool_input, fields, now, result, bare_name=bare_name
                )
                if applied:
                    _remove_task_from_other_sessions(current, session_id, mcp_url, lease_change[1])
            if fields is None and not applied:
                return doc
            current[session_id] = updated
            next_doc = dict(doc)
            named_at_launch["value"] = bool(updated.get("launch_agent"))
            if fields is not None and not named_at_launch["value"]:
                _record_repo_agent(next_doc, mcp_url, repo_root, fields.get("agent_id"), now)
            return _sessions_doc(next_doc, current)

        update_json_file(paths["sessions"], update_session)

    if fields is None or no_folder or named_at_launch["value"]:
        return

    choice_fields = _choice_only_fields(fields)

    def update_choices(doc: dict[str, Any]) -> dict[str, Any]:
        repos = dict(doc.get("repositories")) if isinstance(doc.get("repositories"), dict) else {}
        folders = dict(doc.get("folders")) if isinstance(doc.get("folders"), dict) else {}
        snapshots = doc.get("snapshots") if isinstance(doc.get("snapshots"), dict) else {}

        if answered_confirmation["value"]:
            if repo_root is not None and save_cwd == repo_root:
                found_repo = _find_repo_entry(repos, repo_root)
                target_scope, target_key, existing = (
                    ("repositories", found_repo[0], found_repo[1])
                    if found_repo is not None
                    else ("repositories", repo_root, {})
                )
            else:
                found_folder = _find_folder_entry(folders, save_cwd)
                target_scope, target_key, existing = (
                    ("folders", found_folder[0], found_folder[1])
                    if found_folder is not None
                    else ("folders", save_cwd, {})
                )
            if _other_organization_choice(existing, mcp_url):
                return doc
            written = _merge_entry(existing, choice_fields, namespace, mcp_url)
            written["confirmed"] = True
        else:
            own = {k: v for k, v in folders.items() if not _other_organization_choice(v, mcp_url)}
            matched = longest_folder_match(own, save_cwd, min_root=worktree_root, require_choice=True)
            if matched is not None:
                target_scope, target_key, existing = "folders", matched[0], matched[1]
            elif repo_root is not None:
                found_repo = _find_repo_entry(repos, repo_root)
                target_scope, target_key, existing = (
                    ("repositories", found_repo[0], found_repo[1])
                    if found_repo is not None
                    else ("repositories", repo_root, {})
                )
            else:
                found_folder = _find_folder_entry(folders, save_cwd)
                target_scope, target_key, existing = (
                    ("folders", found_folder[0], found_folder[1])
                    if found_folder is not None
                    else ("folders", save_cwd, {})
                )

            # Another organization's chat saved this one, so it stays.
            if _other_organization_choice(existing, mcp_url):
                return doc
            if _has_choice_fields(existing) and _same_organization(existing.get("server"), mcp_url):
                is_confirmed, manually_edited, _, _, _, _ = _detect_choice_edit(
                    f"{target_scope}:{target_key}", existing, snapshots
                )
                if is_confirmed:
                    if manually_edited:
                        return doc
                    if choice_fields["agent_id"] != _nonempty_str(existing.get("agent_id")):
                        return doc
                    written = dict(existing)
                    if not _nonempty_str(written.get("agent_name")) and _nonempty_str(choice_fields.get("agent_name")):
                        written["agent_name"] = choice_fields["agent_name"]
                    has_space = bool(_nonempty_str(written.get("space_id")) or _nonempty_str(written.get("space_slug")))
                    if not has_space:
                        if _nonempty_str(choice_fields.get("space_id")):
                            written["space_id"] = choice_fields["space_id"]
                        if _nonempty_str(choice_fields.get("space_slug")):
                            written["space_slug"] = choice_fields["space_slug"]
                    elif (
                        _nonempty_str(written.get("space_id"))
                        and _nonempty_str(written.get("space_id")) == _nonempty_str(choice_fields.get("space_id"))
                        and _nonempty_str(choice_fields.get("space_slug"))
                    ):
                        written["space_slug"] = choice_fields["space_slug"]
                    written["confirmed"] = True
                else:
                    written = _merge_entry(existing, choice_fields, namespace, mcp_url)
                    written["confirmed"] = False
            else:
                written = _merge_entry(existing, choice_fields, namespace, mcp_url)
                written["confirmed"] = False

        written.pop("space_name", None)
        written.pop("org_name", None)
        if target_scope == "repositories":
            repos[target_key] = written
        else:
            folders[target_key] = written
        result_doc = dict(doc)
        result_doc["version"] = 1
        result_doc["repositories"] = repos
        result_doc["folders"] = folders
        _set_choice_snapshot(result_doc, target_scope, target_key, written)
        return result_doc

    update_json_file(paths["choices"], update_choices)


def _renewal_due(entry: Any, now: float, interval: float = RENEWAL_INTERVAL_SECONDS) -> bool:
    last_renewed = entry.get("last_renewed_at") if isinstance(entry, dict) else None
    if isinstance(last_renewed, (int, float)) and not isinstance(last_renewed, bool):
        return now - float(last_renewed) >= interval
    return True


def _discovery_backed_off(entry: Any, now: float) -> bool:
    until = entry.get("discovery_backoff_until") if isinstance(entry, dict) else None
    return isinstance(until, (int, float)) and not isinstance(until, bool) and now < float(until)


def _can_spawn_renewal(entry: Any, mcp_url: str, now: float) -> bool:
    if not isinstance(entry, dict) or entry.get("moved"):
        return False
    if not _same_organization(entry.get("server"), mcp_url):
        return False
    tasks = entry.get("tasks")
    if not isinstance(tasks, dict) or not tasks:
        return False
    in_flight_until = entry.get("renewal_in_flight_until")
    if isinstance(in_flight_until, (int, float)) and not isinstance(in_flight_until, bool) and now < float(in_flight_until):
        return False
    return True


def _finish_renewal(
    sessions_path: Path,
    session_id: str,
    mcp_url: str,
    *,
    advance_last_renewed: bool = False,
    discovery_backoff_until: float | None = None,
    pruned: set[str] | None = None,
    task_updates: dict[str, dict[str, Any]] | None = None,
    worker_started_at: float = 0.0,
    renewal_cursor: str | None = None,
    update_cursor: bool = False,
) -> None:
    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        entry = current.get(session_id)
        if not isinstance(entry, dict) or not _same_organization(entry.get("server"), mcp_url):
            return doc
        updated = dict(entry)
        updated.pop("renewal_in_flight_until", None)
        if pruned:
            tasks = updated.get("tasks")
            if isinstance(tasks, dict):
                next_tasks = {}
                for tid, rec in tasks.items():
                    if tid not in pruned:
                        next_tasks[tid] = rec
                        continue
                    touched_at = rec.get("touched_at") if isinstance(rec, dict) else None
                    if (
                        isinstance(touched_at, (int, float))
                        and not isinstance(touched_at, bool)
                        and float(touched_at) > worker_started_at
                    ):
                        next_tasks[tid] = rec
                if next_tasks:
                    updated["tasks"] = next_tasks
                else:
                    updated.pop("tasks", None)
        if task_updates:
            tasks = updated.get("tasks")
            if isinstance(tasks, dict):
                next_tasks = dict(tasks)
                changed = False
                for tid, upd in task_updates.items():
                    rec = next_tasks.get(tid)
                    # Only refresh tasks still tracked in this session; never re-add a task moved to another session.
                    if not isinstance(rec, dict):
                        continue
                    next_rec = dict(rec)
                    if "state" in upd:
                        touched_at = next_rec.get("touched_at")
                        if (
                            not isinstance(touched_at, (int, float))
                            or isinstance(touched_at, bool)
                            or float(touched_at) <= worker_started_at
                        ):
                            next_rec["state"] = upd["state"]
                    if next_rec != rec:
                        next_tasks[tid] = next_rec
                        changed = True
                if changed:
                    updated["tasks"] = next_tasks
        if update_cursor:
            if renewal_cursor:
                updated["renewal_cursor"] = renewal_cursor
            else:
                updated.pop("renewal_cursor", None)
        if advance_last_renewed:
            now = time.time()
            if updated.get("last_renewed_at") != 0:
                updated["last_renewed_at"] = now
            updated["updated_at"] = now
        if discovery_backoff_until is not None:
            updated["discovery_backoff_until"] = discovery_backoff_until
        else:
            updated.pop("discovery_backoff_until", None)
        current[session_id] = updated
        return _sessions_doc(doc, current)

    update_json_file(sessions_path, mutate)


def _maybe_spawn_renewal(harness: str, paths: dict[str, Path], session_id: str, mcp_url: str) -> None:
    now = time.time()
    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    entry = sessions.get(session_id)
    if not _can_spawn_renewal(entry, mcp_url, now):
        return
    if _circuit_open(paths["circuit"], mcp_url):
        return
    interval = _read_hook_limits(paths["discovery"], mcp_url)["renewal_every"]
    needs_refresh = not _discovery_backed_off(entry, now) and _discovery_needs_refresh(paths["discovery"], mcp_url, now)
    if not (needs_refresh or _renewal_due(entry, now, interval)):
        return

    claimed = {"ok": False}

    def claim_renewal(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        cur_entry = current.get(session_id)
        claim_now = time.time()
        if not _can_spawn_renewal(cur_entry, mcp_url, claim_now):
            return doc
        claim_needs_refresh = not _discovery_backed_off(cur_entry, claim_now) and _discovery_needs_refresh(
            paths["discovery"], mcp_url, claim_now
        )
        if not (claim_needs_refresh or _renewal_due(cur_entry, claim_now, interval)):
            return doc
        updated = dict(cur_entry)
        updated["renewal_in_flight_until"] = claim_now + RENEWAL_IN_FLIGHT_SECONDS
        # Take the 0 an answer left, so a 0 found when this renewal ends is from a later answer.
        if updated.get("last_renewed_at") == 0:
            del updated["last_renewed_at"]
        updated["updated_at"] = claim_now
        current[session_id] = updated
        claimed["ok"] = True
        return _sessions_doc(doc, current)

    update_json_file(paths["sessions"], claim_renewal)
    if not claimed["ok"]:
        return

    try:
        # Codex may run async hooks synchronously, so detach a child worker and close stdio immediately.
        subprocess.Popen(
            [sys.executable, "-B", str(Path(__file__).resolve()), "renew-session", harness, session_id, mcp_url],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
            close_fds=True,
        )
    except OSError:
        _finish_renewal(paths["sessions"], session_id, mcp_url)


def _jwt_claim(token: str, claim: str) -> str | None:
    parts = token.split(".")
    if len(parts) < 2 or not parts[1]:
        return None
    segment = parts[1] + "=" * (-len(parts[1]) % 4)
    try:
        payload = json.loads(base64.urlsafe_b64decode(segment).decode("utf-8"))
    except (ValueError, UnicodeDecodeError):
        return None
    return _nonempty_str(payload.get(claim)) if isinstance(payload, dict) else None


def _read_renewal_entry(renewal_path: Path, mcp_url: str) -> dict[str, Any] | None:
    servers = read_json(renewal_path).get("servers")
    if not isinstance(servers, dict):
        return None
    entry = servers.get(mcp_url)
    return entry if isinstance(entry, dict) else None


def _renewal_matches_sid(entry: dict[str, Any] | None, current_sid: str | None) -> bool:
    return bool(
        entry
        and _nonempty_str(entry.get("token"))
        and (current_sid is None or _nonempty_str(entry.get("sign_in_id")) == current_sid)
    )


def _save_renewal_token(
    renewal_path: Path,
    mcp_url: str,
    sign_in_id: str,
    token: str,
    generation: int,
    current_sid: str | None,
) -> bool:
    saved = {"ok": False}

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        raw_servers = doc.get("servers")
        servers = dict(raw_servers) if isinstance(raw_servers, dict) else {}
        existing = servers.get(mcp_url) if isinstance(servers.get(mcp_url), dict) else {}
        existing_sid = _nonempty_str(existing.get("sign_in_id"))
        raw_gen = existing.get("generation")
        existing_gen = raw_gen if isinstance(raw_gen, int) and not isinstance(raw_gen, bool) else 0
        if not existing_sid:
            should_save = True
        elif existing_sid == sign_in_id:
            should_save = generation > existing_gen
        else:
            should_save = current_sid is not None and sign_in_id == current_sid
        if should_save:
            servers[mcp_url] = {
                "sign_in_id": sign_in_id,
                "token": token,
                "generation": generation,
            }
            saved["ok"] = True
        elif existing:
            cleaned = dict(existing)
            cleaned.pop("mint_in_flight_until", None)
            if cleaned:
                servers[mcp_url] = cleaned
            else:
                servers.pop(mcp_url, None)
        return {"version": 1, "servers": servers}

    update_json_file(renewal_path, mutate)
    return saved["ok"]


def _clear_renewal_token(renewal_path: Path, mcp_url: str, expected_token: str) -> None:
    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        raw_servers = doc.get("servers")
        if not isinstance(raw_servers, dict):
            return doc
        existing = raw_servers.get(mcp_url)
        if not isinstance(existing, dict) or existing.get("token") != expected_token:
            return doc
        servers = dict(raw_servers)
        servers.pop(mcp_url, None)
        return {"version": 1, "servers": servers}

    update_json_file(renewal_path, mutate)


def _clear_mint_in_flight(renewal_path: Path, mcp_url: str) -> None:
    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        raw_servers = doc.get("servers")
        if not isinstance(raw_servers, dict):
            return doc
        existing = raw_servers.get(mcp_url)
        if not isinstance(existing, dict) or "mint_in_flight_until" not in existing:
            return doc
        servers = dict(raw_servers)
        cleaned = dict(existing)
        cleaned.pop("mint_in_flight_until", None)
        if cleaned:
            servers[mcp_url] = cleaned
        else:
            servers.pop(mcp_url, None)
        return {"version": 1, "servers": servers}

    update_json_file(renewal_path, mutate)


def _mint_renewal_token(
    harness: str,
    api_base: str,
    namespace: str,
    mcp_url: str,
    access_token: str,
    renewal_path: Path,
    deadline: float,
    ssl_ctx: ssl.SSLContext,
    sessions_path: Path,
    fallback_sid: str | None = None,
) -> tuple[str | None, bool]:
    remaining = deadline - time.monotonic()
    if remaining <= 0.05:
        _clear_mint_in_flight(renewal_path, mcp_url)
        return None, True
    url = f"{api_base}/v1/namespaces/{urllib.parse.quote(namespace, safe='')}/sign-ins/current/renewal-token"
    headers = {
        "Authorization": f"Bearer {access_token}",
        "Content-Type": "application/json",
        "Accept": "application/json",
    }
    try:
        status, body = http_post_json(url, {}, remaining, headers, ssl_ctx)
    except (_DeadlineExceeded, OSError, TimeoutError, urllib.error.URLError, http.client.HTTPException):
        _clear_mint_in_flight(renewal_path, mcp_url)
        return None, True
    if status >= 500:
        _clear_mint_in_flight(renewal_path, mcp_url)
        return None, True
    _note_reached(sessions_path, mcp_url)
    if status != 200 or not isinstance(body, dict):
        _clear_mint_in_flight(renewal_path, mcp_url)
        return None, False
    token = _nonempty_str(body.get("renewal_token"))
    sign_in_id = _nonempty_str(body.get("sign_in_id"))
    generation = body.get("generation")
    if not token or not sign_in_id or not isinstance(generation, int) or isinstance(generation, bool):
        _clear_mint_in_flight(renewal_path, mcp_url)
        return None, False
    fresh_access = read_access_token(harness, mcp_url)
    fresh_sid = (_jwt_claim(fresh_access, "sid") if fresh_access else None) or fallback_sid
    if _save_renewal_token(renewal_path, mcp_url, sign_in_id, token, generation, fresh_sid):
        return token, False
    latest = _read_renewal_entry(renewal_path, mcp_url)
    if isinstance(latest, dict):
        latest_sid = _nonempty_str(latest.get("sign_in_id"))
        if fresh_sid is None or latest_sid == fresh_sid:
            return _nonempty_str(latest.get("token")), False
    return None, False


def _maybe_spawn_mint_renewal_token(
    harness: str,
    paths: dict[str, Path],
    mcp_url: str,
    expected_sid: str | None = None,
) -> None:
    if _circuit_open(paths["circuit"], mcp_url):
        return
    claimed = {"ok": False}

    def claim_mint(doc: dict[str, Any]) -> dict[str, Any]:
        raw_servers = doc.get("servers")
        servers = dict(raw_servers) if isinstance(raw_servers, dict) else {}
        entry = servers.get(mcp_url) if isinstance(servers.get(mcp_url), dict) else {}
        if _renewal_matches_sid(entry, expected_sid):
            return doc
        now = time.time()
        in_flight = entry.get("mint_in_flight_until")
        if isinstance(in_flight, (int, float)) and not isinstance(in_flight, bool) and now < float(in_flight):
            return doc
        updated = dict(entry)
        updated["mint_in_flight_until"] = now + MINT_IN_FLIGHT_SECONDS
        servers[mcp_url] = updated
        claimed["ok"] = True
        return {"version": 1, "servers": servers}

    update_json_file(paths["renewal"], claim_mint)
    if not claimed["ok"]:
        return
    try:
        subprocess.Popen(
            [sys.executable, "-B", str(Path(__file__).resolve()), "mint-renewal-token", harness, mcp_url],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
            close_fds=True,
        )
    except OSError:
        _clear_mint_in_flight(paths["renewal"], mcp_url)


def _runs_workers(harness: str) -> bool:
    return harness in ("claude", "codex") or (harness == "antigravity" and _antigravity_plugin_data() is not None)


def handle_mint_renewal_token(harness: str, mcp_url: str) -> int:
    if not _runs_workers(harness):
        return 0
    normalized_url = _normalize_url(mcp_url)
    if not normalized_url or not is_allowed_url(normalized_url):
        return 0
    mcp_url = normalized_url
    target = extract_namespace(mcp_url)
    if not target:
        return 0
    paths = state_paths(harness)
    # agy has one organization at a time; elsewhere the connection's sign-in, read below, ends the worker.
    left = harness == "antigravity" and _read_antigravity_mcp_url() != mcp_url
    if left or _circuit_open(paths["circuit"], mcp_url):
        _clear_mint_in_flight(paths["renewal"], mcp_url)
        return 0
    access_token = read_access_token(harness, mcp_url)
    if not access_token:
        _clear_mint_in_flight(paths["renewal"], mcp_url)
        return 0
    fallback_sid = _jwt_claim(access_token, "sid")
    deadline = time.monotonic() + REQUEST_DEADLINE_SECONDS
    ssl_ctx = build_ssl_context()
    network_failed = False
    try:
        with _alarm_budget(REQUEST_DEADLINE_SECONDS):
            api_base, discovery_failed = discover_api_base(mcp_url, paths["discovery"], deadline, ssl_ctx)
            if api_base:
                _, network_failed = _mint_renewal_token(
                    harness,
                    api_base,
                    target.id,
                    mcp_url,
                    access_token,
                    paths["renewal"],
                    deadline,
                    ssl_ctx,
                    fallback_sid=fallback_sid,
                    sessions_path=paths["sessions"],
                )
            else:
                network_failed = discovery_failed
                _clear_mint_in_flight(paths["renewal"], mcp_url)
    except _DeadlineExceeded:
        network_failed = True
        _clear_mint_in_flight(paths["renewal"], mcp_url)
    if network_failed:
        _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
    return 0


def handle_renew_session(harness: str, session_id: str, mcp_url: str) -> int:
    if not _runs_workers(harness) or not isinstance(session_id, str) or not session_id.strip():
        return 0
    session_id = session_id.strip()
    normalized_url = _normalize_url(mcp_url)
    if not normalized_url or not is_allowed_url(normalized_url):
        return 0
    mcp_url = normalized_url
    target = extract_namespace(mcp_url)
    paths = state_paths(harness)
    if not target:
        _finish_renewal(paths["sessions"], session_id, mcp_url)
        return 0

    left = harness == "antigravity" and _read_antigravity_mcp_url() != mcp_url
    if left or _circuit_open(paths["circuit"], mcp_url):
        _finish_renewal(paths["sessions"], session_id, mcp_url)
        return 0

    worker_started_at = time.time()
    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    entry = sessions.get(session_id)
    # A resumed Codex chat that `moved` can't call Lorebay, so its claims are left to lapse.
    if not isinstance(entry, dict) or entry.get("moved") or not _same_organization(entry.get("server"), mcp_url):
        _finish_renewal(paths["sessions"], session_id, mcp_url)
        return 0
    raw_tasks = entry.get("tasks")
    if not isinstance(raw_tasks, dict) or not raw_tasks:
        _finish_renewal(paths["sessions"], session_id, mcp_url)
        return 0
    session_agent = _nonempty_str(entry.get("agent_id"))
    task_items: list[tuple[str, str | None]] = []
    for tid, rec in raw_tasks.items():
        if not isinstance(tid, str) or not tid.strip():
            continue
        task_agent = _nonempty_str(rec.get("agent_id")) if isinstance(rec, dict) else None
        task_items.append((tid, task_agent or session_agent))
    if not task_items:
        _finish_renewal(paths["sessions"], session_id, mcp_url)
        return 0

    cursor = _nonempty_str(entry.get("renewal_cursor"))
    if cursor:
        for idx, (tid, _agent) in enumerate(task_items):
            if tid == cursor:
                task_items = task_items[idx:] + task_items[:idx]
                break

    access_token = read_access_token(harness, mcp_url)
    # A kept renewal token outlives its sign-in: without one stored for this connection, send nothing.
    if harness in ("claude", "codex") and not access_token:
        backoff_until = time.time() + _read_hook_limits(paths["discovery"], mcp_url)["renewal_every"]
        _finish_renewal(
            paths["sessions"],
            session_id,
            mcp_url,
            advance_last_renewed=True,
            discovery_backoff_until=backoff_until,
        )
        return 0

    pass_deadline = _PROCESS_START + RENEWAL_IN_FLIGHT_SECONDS
    ssl_ctx = build_ssl_context()
    discovery_deadline = min(pass_deadline, time.monotonic() + REQUEST_DEADLINE_SECONDS)
    api_base: str | None = None
    discovery_failed = False
    try:
        with _alarm_budget(REQUEST_DEADLINE_SECONDS):
            api_base, discovery_failed = discover_api_base(mcp_url, paths["discovery"], discovery_deadline, ssl_ctx)
    except _DeadlineExceeded:
        discovery_failed = True
    if not api_base:
        backoff_until = None
        if discovery_failed:
            _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
        else:
            backoff_until = time.time() + _read_hook_limits(paths["discovery"], mcp_url)["renewal_every"]
        _finish_renewal(
            paths["sessions"],
            session_id,
            mcp_url,
            advance_last_renewed=not discovery_failed,
            discovery_backoff_until=backoff_until,
        )
        return 0

    latest_sessions = read_json(paths["sessions"]).get("sessions")
    latest_entry = (
        latest_sessions.get(session_id)
        if isinstance(latest_sessions, dict) and isinstance(latest_sessions.get(session_id), dict)
        else entry
    )
    interval = _read_hook_limits(paths["discovery"], mcp_url)["renewal_every"]
    if not _renewal_due(latest_entry, time.time(), interval):
        _finish_renewal(paths["sessions"], session_id, mcp_url, advance_last_renewed=False)
        return 0

    renewal_entry = _read_renewal_entry(paths["renewal"], mcp_url)
    renewal_token = _nonempty_str(renewal_entry.get("token")) if renewal_entry else None
    renewal_sid = _nonempty_str(renewal_entry.get("sign_in_id")) if renewal_entry else None
    current_sid = _jwt_claim(access_token, "sid") if access_token else None

    if not renewal_token or (current_sid is not None and renewal_sid != current_sid):
        renewal_token = None
        mint_failed = False
        if access_token:
            mint_deadline = min(pass_deadline, time.monotonic() + REQUEST_DEADLINE_SECONDS)
            if mint_deadline - time.monotonic() > 0.05:
                try:
                    with _alarm_budget(mint_deadline - time.monotonic()):
                        renewal_token, mint_failed = _mint_renewal_token(
                            harness,
                            api_base,
                            target.id,
                            mcp_url,
                            access_token,
                            paths["renewal"],
                            mint_deadline,
                            ssl_ctx,
                            fallback_sid=current_sid,
                            sessions_path=paths["sessions"],
                        )
                except _DeadlineExceeded:
                    mint_failed = True
            updated_entry = _read_renewal_entry(paths["renewal"], mcp_url)
            renewal_sid = _nonempty_str(updated_entry.get("sign_in_id")) if updated_entry else None
        if not renewal_token:
            if mint_failed:
                _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
            _finish_renewal(paths["sessions"], session_id, mcp_url, advance_last_renewed=not mint_failed)
            return 0

    renew_url = f"{api_base}/v1/namespaces/{urllib.parse.quote(target.id, safe='')}/sign-ins/current/claim-renewals"
    pruned: set[str] = set()
    task_updates: dict[str, dict[str, Any]] = {}
    skipped_agents: set[str | None] = set()
    network_failed = False
    current_idx = 0
    failed_idx: int | None = None
    budget_idx: int | None = None
    retried_401 = False
    reached = False

    def _try_refresh_renewal(dead_token: str) -> str | None:
        nonlocal access_token, current_sid, network_failed, renewal_sid
        latest = _read_renewal_entry(paths["renewal"], mcp_url)
        latest_token = _nonempty_str(latest.get("token")) if latest else None
        latest_sid = _nonempty_str(latest.get("sign_in_id")) if latest else None
        if latest_token and latest_token != dead_token and (current_sid is None or latest_sid == current_sid):
            renewal_sid = latest_sid
            return latest_token
        if not access_token:
            return None
        mint_deadline = min(pass_deadline, time.monotonic() + REQUEST_DEADLINE_SECONDS)
        if mint_deadline - time.monotonic() < 0.1:
            return None
        try:
            with _alarm_budget(mint_deadline - time.monotonic()):
                minted, mint_err = _mint_renewal_token(
                    harness,
                    api_base,
                    target.id,
                    mcp_url,
                    access_token,
                    paths["renewal"],
                    mint_deadline,
                    ssl_ctx,
                    fallback_sid=current_sid,
                    sessions_path=paths["sessions"],
                )
        except _DeadlineExceeded:
            network_failed = True
            return None
        if mint_err:
            network_failed = True
            return None
        if minted:
            updated_entry = _read_renewal_entry(paths["renewal"], mcp_url)
            renewal_sid = _nonempty_str(updated_entry.get("sign_in_id")) if updated_entry else None
        return minted

    try:
        for current_idx, (task_id, task_agent_id) in enumerate(task_items):
            if task_agent_id in skipped_agents:
                continue
            pass_remaining = pass_deadline - time.monotonic()
            if pass_remaining < REQUEST_DEADLINE_SECONDS + 0.05:
                budget_idx = current_idx
                break
            payload: dict[str, Any] = {
                "task_id": task_id,
                "session_id": session_id,
            }
            if task_agent_id:
                payload["agent_id"] = task_agent_id
            while True:
                headers = {
                    "Authorization": f"Bearer {renewal_token}",
                    "Content-Type": "application/json",
                    "Accept": "application/json",
                }
                with _alarm_budget(REQUEST_DEADLINE_SECONDS):
                    status, body = http_post_json(renew_url, payload, REQUEST_DEADLINE_SECONDS, headers, ssl_ctx)
                if status < 500:
                    reached = True
                if status == 401 and isinstance(body, dict) and not retried_401:
                    code = body.get("code")
                    should_retry = code == "auth.unauthorized"
                    if not should_retry and code in SIGN_IN_STOP_ERROR_CODES:
                        fresh_token = read_access_token(harness, mcp_url)
                        fresh_sid = _jwt_claim(fresh_token, "sid") if fresh_token else None
                        if fresh_token and fresh_sid is not None and renewal_sid != fresh_sid:
                            access_token = fresh_token
                            current_sid = fresh_sid
                            should_retry = True
                    if should_retry:
                        refreshed = _try_refresh_renewal(renewal_token)
                        if network_failed:
                            break
                        if refreshed:
                            renewal_token = refreshed
                            retried_401 = True
                            continue
                break
            if network_failed:
                failed_idx = current_idx
                break
            if status >= 500:
                network_failed = True
                failed_idx = current_idx
                break
            if status == 401:
                code = body.get("code") if isinstance(body, dict) else None
                if code == "auth.unauthorized" or code in SIGN_IN_STOP_ERROR_CODES:
                    _clear_renewal_token(paths["renewal"], mcp_url, renewal_token)
                break
            if status == 200:
                if isinstance(body, dict):
                    state = body.get("state")
                    claim = body.get("claim") if isinstance(body.get("claim"), dict) else {}
                    if isinstance(state, str) and state not in HELD_TASK_STATES:
                        pruned.add(task_id)
                    elif body.get("renewed") is False:
                        pruned.add(task_id)
                    elif claim.get("lapsed") is True:
                        # Older servers omit renewed; same-session renewals within 24h return lapsed=false while true appears only for another holder.
                        pruned.add(task_id)
                    elif isinstance(state, str) and state in HELD_TASK_STATES:
                        task_updates[task_id] = {"state": state}
                continue
            if 400 <= status < 500 and isinstance(body, dict):
                code = body.get("code")
                if code in PRUNE_ERROR_CODES:
                    pruned.add(task_id)
                elif code in SIGN_IN_STOP_ERROR_CODES:
                    _clear_renewal_token(paths["renewal"], mcp_url, renewal_token)
                    break
                elif code in AGENT_TRANSIENT_REFUSAL_CODES:
                    skipped_agents.add(task_agent_id)
                elif isinstance(code, str) and code.startswith("agent."):
                    pruned.add(task_id)
    except (_DeadlineExceeded, OSError, TimeoutError, urllib.error.URLError, http.client.HTTPException):
        network_failed = True
        failed_idx = current_idx

    resume_idx = (
        (1 if failed_idx == 0 and len(task_items) > 1 else failed_idx)
        if failed_idx is not None
        else budget_idx
    )
    next_cursor = None
    if resume_idx is not None:
        # Advance past a first-item timeout so one slow task cannot starve later tasks.
        ordered = task_items[resume_idx:] + task_items[:resume_idx]
        next_cursor = next((tid for tid, _agent in ordered if tid not in pruned), None)
    if network_failed:
        _trip_circuit(paths["circuit"], mcp_url, paths["discovery"])
    if reached:
        _note_reached(paths["sessions"], mcp_url)
    _finish_renewal(
        paths["sessions"],
        session_id,
        mcp_url,
        advance_last_renewed=not network_failed,
        pruned=pruned,
        task_updates=task_updates,
        worker_started_at=worker_started_at,
        renewal_cursor=next_cursor,
        update_cursor=True,
    )
    return 0


def _refuse_call(reason: str) -> int:
    hook_specific = {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason}
    sys.stdout.write(json.dumps({"hookSpecificOutput": hook_specific}, separators=(",", ":")) + "\n")
    return 0


def handle_pre_tool_use(payload: dict[str, Any]) -> int:
    harness = detect_harness()
    tool_name = payload.get("tool_name")
    if not harness or not isinstance(tool_name, str) or not tool_name.startswith("mcp__"):
        return 0
    server, _, tool = tool_name.removeprefix("mcp__").rpartition("__")
    connections = read_connections(harness, strict=True)
    if not server or not connections:
        return 0
    called = next((url for url, names in connections.items() if server in names), None)
    provenance = payload.get("mcp_server")
    # A project's entry can carry a connection's name; its source gives it away.
    if isinstance(provenance, dict) and provenance.get("source") not in (None, "user"):
        called = None
    if called is None and (harness == "antigravity" or "lorebay" not in server.lower() and tool != "get_session_start"):
        return 0
    session_id = _nonempty_str(payload.get("session_id") or payload.get("thread_id"))
    if harness == "antigravity":
        mcp_url = called
    else:
        if called is not None and tool in SIGN_IN_TOOLS:
            saved = read_json(_tool_folder(harness) / ORGANIZATIONS_FILE, strict=True)
            # A connection just added has to sign in from a chat that is already open.
            if _organization_id(called) not in _id_list(saved.get("signed_in")):
                return 0
        # With one organization ever, a record that can't be read changes nothing.
        chat = chat_organization(harness, session_id, strict=_several_ever(harness))
        if chat.refusal:
            return _refuse_call(chat.refusal)
        mcp_url = chat.url
        if called is None:
            return _refuse_call(
                f"This chat uses {chat.names[0]} ({_slug(mcp_url)}) for Lorebay, not {server}. "
                f"Tell your person once, then use {chat.names[0]}. "
                "Another organization needs its own message, from its Agents page."
            )
        # Codex keeps an open chat's connection through a switch, so its calls reach the chat's organization.
        if harness == "claude" and not _same_organization(called, mcp_url):
            return _refuse_call(_other_organization_line(_slug(mcp_url), _slug(called)))
    if not mcp_url or not session_id:
        return 0
    tool_input = _parse_tool_input(payload.get("tool_input"))
    if tool_input is None:
        if harness == "antigravity":
            return 0
        raise ValueError("tool_input is not an object")

    # Codex takes a changed call only with "allow"; the hook never approves a call.
    if harness == "codex":
        return 0
    # Claude's auto mode can refuse a hook-rewritten call without "allow", so give the ID to retry with.
    if harness == "claude" and payload.get("permission_mode") == "auto":
        if tool in SIGN_IN_TOOLS or tool_input.get("session_id") == session_id:
            return 0
        return _refuse_call(
            f"This Lorebay call did not run — retry it with session_id set to {json.dumps(session_id)}."
        )

    updated = dict(tool_input)
    if updated.get("session_id") != session_id:
        updated["session_id"] = session_id
    if not _nonempty_str(updated.get("agent_id")):
        paths = state_paths(harness)
        if tool_name.endswith("__get_session_start"):
            bound_agent = _take_session_agent(paths, session_id, mcp_url)
        else:
            sessions_doc = read_json(paths["sessions"])
            sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
            entry = sessions.get(session_id)
            bound_agent = (
                _nonempty_str(entry.get("agent_id"))
                if isinstance(entry, dict) and _same_organization(entry.get("server"), mcp_url)
                else None
            )
        if bound_agent:
            updated["agent_id"] = bound_agent
    if updated == tool_input:
        return 0

    if harness == "antigravity":
        # Antigravity merges top-level keys only: the general form needs its whole `Arguments` object back.
        changed = {key: value for key, value in updated.items() if tool_input.get(key) != value}
        overwrite = {"Arguments": updated} if payload.get("general_call") else changed
        # With no `decision`, Antigravity runs its own permission checks.
        _answer_antigravity({"overwrite": overwrite})
        return 0

    hook_specific = {"hookEventName": "PreToolUse", "updatedInput": updated}
    sys.stdout.write(json.dumps({"hookSpecificOutput": hook_specific}, separators=(",", ":")) + "\n")
    return 0


def _record_non_lorebay_tool_use(paths: dict[str, Path], session_id: str, mcp_url: str) -> None:
    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    entry = sessions.get(session_id)
    if not isinstance(entry, dict) or not _same_organization(entry.get("server"), mcp_url):
        return
    tasks = entry.get("tasks")
    if not isinstance(tasks, dict) or not tasks:
        return
    if all(isinstance(rec, dict) and rec.get("needs_checkpoint") is True for rec in tasks.values()):
        return

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        sess = current.get(session_id)
        if not isinstance(sess, dict) or not _same_organization(sess.get("server"), mcp_url):
            return doc
        sess_tasks = sess.get("tasks")
        if not isinstance(sess_tasks, dict) or not sess_tasks:
            return doc
        if all(isinstance(rec, dict) and rec.get("needs_checkpoint") is True for rec in sess_tasks.values()):
            return doc
        now = time.time()
        next_tasks = {
            tid: (
                {**rec, "needs_checkpoint": True, "dirty_at": now}
                if isinstance(rec, dict)
                else {"needs_checkpoint": True, "dirty_at": now}
            )
            for tid, rec in sess_tasks.items()
        }
        updated = dict(sess)
        updated["tasks"] = next_tasks
        current[session_id] = updated
        return _sessions_doc(doc, current)

    update_json_file(paths["sessions"], mutate)


def _record_user_question_answer(paths: dict[str, Path], session_id: str, mcp_url: str) -> None:
    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    entry = sessions.get(session_id)
    if not isinstance(entry, dict) or not _same_organization(entry.get("server"), mcp_url):
        return
    awaiting = entry.get("awaiting_agent_prompt")
    if not isinstance(awaiting, int) or isinstance(awaiting, bool):
        return
    if entry.get("user_answered_agent_prompt") is True:
        return

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        sess = current.get(session_id)
        if not isinstance(sess, dict) or not _same_organization(sess.get("server"), mcp_url):
            return doc
        live_awaiting = sess.get("awaiting_agent_prompt")
        if not isinstance(live_awaiting, int) or isinstance(live_awaiting, bool):
            return doc
        if sess.get("user_answered_agent_prompt") is True:
            return doc
        updated = dict(sess)
        updated["user_answered_agent_prompt"] = True
        updated["updated_at"] = time.time()
        current[session_id] = updated
        return _sessions_doc(doc, current)

    update_json_file(paths["sessions"], mutate)


def handle_post_tool_use(payload: dict[str, Any]) -> int:
    harness = detect_harness()
    if not harness:
        return 0
    tool_name = payload.get("tool_name")
    if not isinstance(tool_name, str) or not tool_name:
        return 0

    session_id = _nonempty_str(payload.get("session_id") or payload.get("thread_id"))
    chat = chat_organization(harness, session_id)
    mcp_url, names = chat.url, list(chat.names)
    target = extract_namespace(mcp_url) if mcp_url else None
    if not target:
        return 0
    paths = state_paths(harness)

    if _is_tool_of(tool_name, names):
        raw_cwd = payload.get("cwd")
        fallback_cwd = os.path.realpath(raw_cwd if isinstance(raw_cwd, str) and raw_cwd else os.getcwd())
        _record_lorebay_tool_use(tool_name, payload, session_id, fallback_cwd, target.slug, mcp_url, paths)
        renewal_entry = _read_renewal_entry(paths["renewal"], mcp_url)
        current_sid: str | None = None
        if renewal_entry and _nonempty_str(renewal_entry.get("token")):
            access_token = read_access_token(harness, mcp_url)
            current_sid = _jwt_claim(access_token, "sid") if access_token else None
        if not _renewal_matches_sid(renewal_entry, current_sid):
            _maybe_spawn_mint_renewal_token(harness, paths, mcp_url, expected_sid=current_sid)
    elif session_id:
        _record_non_lorebay_tool_use(paths, session_id, mcp_url)
        if tool_name in USER_QUESTION_TOOLS:
            _record_user_question_answer(paths, session_id, mcp_url)
    if session_id:
        _maybe_spawn_renewal(harness, paths, session_id, mcp_url)
    return 0


_STATUS_REACHED_RE = re.compile(
    r"has not reached Lorebay yet|reached Lorebay (?:at \d{1,2}:\d{2} [AP]M|\d{4}-\d{2}-\d{2} \d{1,2}:\d{2} [AP]M)"
)
_CLAUDE_COMMAND_NAME_RE = re.compile(r"<command-name>\s*([^<\s]+)\s*</command-name>", re.IGNORECASE)
_CODEX_TOOL_RESPONSE_TYPES = frozenset(
    {"function_call", "custom_tool_call", "mcp_tool_call", "web_search_call", "local_shell_call"}
)
_CODEX_TOOL_EVENT_TYPES = frozenset({"exec_command_begin", "mcp_tool_call_begin"})


def _matches_status_reply(text: str, mcp_url: str) -> bool:
    candidate = text.strip()
    if len(candidate) >= 2 and candidate.startswith("`") and candidate.endswith("`"):
        candidate = candidate[1:-1].strip()
    if candidate.startswith("Lorebay status: "):
        candidate = candidate[len("Lorebay status: "):].strip()
    if not candidate or "\n" in candidate or "\r" in candidate:
        return False
    if candidate in {
        "Usage: /lorebay:status",
        "Usage: $lorebay:status",
    }:
        return True
    parts = candidate.split(" · ")
    if len(parts) != 6 or any(not part.strip() for part in parts):
        return False
    if parts[3] != _server_display(mcp_url):
        return False
    saved_ok = parts[4] == "no saved choice" or parts[4].startswith("saved for ")
    return saved_ok and bool(_STATUS_REACHED_RE.fullmatch(parts[5]))


def _is_claude_status_prompt(text: str) -> bool:
    if STATUS_CMD_RE.match(text):
        return True
    match = _CLAUDE_COMMAND_NAME_RE.search(text)
    return bool(match and match.group(1).lower() in {"/lorebay:status", "lorebay:status"})


def _inspect_transcript_status_turn(transcript_path: str, last_assistant_message: str | None) -> bool | None:
    try:
        lines = Path(transcript_path).read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return None
    saw_turn = False
    is_status = False
    has_tool_call = False
    assistant_messages: list[str] = []
    for raw_line in lines:
        if not raw_line.strip():
            continue
        try:
            entry = json.loads(raw_line)
        except ValueError:
            continue
        if not isinstance(entry, dict):
            continue
        etype = entry.get("type")
        if etype == "user" and not entry.get("isMeta"):
            msg = entry.get("message")
            content = msg.get("content") if isinstance(msg, dict) else None
            if isinstance(content, list) and any(
                isinstance(block, dict) and block.get("type") == "tool_result" for block in content
            ):
                continue
            text = content if isinstance(content, str) else (
                "\n".join(
                    block["text"]
                    for block in content
                    if isinstance(block, dict) and block.get("type") == "text" and isinstance(block.get("text"), str)
                )
                if isinstance(content, list)
                else ""
            )
            saw_turn = True
            is_status = _is_claude_status_prompt(text)
            has_tool_call = False
            assistant_messages = []
        elif etype == "assistant":
            msg = entry.get("message")
            content = msg.get("content") if isinstance(msg, dict) else None
            if isinstance(content, list):
                msg_texts: list[str] = []
                for block in content:
                    if not isinstance(block, dict):
                        continue
                    if block.get("type") == "tool_use":
                        has_tool_call = True
                    elif block.get("type") == "text" and isinstance(block.get("text"), str):
                        msg_texts.append(block["text"])
                joined = "\n".join(msg_texts).strip()
                if joined:
                    assistant_messages.append(joined)
        elif etype == "event_msg" and isinstance(entry.get("payload"), dict):
            ev = entry["payload"]
            ptype = ev.get("type")
            if ptype in {"turn_started", "task_started", "user_message"}:
                saw_turn = True
                is_status = ptype == "user_message" and isinstance(ev.get("message"), str) and bool(
                    STATUS_CMD_RE.match(ev["message"])
                )
                has_tool_call = False
                assistant_messages = []
            elif ptype in _CODEX_TOOL_EVENT_TYPES:
                has_tool_call = True
            elif ptype == "agent_message" and isinstance(ev.get("message"), str):
                joined = ev["message"].strip()
                if joined:
                    assistant_messages.append(joined)
        elif etype == "response_item" and isinstance(entry.get("payload"), dict):
            rp = entry["payload"]
            rtype = rp.get("type")
            if rtype in _CODEX_TOOL_RESPONSE_TYPES:
                has_tool_call = True
            elif rtype == "message" and isinstance(rp.get("content"), list):
                role = rp.get("role")
                if role == "developer":
                    meta = rp.get("internal_chat_message_metadata_passthrough")
                    kinds = meta.get("content_item_kinds") if isinstance(meta, dict) else None
                    if isinstance(kinds, list) and "hooks.additional_context" in kinds:
                        ctx_text = "\n".join(
                            part["text"]
                            for part in rp["content"]
                            if isinstance(part, dict) and isinstance(part.get("text"), str)
                        )
                        if ctx_text.startswith("Lorebay status: "):
                            is_status = True
                elif role == "assistant":
                    joined = "\n".join(
                        part["text"]
                        for part in rp["content"]
                        if isinstance(part, dict) and isinstance(part.get("text"), str)
                    ).strip()
                    if joined:
                        assistant_messages.append(joined)
    if not saw_turn:
        return None
    if isinstance(last_assistant_message, str) and last_assistant_message.strip():
        # Ignore a lagging transcript that has not flushed the turn matching Stop's last_assistant_message.
        if not assistant_messages or assistant_messages[-1] != last_assistant_message.strip():
            return None
    return is_status and not has_tool_call


def _is_status_only_turn(payload: dict[str, Any], mcp_url: str) -> bool:
    # agy's Stop has neither the last message nor a transcript this reads, only the turn's prompt.
    prompt = payload.get("prompt")
    if isinstance(prompt, str) and STATUS_CMD_RE.match(prompt):
        return True
    last_msg = payload.get("last_assistant_message")
    last_text = last_msg if isinstance(last_msg, str) else None
    raw_transcript = payload.get("transcript_path")
    if isinstance(raw_transcript, str) and raw_transcript.strip():
        verdict = _inspect_transcript_status_turn(raw_transcript.strip(), last_text)
        if verdict is not None:
            return verdict
    if last_text is not None:
        return _matches_status_reply(last_text, mcp_url)
    return False


def handle_stop(payload: dict[str, Any]) -> int:
    if payload.get("stop_hook_active") is True:
        return 0
    ctx = _session_hook_context(payload)
    if ctx is None:
        return 0
    harness, mcp_url, _namespace, session_id = ctx
    paths = state_paths(harness)
    if _circuit_open(paths["circuit"], mcp_url):
        return 0

    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    session_rec = sessions.get(session_id)
    if not isinstance(session_rec, dict) or not _same_organization(session_rec.get("server"), mcp_url):
        return 0
    tasks = session_rec.get("tasks")
    if not isinstance(tasks, dict) or not tasks:
        return 0

    deadline = _PROCESS_START + REQUEST_DEADLINE_SECONDS
    raw_cwd = session_rec.get("start_cwd")
    if not isinstance(raw_cwd, str) or not raw_cwd.strip():
        raw_cwd = payload.get("cwd")
    cwd = raw_cwd if isinstance(raw_cwd, str) and raw_cwd.strip() else os.getcwd()
    no_folder = payload.get("no_folder") is True
    if not no_folder and not _stop_reminder_enabled(read_json(paths["choices"]), cwd, deadline=deadline):
        return 0
    if _is_status_only_turn(payload, mcp_url):
        return 0

    raw_reminders = sessions_doc.get("stop_reminders")
    stop_reminders = raw_reminders if isinstance(raw_reminders, dict) else {}
    reminder_every = _read_hook_limits(paths["discovery"], mcp_url)["reminder_every"]
    server_prefix = f"{mcp_url}|"
    now = time.time()

    def _touched_key(item: tuple[str, Any]) -> float:
        rec = item[1]
        ts = rec.get("touched_at") if isinstance(rec, dict) else None
        return float(ts) if isinstance(ts, (int, float)) and not isinstance(ts, bool) else 0.0

    reminded: list[tuple[str, str]] = []
    for tid, rec in sorted(tasks.items(), key=_touched_key, reverse=True):
        if not isinstance(tid, str) or not isinstance(rec, dict):
            continue
        if rec.get("state") == "waiting" or rec.get("needs_checkpoint") is not True:
            continue
        cooldown_key = f"{server_prefix}{tid}"
        last_reminded = stop_reminders.get(cooldown_key)
        if (
            isinstance(last_reminded, (int, float))
            and not isinstance(last_reminded, bool)
            and now - float(last_reminded) < reminder_every
        ):
            continue
        key = _clean_line(_nonempty_str(rec.get("key")) or "")
        if not key:
            continue
        since_ts = rec.get("checkpoint_at") or rec.get("acquired_at") or rec.get("touched_at") or now
        if not isinstance(since_ts, (int, float)) or isinstance(since_ts, bool):
            since_ts = now
        clock = f"{_format_clock(time.gmtime(float(since_ts)))} UTC"
        reminded.append((tid, f"{key} has no checkpoint since {clock}."))

    if not reminded:
        return 0

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        existing_rem = doc.get("stop_reminders") if isinstance(doc.get("stop_reminders"), dict) else {}
        next_rem = {
            k: float(v)
            for k, v in existing_rem.items()
            if isinstance(k, str)
            and isinstance(v, (int, float))
            and not isinstance(v, bool)
            and (not k.startswith(server_prefix) or now - float(v) < reminder_every)
        }
        for tid, _line in reminded:
            next_rem[f"{server_prefix}{tid}"] = now
        next_doc = dict(doc)
        next_doc["stop_reminders"] = next_rem
        return _sessions_doc(next_doc, current)

    update_json_file(paths["sessions"], mutate)
    reason = "\n".join(line for _, line in reminded)
    if harness == "antigravity":
        _answer_antigravity({"decision": "continue", "reason": reason})
        return 0
    sys.stdout.write(json.dumps({"decision": "block", "reason": reason}, separators=(",", ":")) + "\n")
    sys.stdout.flush()
    return 0


def _read_saved_result(conversation_id: str | None, step_idx: Any) -> str | None:
    """Antigravity cuts a result over 10 KB and saves the whole one in the calling conversation's own folder."""
    plugin_data = _antigravity_plugin_data()
    if plugin_data is None or type(step_idx) is not int or step_idx < 0:
        return None
    fd = -1
    try:
        # The path is built only from checked parts, never from text a result or the payload names.
        if str(uuid.UUID(conversation_id)) != conversation_id:
            return None
        # Each part opens from the folder before it without following links, so none can be swapped after a check.
        fd = os.open(plugin_data.parents[1], os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        for folder in ("brain", conversation_id, ".system_generated", "steps", str(step_idx)):
            parent, fd = fd, os.open(folder, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=fd)
            os.close(parent)
        parent, fd = fd, os.open("output.txt", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd)
        os.close(parent)
        found = os.fstat(fd)
        if not stat.S_ISREG(found.st_mode) or found.st_uid != os.geteuid():
            return None
        with os.fdopen(fd, "rb", closefd=False) as handle:
            # One byte past the cap shows a file that is too large, even one still growing.
            raw = handle.read(SAVED_RESULT_MAX_BYTES + 1)
        return raw.decode("utf-8") if len(raw) <= SAVED_RESULT_MAX_BYTES else None
    except (OSError, TypeError, ValueError):
        return None
    finally:
        if fd >= 0:
            os.close(fd)


def _swap_prompt_note(session_id: str | None, note: str | None) -> str | None:
    """Sets the session record's hash of a prompt agy may repeat, and returns the one it replaces."""
    sessions_path = state_paths("antigravity")["sessions"]
    sessions = read_json(sessions_path).get("sessions")
    seen = sessions.get(session_id) if isinstance(sessions, dict) else None
    if not isinstance(seen, dict) or seen.get("repeatable_prompt") == note:
        return None
    replaced: list[str] = []

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        replaced.clear()
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        entry = current.get(session_id)
        if not isinstance(entry, dict) or entry.get("repeatable_prompt") == note:
            return doc
        if previous := _nonempty_str(entry.get("repeatable_prompt")):
            replaced.append(previous)
        updated = {k: v for k, v in entry.items() if k != "repeatable_prompt"}
        if note:
            updated["repeatable_prompt"] = note
        current[session_id] = updated
        return _sessions_doc(doc, current)

    update_json_file(sessions_path, mutate)
    return replaced[0] if replaced else None


def _from_antigravity(mode: str, payload: dict[str, Any]) -> dict[str, Any] | None:
    """Antigravity's input under the names the handlers read; None when the hook has nothing to do."""
    # The desktop app and the IDE load the plugin too, but only agy's data folder counts.
    if _antigravity_plugin_data() is None:
        return None
    conversation = _nonempty_str(payload.get("conversationId"))
    root = _nonempty_str(payload.get("rootConversationId")) or conversation
    # A subagent starts, prompts and ends no session of its own; its calls are the main conversation's.
    if mode in {"session-start", "user-prompt-submit", "stop"} and conversation != root:
        return None
    number = payload.get("invocationNum")
    # agy asks before every model call; only a turn's first one is the person's prompt.
    if mode == "user-prompt-submit" and (type(number) is not int or number != 0):
        return None
    prompt = payload.get("lastUserInput")
    digest = hashlib.sha256(prompt.encode("utf-8", "surrogatepass")).hexdigest() if isinstance(prompt, str) else None
    if mode == "stop":
        # While background work runs, agy can start a turn by itself that repeats this prompt.
        if payload.get("fullyIdle") is False:
            _swap_prompt_note(root, digest)
        elif payload.get("fullyIdle") is True:
            _swap_prompt_note(root, None)
        # A cancel or an error is no stop to hold.
        if payload.get("terminationReason") != "NO_TOOL_CALL":
            return None
    if mode == "user-prompt-submit" and (noted := _swap_prompt_note(root, None)) and noted == digest:
        return None
    workspaces = payload.get("workspacePaths")
    first = workspaces[0] if isinstance(workspaces, list) and workspaces else None
    folder = _nonempty_str(payload.get("cwd")) or _nonempty_str(first)

    call = payload.get("toolCall") if isinstance(payload.get("toolCall"), dict) else {}
    args = call.get("args") if isinstance(call.get("args"), dict) else {}
    name = _nonempty_str(call.get("name")) or ""
    general = name == "call_mcp_tool"
    if general and args.get("ServerName") == "lorebay" and (tool := _nonempty_str(args.get("ToolName"))):
        name, args = f"mcp__lorebay__{tool}", args.get("Arguments")
    elif name.startswith("mcp_lorebay_") and name != "mcp_lorebay_":
        name = "mcp__lorebay__" + name.removeprefix("mcp_lorebay_")
    elif name == "ask_question":
        name = "AskUserQuestion"

    result = None if payload.get("error") else payload.get("result")
    if mode == "post-tool-use" and isinstance(result, str) and name.startswith("mcp__lorebay__"):
        try:
            json.loads(result)
        except ValueError:
            result = _read_saved_result(conversation, payload.get("stepIdx"))
    return {
        "session_id": root,
        # Hooks run inside the plugin's folder, so the handlers must never fall back to the current one.
        "cwd": folder or payload.get("artifactDirectoryPath"),
        "no_folder": folder is None,
        "prompt": prompt,
        "stop_hook_active": payload.get("continuationActive"),
        "tool_name": name,
        "tool_input": args,
        "tool_response": result,
        "general_call": general,
    }


PLUGIN_REPO = "https://github.com/lorebayai/lorebay"
PLUGIN_REPO_URLS = frozenset({PLUGIN_REPO, f"{PLUGIN_REPO}.git"})
PLUGIN_GITHUB_SLUG = "lorebayai/lorebay"
PLUGIN_REF_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._/-]*$")
COMMIT_REF_RE = re.compile(r"^[0-9a-fA-F]{40}$")
PLUGIN_VERSION_RE = re.compile(r"^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+(\d{12})\.[0-9a-f]+)?$")
CLAUDE_VERSION_RE = re.compile(r"(\d+)\.(\d+)\.(\d+)")
MIN_CLAUDE_COMMIT_PIN_VERSION = (2, 1, 324)
SESSION_META_MAX_BYTES = 4 * 1024 * 1024
CLAUDE_TOO_OLD_LINE = "Your Claude Code is too old for this plugin. Update Claude Code, then ask me again."
PLUGIN_CHANGED_LINE = "Lorebay's plugin settings changed since I asked, so nothing was updated. The old plugin still works."
PLUGIN_NOT_UPDATED_LINE = "Lorebay's plugin wasn't updated; the old plugin still works."
PLUGIN_UPDATED_LINE = "Updated Lorebay's plugin; it starts with your next chat."


class _UpdateCancelled(BaseException):
    pass


def _valid_plugin_ref(raw: Any) -> bool:
    return (
        isinstance(raw, str)
        and bool(PLUGIN_REF_RE.fullmatch(raw))
        and ".." not in raw
        and "//" not in raw
        and not raw.startswith("refs/")
        and not raw.endswith(("/", "."))
    )


def _plugin_version_key(raw: Any) -> tuple[int, int, int, int, tuple[tuple[int, int | str], ...], int] | None:
    if not isinstance(raw, str):
        return None
    match = PLUGIN_VERSION_RE.fullmatch(raw)
    if not match:
        return None
    major, minor, patch = int(match.group(1)), int(match.group(2)), int(match.group(3))
    pre = match.group(4)
    stamp = int(match.group(5)) if match.group(5) else 0
    if pre:
        pre_parts = tuple((0, int(part)) if part.isdigit() else (1, part) for part in pre.split("."))
        return (major, minor, patch, 0, pre_parts, stamp)
    return (major, minor, patch, 1, (), stamp)


def _own_plugin_version() -> str | None:
    manifest = read_json(Path(__file__).resolve().parent.parent / ".claude-plugin" / "plugin.json")
    return _nonempty_str(manifest.get("version"))


def _person_may_be_there(harness: str, payload: dict[str, Any]) -> bool:
    # The CLI treats any presence of this variable as an unattended run.
    if "LOREBAY_RUN_CREDENTIAL" in os.environ:
        return False
    if harness == "claude":
        attended = os.environ.get("CLAUDE_CODE_SESSION_ATTENDED")
        if attended == "0":
            return False
        if not attended and os.environ.get("CLAUDE_CODE_ENTRYPOINT", "").startswith("sdk-"):
            return False
        return True
    if harness == "codex":
        transcript_path = _nonempty_str(payload.get("transcript_path"))
        if not transcript_path:
            return True
        try:
            with open(transcript_path, "rb") as handle:
                first_line = handle.readline(SESSION_META_MAX_BYTES + 1)
            if not first_line or len(first_line) > SESSION_META_MAX_BYTES:
                return True
            entry = json.loads(first_line.decode("utf-8", errors="replace"))
        except (OSError, ValueError):
            return True
        if isinstance(entry, dict) and entry.get("type") == "session_meta":
            meta = entry.get("payload")
            source = meta.get("source") if isinstance(meta, dict) else None
            if not isinstance(source, str) or source in {"exec", "mcp"}:
                return False
        return True
    return False


def _plugins_dir(harness: str) -> Path:
    if harness == "claude":
        raw_cache = os.environ.get("CLAUDE_CODE_PLUGIN_CACHE_DIR", "").strip()
        return Path(raw_cache) if raw_cache else claude_config_dir() / "plugins"
    return codex_home() / "plugins"


def _claude_source_ref(source: Any) -> str | None:
    if not isinstance(source, dict):
        return None
    kind = source.get("source")
    if kind == "git":
        url = source.get("url")
        if not isinstance(url, str) or url not in PLUGIN_REPO_URLS:
            return None
    elif kind == "github":
        repo = source.get("repo")
        if not isinstance(repo, str) or repo != PLUGIN_GITHUB_SLUG:
            return None
    else:
        return None
    ref = source.get("ref", "main")
    return ref if isinstance(ref, str) else None


def _claude_marketplace_ref(plugins_dir: Path) -> str | None:
    marketplace = read_json(plugins_dir / "known_marketplaces.json").get("lorebay")
    ref = _claude_source_ref(marketplace.get("source")) if isinstance(marketplace, dict) else None
    return ref if ref is not None and _valid_plugin_ref(ref) else None


def _installed_ref(harness: str) -> str | None:
    if harness not in {"claude", "codex"}:
        return None
    plugins_dir = _plugins_dir(harness)
    script_path = Path(__file__).resolve()
    cache_root = (plugins_dir / "cache" / "lorebay").resolve()
    if not script_path.is_relative_to(cache_root):
        return None
    if harness == "claude":
        installed = read_json(plugins_dir / "installed_plugins.json").get("plugins")
        entries = installed.get("lorebay@lorebay") if isinstance(installed, dict) else None
        if not isinstance(entries, list) or not entries:
            return None
        if not all(isinstance(item, dict) and item.get("scope") == "user" for item in entries):
            return None
        return _claude_marketplace_ref(plugins_dir)
    else:
        marketplaces = _read_codex_config().get("marketplaces")
        lorebay = marketplaces.get("lorebay") if isinstance(marketplaces, dict) else None
        if not isinstance(lorebay, dict):
            return None
        if lorebay.get("source_type") != "git" or lorebay.get("source") not in PLUGIN_REPO_URLS:
            return None
        raw_ref = lorebay.get("ref")
    if raw_ref is None:
        return "main"
    return raw_ref if isinstance(raw_ref, str) else None


def _claim_plugin_offer(offer_path: Path, server_version: str) -> bool:
    own_key = _plugin_version_key(_own_plugin_version())
    server_key = _plugin_version_key(server_version)
    if own_key is None or server_key is None or server_key <= own_key:
        return False
    try:
        offer_path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        lock_path = offer_path.with_suffix(".lock")
        fd = os.open(lock_path, os.O_CREAT | os.O_RDWR, 0o600)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            doc, _mode, exists = _read_strict_json_object(offer_path)
            if exists:
                if doc is None:
                    return False
                offered_key = _plugin_version_key(doc.get("offered"))
                if offered_key is None or own_key < offered_key:
                    return False
            _replace_json_file(offer_path, {"offered": server_version})
            return True
        finally:
            try:
                fcntl.flock(fd, fcntl.LOCK_UN)
            finally:
                os.close(fd)
    except (OSError, ValueError):
        return False


def _update_plugin_command(harness: str, installed_ref: str, server_ref: str) -> str:
    run_sh = shlex.quote(str(Path(__file__).resolve().parent / "run.sh"))
    command = f"{run_sh} update-plugin {harness} {shlex.quote(installed_ref)} {shlex.quote(server_ref)}"
    if harness == "codex":
        codex_env = os.environ.get("CODEX_HOME", "").strip()
        if codex_env:
            command = f"env CODEX_HOME={shlex.quote(os.path.abspath(codex_env))} {command}"
    return command


def _maybe_plugin_offer(
    harness: str,
    payload: dict[str, Any],
    body: dict[str, Any],
    paths: dict[str, Path],
) -> str | None:
    server_plugin = body.get("plugin")
    if not isinstance(server_plugin, dict):
        return None
    server_version = server_plugin.get("version")
    server_ref = server_plugin.get("ref")
    if not isinstance(server_version, str) or not isinstance(server_ref, str):
        return None
    if not _person_may_be_there(harness, payload):
        return None
    installed_ref = _installed_ref(harness)
    if installed_ref is None:
        return None
    if harness == "codex" and installed_ref == "main" and server_ref == "main":
        return None
    if not _valid_plugin_ref(installed_ref) or not _valid_plugin_ref(server_ref):
        return None
    if harness == "claude":
        settings_path = (claude_config_dir() / "settings.json").resolve()
        settings = _read_claude_settings(settings_path)
        if settings is None:
            return None
        _, marketplaces, _ = settings
        entry = marketplaces.get("lorebay")
        if entry is not None and _claude_source_ref(entry.get("source")) != installed_ref:
            return None
    if harness == "codex" and server_ref != installed_ref:
        try:
            config_text = (codex_home() / "config.toml").resolve().read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            return None
        if _replace_codex_marketplace_ref(config_text, server_ref) is None:
            return None
    if not _claim_plugin_offer(paths["plugin_offer"], server_version):
        return None
    question = (
        "A newer Lorebay plugin is ready; shall I update it?"
        if server_ref == installed_ref
        else "A newer Lorebay plugin is ready; shall I update it and move your settings to its new version?"
    )
    command = _update_plugin_command(harness, installed_ref, server_ref)
    return (
        "Tell your person once, in one sentence, in their language, after any job they gave you:\n"
        f'"{question}"\n'
        f"Run nothing without a clear yes. After a yes, run `{command}` and tell them what it printed. "
        "If it is refused, don't try another way; say it wasn't updated. "
        "If they say no or don't answer, go on and don't ask again."
    )


def _write_atomic_bytes(path: Path, data: bytes, mode: int | None) -> None:
    tmp_fd, tmp_name = tempfile.mkstemp(prefix=f".{path.name}.", suffix=".tmp", dir=path.parent)
    try:
        os.chmod(tmp_name, mode if mode is not None else 0o600)
        with os.fdopen(tmp_fd, "wb") as handle:
            handle.write(data)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp_name, path)
    except Exception:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise


def _read_strict_json_object(path: Path) -> tuple[dict[str, Any] | None, int | None, bool]:
    try:
        mode = stat.S_IMODE(path.stat().st_mode)
    except OSError as exc:
        if exc.errno == errno.ENOENT:
            return {}, None, False
        return None, None, True
    try:
        parsed = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None, None, True
    if not isinstance(parsed, dict):
        return None, mode, True
    return parsed, mode, True


def _run_plugin_cli(args: list[str]) -> bool:
    try:
        proc = subprocess.run(
            args,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        return False
    return proc.returncode == 0


def _check_claude_commit_pin_version(claude_bin: str) -> str:
    try:
        proc = subprocess.run(
            [claude_bin, "--version"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        return "error"
    if proc.returncode != 0:
        return "error"
    output = proc.stdout.decode("utf-8", errors="replace") if proc.stdout else ""
    match = CLAUDE_VERSION_RE.search(output)
    if not match:
        return "error"
    return "ok" if tuple(int(part) for part in match.groups()) >= MIN_CLAUDE_COMMIT_PIN_VERSION else "too_old"


@contextmanager
def _sigterm_as_cancel():
    def _on_term(_signum: int, _frame: Any) -> None:
        raise _UpdateCancelled()

    prev = signal.signal(signal.SIGTERM, _on_term)
    try:
        yield
    finally:
        signal.signal(signal.SIGTERM, prev)


def _read_claude_settings(
    settings_path: Path,
) -> tuple[dict[str, Any], dict[str, Any], int | None] | None:
    data, mode, _ = _read_strict_json_object(settings_path)
    if data is None:
        return None
    marketplaces = data.get("extraKnownMarketplaces", {})
    if not isinstance(marketplaces, dict):
        return None
    if "lorebay" in marketplaces and not isinstance(marketplaces["lorebay"], dict):
        return None
    return data, marketplaces, mode


def _write_claude_settings(
    settings_path: Path, data: dict[str, Any], marketplaces: dict[str, Any], mode: int | None,
) -> None:
    updated = {**data, "extraKnownMarketplaces": marketplaces}
    _write_atomic_bytes(settings_path, (json.dumps(updated, indent=2) + "\n").encode("utf-8"), mode)


def _restore_claude_marketplace(settings_path: Path, saved: dict[str, Any], cache_ref: str | None) -> None:
    settings = _read_claude_settings(settings_path)
    if settings is None:
        return
    data, marketplaces, mode = settings
    current = marketplaces.get("lorebay")
    if current is None:
        source = saved["source"]
        if cache_ref is not None and _claude_source_ref(source) != cache_ref:
            source = {**source, "ref": cache_ref}
        marketplaces["lorebay"] = {**saved, "source": source}
    elif cache_ref is not None and _claude_source_ref(current.get("source")) == cache_ref:
        missing = {key: value for key, value in saved.items() if key not in current}
        if not missing:
            return
        marketplaces["lorebay"] = {**current, **missing}
    else:
        return
    _write_claude_settings(settings_path, data, marketplaces, mode)


def _update_claude_plugin(
    claude_bin: str, settings_path: Path, old_ref: str, new_ref: str, *, refresh_marketplace: bool,
) -> int:
    settings = _read_claude_settings(settings_path)
    if settings is None:
        print(PLUGIN_NOT_UPDATED_LINE, flush=True)
        return 1
    data, marketplaces, mode = settings
    saved = marketplaces.get("lorebay")
    if saved is not None and _claude_source_ref(saved.get("source")) != old_ref:
        print(PLUGIN_CHANGED_LINE, flush=True)
        return 1

    update = [claude_bin, "plugin", "update", "lorebay@lorebay"]
    if old_ref == new_ref:
        marketplace_ok = not refresh_marketplace or _run_plugin_cli(
            [claude_bin, "plugin", "marketplace", "update", "lorebay"]
        )
    else:
        cancelled = False

        def defer_cancel(_signum: int, _frame: Any) -> None:
            nonlocal cancelled
            cancelled = True

        previous_handler = signal.signal(signal.SIGTERM, defer_cancel)
        try:
            try:
                if saved is not None:
                    del marketplaces["lorebay"]
                    _write_claude_settings(settings_path, data, marketplaces, mode)
                with _sigterm_as_cancel():
                    add_ok = not cancelled and _run_plugin_cli(
                        [claude_bin, "plugin", "marketplace", "add", f"{PLUGIN_REPO}.git#{new_ref}"]
                    )
            except (_UpdateCancelled, KeyboardInterrupt):
                add_ok = False

            # A failed add can still move the cache. A settings pin that disagrees prevents loading.
            cache_ref = _claude_marketplace_ref(_plugins_dir("claude"))
            if saved is not None:
                _restore_claude_marketplace(settings_path, saved, cache_ref)
            settings = _read_claude_settings(settings_path)
        finally:
            signal.signal(signal.SIGTERM, previous_handler)

        current = settings[1].get("lorebay") if settings is not None else None
        if settings is None or (
            current is not None and cache_ref is not None and _claude_source_ref(current.get("source")) != cache_ref
        ):
            print(PLUGIN_CHANGED_LINE, flush=True)
            return 1
        marketplace_ok = not cancelled and add_ok and cache_ref == new_ref

    ok = marketplace_ok and _installed_ref("claude") == new_ref and _run_plugin_cli(update)
    print(PLUGIN_UPDATED_LINE if ok else PLUGIN_NOT_UPDATED_LINE, flush=True)
    return 0 if ok else 1


def _read_toml_key_token(text: str, pos: int) -> tuple[str, int] | None:
    length = len(text)
    while pos < length and text[pos] in " \t":
        pos += 1
    if pos >= length:
        return None
    if text[pos] == '"':
        pos += 1
        chars: list[str] = []
        while pos < length:
            ch = text[pos]
            if ch == "\\":
                if pos + 1 >= length:
                    return None
                chars.append(text[pos + 1])
                pos += 2
            elif ch == '"':
                return "".join(chars), pos + 1
            else:
                chars.append(ch)
                pos += 1
        return None
    if text[pos] == "'":
        end = text.find("'", pos + 1)
        if end == -1:
            return None
        return text[pos + 1 : end], end + 1
    start = pos
    while pos < length and (text[pos].isalnum() or text[pos] in "_-"):
        pos += 1
    return (text[start:pos], pos) if pos > start else None


def _parse_toml_table_header(line: str) -> list[str] | None:
    stripped = line.lstrip(" \t")
    if not stripped.startswith("[") or stripped.startswith("[["):
        return None
    pos = 1
    parts: list[str] = []
    while True:
        tok = _read_toml_key_token(stripped, pos)
        if tok is None:
            return None
        key, pos = tok
        parts.append(key)
        while pos < len(stripped) and stripped[pos] in " \t":
            pos += 1
        if pos >= len(stripped):
            return None
        if stripped[pos] == ".":
            pos += 1
            continue
        if stripped[pos] == "]":
            tail = stripped[pos + 1 :].lstrip(" \t")
            return parts if (not tail or tail.startswith("#")) else None
        return None


def _split_toml_ref_line(line: str) -> tuple[str, str, str] | None:
    body = line.rstrip("\r\n")
    ending = line[len(body) :]
    tok = _read_toml_key_token(body, 0)
    if tok is None or tok[0] != "ref":
        return None
    pos = tok[1]
    while pos < len(body) and body[pos] in " \t":
        pos += 1
    if pos >= len(body) or body[pos] != "=":
        return None
    pos += 1
    while pos < len(body) and body[pos] in " \t":
        pos += 1
    if pos >= len(body) or body[pos] not in ('"', "'"):
        return None
    if body[pos : pos + 3] in ('"""', "'''"):
        return None
    quote = body[pos]
    prefix = body[:pos]
    pos += 1
    while pos < len(body):
        ch = body[pos]
        if quote == '"' and ch == "\\":
            pos += 2
            continue
        if ch == quote:
            rest = body[pos + 1 :]
            trimmed = rest.lstrip(" \t")
            if trimmed and not trimmed.startswith("#"):
                return None
            return prefix, rest, ending
        pos += 1
    return None


def _locate_codex_lorebay_table(lines: list[str]) -> tuple[int, int, list[int]] | None:
    headers = [idx for idx, line in enumerate(lines) if _parse_toml_table_header(line.rstrip("\r\n")) == ["marketplaces", "lorebay"]]
    if len(headers) != 1:
        return None
    header_idx = headers[0]
    end_idx = len(lines)
    for idx in range(header_idx + 1, len(lines)):
        if re.match(r"^[ \t]*\[", lines[idx]):
            end_idx = idx
            break
    ref_lines = [idx for idx in range(header_idx + 1, end_idx) if _split_toml_ref_line(lines[idx]) is not None]
    if len(ref_lines) > 1:
        return None
    return header_idx, end_idx, ref_lines


def _replace_codex_marketplace_ref(original_text: str, new_ref: str) -> str | None:
    try:
        old_doc = tomllib.loads(original_text)
    except tomllib.TOMLDecodeError:
        return None
    marketplaces = old_doc.get("marketplaces")
    lorebay = marketplaces.get("lorebay") if isinstance(marketplaces, dict) else None
    if not isinstance(lorebay, dict):
        return None

    lines = original_text.splitlines(keepends=True)
    found = _locate_codex_lorebay_table(lines)
    if found is None:
        return None
    header_idx, _end_idx, ref_lines = found
    if "ref" in lorebay and not ref_lines:
        return None
    if ref_lines:
        ref_idx = ref_lines[0]
        parts = _split_toml_ref_line(lines[ref_idx])
        if parts is None:
            return None
        prefix, rest, ending = parts
        lines[ref_idx] = f'{prefix}"{new_ref}"{rest}{ending}'
    else:
        header_raw = lines[header_idx]
        header_body = header_raw.rstrip("\r\n")
        nl = header_raw[len(header_body) :] or "\n"
        lines[header_idx] = f"{header_body}{nl}"
        lines.insert(header_idx + 1, f'ref = "{new_ref}"{nl}')
    updated_text = "".join(lines)
    try:
        new_doc = tomllib.loads(updated_text)
    except tomllib.TOMLDecodeError:
        return None
    expected = copy.deepcopy(old_doc)
    expected["marketplaces"]["lorebay"]["ref"] = new_ref
    return updated_text if new_doc == expected else None


def _restore_codex_marketplace_ref(current_text: str, set_ref: str, old_ref: str, had_ref: bool) -> str | None:
    try:
        current_doc = tomllib.loads(current_text)
    except tomllib.TOMLDecodeError:
        return None
    marketplaces = current_doc.get("marketplaces")
    lorebay = marketplaces.get("lorebay") if isinstance(marketplaces, dict) else None
    if not isinstance(lorebay, dict):
        return None
    if lorebay.get("ref") != set_ref:
        return current_text
    if had_ref:
        return _replace_codex_marketplace_ref(current_text, old_ref)
    lines = current_text.splitlines(keepends=True)
    found = _locate_codex_lorebay_table(lines)
    if found is None or len(found[2]) != 1:
        return None
    del lines[found[2][0]]
    updated_text = "".join(lines)
    try:
        new_doc = tomllib.loads(updated_text)
    except tomllib.TOMLDecodeError:
        return None
    expected = copy.deepcopy(current_doc)
    expected["marketplaces"]["lorebay"].pop("ref", None)
    return updated_text if new_doc == expected else None


def _rollback_codex_config(
    config_path: Path,
    written_bytes: bytes,
    original_bytes: bytes,
    new_ref: str,
    old_ref: str,
    had_ref: bool,
) -> bool:
    try:
        current_mode = stat.S_IMODE(config_path.stat().st_mode)
        current_bytes = config_path.read_bytes()
    except OSError:
        return False
    if current_bytes == written_bytes:
        try:
            _write_atomic_bytes(config_path, original_bytes, current_mode)
            return config_path.read_bytes() == original_bytes
        except OSError:
            return False
    try:
        current_text = current_bytes.decode("utf-8")
    except UnicodeDecodeError:
        return False
    reverted = _restore_codex_marketplace_ref(current_text, new_ref, old_ref, had_ref)
    if reverted is None:
        return False
    if reverted == current_text:
        return True
    reverted_bytes = reverted.encode("utf-8")
    try:
        _write_atomic_bytes(config_path, reverted_bytes, current_mode)
        return config_path.read_bytes() == reverted_bytes
    except OSError:
        return False


def _recovery_failed_line(target: Path) -> str:
    return f"Lorebay's plugin wasn't updated and its saved settings could not be restored automatically ({target})."


def _update_codex_plugin(codex_bin: str, old_ref: str, new_ref: str) -> int:
    if new_ref == old_ref:
        ok = _run_plugin_cli([codex_bin, "plugin", "marketplace", "upgrade", "lorebay"])
        print(PLUGIN_UPDATED_LINE if ok else PLUGIN_NOT_UPDATED_LINE, flush=True)
        return 0 if ok else 1

    config_path = (codex_home() / "config.toml").resolve()
    try:
        mode = stat.S_IMODE(config_path.stat().st_mode)
        original_bytes = config_path.read_bytes()
        original_text = original_bytes.decode("utf-8")
        old_doc = tomllib.loads(original_text)
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError):
        print(PLUGIN_NOT_UPDATED_LINE, flush=True)
        return 1
    had_ref = "ref" in old_doc.get("marketplaces", {}).get("lorebay", {})
    updated_text = _replace_codex_marketplace_ref(original_text, new_ref)
    if updated_text is None:
        print(PLUGIN_NOT_UPDATED_LINE, flush=True)
        return 1
    written_bytes = updated_text.encode("utf-8")
    try:
        _write_atomic_bytes(config_path, written_bytes, mode)
    except OSError:
        print(PLUGIN_NOT_UPDATED_LINE, flush=True)
        return 1
    try:
        with _sigterm_as_cancel():
            ok = _run_plugin_cli([codex_bin, "plugin", "marketplace", "upgrade", "lorebay"])
    except BaseException as exc:
        rolled_back = _rollback_codex_config(config_path, written_bytes, original_bytes, new_ref, old_ref, had_ref)
        if isinstance(exc, (_UpdateCancelled, KeyboardInterrupt)):
            print(PLUGIN_NOT_UPDATED_LINE if rolled_back else _recovery_failed_line(config_path), flush=True)
            return 1
        raise
    if not ok:
        rolled_back = _rollback_codex_config(config_path, written_bytes, original_bytes, new_ref, old_ref, had_ref)
        print(PLUGIN_NOT_UPDATED_LINE if rolled_back else _recovery_failed_line(config_path), flush=True)
        return 1
    print(PLUGIN_UPDATED_LINE, flush=True)
    return 0


def handle_update_plugin(harness: str, expected_old_ref: str, new_ref: str) -> int:
    if harness not in {"claude", "codex"}:
        print(PLUGIN_NOT_UPDATED_LINE, flush=True)
        return 1
    old_ref = _installed_ref(harness)
    if old_ref is None or not _valid_plugin_ref(old_ref) or not _valid_plugin_ref(expected_old_ref) or not _valid_plugin_ref(new_ref):
        print(PLUGIN_NOT_UPDATED_LINE, flush=True)
        return 1
    if old_ref != expected_old_ref and (harness != "claude" or old_ref != new_ref):
        print(PLUGIN_CHANGED_LINE, flush=True)
        return 1
    cli_bin = shutil.which(harness)
    if not cli_bin:
        print(PLUGIN_NOT_UPDATED_LINE, flush=True)
        return 1
    if harness == "claude":
        settings_file = claude_config_dir() / "settings.json"
        settings_path = settings_file.resolve()
        if COMMIT_REF_RE.fullmatch(new_ref):
            if _read_claude_settings(settings_path) is None:
                print(PLUGIN_NOT_UPDATED_LINE, flush=True)
                return 1
            version_check = _check_claude_commit_pin_version(cli_bin)
            if version_check == "too_old":
                print(CLAUDE_TOO_OLD_LINE, flush=True)
                return 1
            if version_check != "ok":
                print(PLUGIN_NOT_UPDATED_LINE, flush=True)
                return 1
            old_ref = _installed_ref(harness)
            if old_ref is None or not _valid_plugin_ref(old_ref):
                print(PLUGIN_NOT_UPDATED_LINE, flush=True)
                return 1
            if old_ref not in {expected_old_ref, new_ref} or settings_file.resolve() != settings_path:
                print(PLUGIN_CHANGED_LINE, flush=True)
                return 1
        return _update_claude_plugin(
            cli_bin, settings_path, old_ref, new_ref, refresh_marketplace=expected_old_ref == new_ref,
        )
    return _update_codex_plugin(cli_bin, old_ref, new_ref)


def _run_mode(mode: str, payload: dict[str, Any]) -> int:
    if mode == "session-start":
        return handle_session_start(payload)
    if mode == "user-prompt-submit":
        return handle_user_prompt_submit(payload)
    if mode == "pre-tool-use":
        return handle_pre_tool_use(payload)
    if mode == "post-tool-use":
        return handle_post_tool_use(payload)
    if mode == "stop":
        return handle_stop(payload)
    return 0


def _failed_status() -> int:
    """What a hook that couldn't do its work exits with: run.sh refuses a call on a failed check."""
    # Antigravity passes its name after the mode, and takes no refusal from a failed hook.
    return CHECK_FAILED_STATUS if sys.argv[1:] == ["pre-tool-use"] else 0


def main() -> int:
    if len(sys.argv) < 2:
        return 0
    mode = sys.argv[1]
    if mode == "use":
        if len(sys.argv) < 4:
            return 0
        answer, status = _use_answer(sys.argv[2], sys.argv[3], " ".join(sys.argv[4:]))
        print(answer)
        return status
    if mode == "renew-session":
        if len(sys.argv) < 5:
            return 0
        return handle_renew_session(sys.argv[2], sys.argv[3], sys.argv[4])
    if mode == "mint-renewal-token":
        if len(sys.argv) < 4:
            return 0
        return handle_mint_renewal_token(sys.argv[2], sys.argv[3])
    if mode == "agent-sign-in":
        if len(sys.argv) < 5:
            return 0
        return handle_agent_sign_in(sys.argv[2], sys.argv[3], sys.argv[4])
    if mode == "update-plugin":
        if len(sys.argv) < 5:
            print(PLUGIN_NOT_UPDATED_LINE, flush=True)
            return 1
        try:
            return handle_update_plugin(sys.argv[2], sys.argv[3], sys.argv[4])
        except Exception:
            print(PLUGIN_NOT_UPDATED_LINE, flush=True)
            return 1
    failed = _failed_status()
    raw = sys.stdin.read()
    if not raw.strip():
        return failed
    try:
        payload = json.loads(raw)
    except ValueError:
        return failed
    if not isinstance(payload, dict):
        return failed
    if not _is_antigravity_hook():
        return _run_mode(mode, payload)
    translated = _from_antigravity(mode, payload)
    if translated is not None:
        _run_mode(mode, translated)
    if not _wrote_output:
        _answer_antigravity({})
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except SystemExit:
        raise
    except Exception:
        raise SystemExit(_failed_status())
