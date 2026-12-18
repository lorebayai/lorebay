#!/usr/bin/env python3
import sys

if sys.version_info < (3, 11):
    raise SystemExit(0)

from collections.abc import Callable
from contextlib import contextmanager
import base64
import ctypes
from datetime import datetime
import fcntl
import hashlib
import http.client
import json
import math
import os
from pathlib import Path
import re
import signal
import ssl
import subprocess
import tempfile
import time

_PROCESS_START = time.monotonic()

import tomllib
from typing import Any
import urllib.error
import urllib.parse
import urllib.request

# Keep below the 3s hook timeout so timeouts always exit 0 and trip backoff cleanly.
REQUEST_DEADLINE_SECONDS = 2.5
BACKOFF_SECONDS = 60.0
DISCOVERY_TTL_SECONDS = 3600.0
RENEWAL_INTERVAL_SECONDS = 300.0
# Exceeds REQUEST_DEADLINE_SECONDS so parallel tool calls deduplicate without locking out a crashed worker.
RENEWAL_IN_FLIGHT_SECONDS = 10.0
MINT_IN_FLIGHT_SECONDS = 10.0
MAX_SESSIONS = 128
GIT_TIMEOUT_SECONDS = 0.5
STOP_REMINDER_COOLDOWN_SECONDS = 1800.0
LOOPBACK_HOSTS = frozenset({"localhost", "127.0.0.1", "::1"})
MCP_PROTOCOL_VERSION = "2026-07-28"
LOREBAY_TOOL_RE = re.compile(r"^mcp__.*lorebay__.*$")
STOP_REMINDER_CMD_RE = re.compile(r"^\s*[/$]lorebay:stop-reminder(?:\s+(.*?))?\s*$", re.IGNORECASE)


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
})
TASK_LEASE_TOOLS = WORK_TOOLS | frozenset({"upload_file", "link_file"})
ENDED_TASK_STATES = frozenset({"done", "failed", "canceled"})
HELD_TASK_STATES = frozenset({"working", "waiting"})
PRUNE_ERROR_CODES = frozenset({
    "task.state_invalid",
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
    "agent_id",
    "agent_name",
    "space_id",
    "space_slug",
    "tenant",
    "namespace",
    "tasks",
    "last_renewed_at",
    "renewal_in_flight_until",
    "renewal_cursor",
    "last_seen_arrival_id",
)
AGENT_SCOPED_FIELDS = ("agent_name", "space_id", "space_slug", "last_seen_arrival_id")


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


def extract_namespace(mcp_url: str) -> str | None:
    path = urllib.parse.urlsplit(mcp_url).path.rstrip("/")
    if not path:
        return None
    slug = path.rsplit("/", 1)[-1]
    return slug or None


def read_json(path: Path) -> dict[str, Any]:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def update_json_file(path: Path, mutator: Callable[[dict[str, Any]], dict[str, Any]]) -> dict[str, Any]:
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    lock_path = path.with_suffix(".lock")
    fd = os.open(lock_path, os.O_CREAT | os.O_RDWR, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        current = read_json(path)
        updated = mutator(current)
        tmp_fd, tmp_name = tempfile.mkstemp(prefix=f".{path.name}.", suffix=".tmp", dir=path.parent)
        try:
            os.chmod(tmp_name, 0o600)
            with os.fdopen(tmp_fd, "w", encoding="utf-8") as handle:
                json.dump(updated, handle, indent=2)
                handle.write("\n")
                handle.flush()
                os.fsync(handle.fileno())
            os.replace(tmp_name, path)
        except Exception:
            try:
                os.unlink(tmp_name)
            except OSError:
                pass
            raise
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


def _read_claude_mcp_url() -> str | None:
    env_url = _normalize_url(os.environ.get("CLAUDE_PLUGIN_OPTION_MCP_URL"))
    if env_url:
        return env_url
    settings = read_json(claude_config_dir() / "settings.json")
    configs = settings.get("pluginConfigs")
    if not isinstance(configs, dict):
        return None
    entry = configs.get("lorebay@lorebay")
    if not isinstance(entry, dict):
        for key, value in configs.items():
            if isinstance(key, str) and key.startswith("lorebay@") and isinstance(value, dict):
                entry = value
                break
    if not isinstance(entry, dict):
        return None
    options = entry.get("options")
    return _normalize_url(options.get("mcp_url")) if isinstance(options, dict) else None


def _read_codex_config() -> dict[str, Any]:
    path = codex_home() / "config.toml"
    try:
        with path.open("rb") as handle:
            data = tomllib.load(handle)
        return data if isinstance(data, dict) else {}
    except (OSError, tomllib.TOMLDecodeError):
        return {}


def _read_codex_mcp_url() -> str | None:
    servers = _read_codex_config().get("mcp_servers")
    if not isinstance(servers, dict):
        return None
    lorebay = servers.get("lorebay")
    return _normalize_url(lorebay.get("url")) if isinstance(lorebay, dict) else None


def _classify_plugin_path(path: Path, codex_dir: Path, claude_dir: Path) -> str | None:
    resolved = path.expanduser().resolve()
    if resolved.is_relative_to(codex_dir) or ".codex" in resolved.parts:
        return "codex"
    if resolved.is_relative_to(claude_dir) or ".claude" in resolved.parts:
        return "claude"
    return None


def detect_harness() -> str | None:
    if os.environ.get("CLAUDE_PLUGIN_OPTION_MCP_URL", "").strip():
        return "claude"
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
    if _read_claude_mcp_url():
        return "claude"
    if _read_codex_mcp_url():
        return "codex"
    return None


def state_paths(harness: str) -> dict[str, Path]:
    names = ("choices", "sessions", "circuit", "discovery", "renewal")
    if harness == "claude":
        plugin_data = os.environ.get("CLAUDE_PLUGIN_DATA", "").strip()
        if plugin_data:
            base = Path(plugin_data)
            return {name: base / f"{name}.json" for name in names}
        base = claude_config_dir()
    else:
        base = codex_home()
    return {name: base / f"lorebay-{name}.json" for name in names}


def read_mcp_url(harness: str) -> str | None:
    return _read_claude_mcp_url() if harness == "claude" else _read_codex_mcp_url()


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


def _entry_matches_server(key: str, entry: dict[str, Any], mcp_url: str) -> bool:
    for field in ("serverUrl", "server_url", "url"):
        val = _normalize_url(entry.get(field))
        if val:
            return val == mcp_url
    name = entry.get("serverName") or entry.get("server_name")
    if isinstance(name, str) and name in {"lorebay", "plugin:lorebay:lorebay"}:
        return True
    return key.startswith("lorebay|") or key.startswith("plugin:lorebay:lorebay|") or key == mcp_url


def _find_token_in_store(data: dict[str, Any], harness: str, mcp_url: str) -> str | None:
    if harness == "claude":
        oauth = data.get("mcpOAuth")
        if not isinstance(oauth, dict):
            return None
        items = oauth.items()
    else:
        items = data.items()
    for key, entry in items:
        if isinstance(key, str) and isinstance(entry, dict) and _entry_matches_server(key, entry, mcp_url):
            token = _extract_token_from_entry(entry)
            if token:
                return token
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


def read_access_token(harness: str, mcp_url: str) -> str | None:
    cred_path = (claude_config_dir() if harness == "claude" else codex_home()) / ".credentials.json"
    if cred_path.is_file():
        token = _find_token_in_store(read_json(cred_path), harness, mcp_url)
        if token:
            return token
    if sys.platform != "darwin":
        return None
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
            return None
        service = "Codex MCP Credentials"
    store = _read_mac_keychain_json(service)
    return _find_token_in_store(store, harness, mcp_url) if store else None


def build_ssl_context() -> ssl.SSLContext:
    for var in ("SSL_CERT_FILE", "CURL_CA_BUNDLE", "NODE_EXTRA_CA_CERTS", "CODEX_CA_CERTIFICATE"):
        cafile = os.environ.get(var, "").strip()
        if cafile and Path(cafile).is_file():
            return ssl.create_default_context(cafile=cafile)
    return ssl.create_default_context()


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
    request = urllib.request.Request(url, data=data, headers=headers or {}, method=method)
    try:
        with opener.open(request, timeout=max(0.1, timeout)) as response:
            body = response.read().decode("utf-8", errors="replace")
            try:
                parsed = json.loads(body)
            except ValueError:
                parsed = None
            return response.status, parsed if isinstance(parsed, dict) else None
    except urllib.error.HTTPError as err:
        body = err.read().decode("utf-8", errors="replace")
        try:
            parsed = json.loads(body)
        except ValueError:
            parsed = None
        return err.code, parsed if isinstance(parsed, dict) else None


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


def discover_api_base(
    mcp_url: str,
    discovery_path: Path,
    deadline: float,
    ssl_ctx: ssl.SSLContext,
) -> tuple[str | None, bool]:
    now = time.time()
    cache = read_json(discovery_path).get("servers", {})
    if isinstance(cache, dict):
        cached = cache.get(mcp_url)
        if isinstance(cached, dict):
            base = _normalize_url(cached.get("api_base"))
            expires_at = cached.get("expires_at", 0)
            if base and is_allowed_url(base) and isinstance(expires_at, (int, float)) and expires_at > now:
                return base, False

    parts = urllib.parse.urlsplit(mcp_url)
    origin = f"{parts.scheme}://{parts.netloc}"
    path = parts.path.rstrip("/")
    candidates = [
        (f"{origin}/.well-known/oauth-protected-resource{path}", "authorization_servers"),
        (f"{origin}/v1/discovery", "bases"),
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
            def save_cache(data: dict[str, Any]) -> dict[str, Any]:
                servers = data.get("servers")
                if not isinstance(servers, dict):
                    servers = {}
                servers[mcp_url] = {"api_base": api_base, "expires_at": time.time() + DISCOVERY_TTL_SECONDS}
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


def longest_folder_match(
    folders: dict[str, Any],
    real_cwd: str,
    min_root: str | None = None,
) -> tuple[str, dict[str, Any]] | None:
    target = Path(real_cwd)
    boundary = Path(min_root) if min_root else None
    best: tuple[int, str, dict[str, Any]] | None = None
    for raw_key, entry in folders.items():
        if not isinstance(raw_key, str) or not raw_key.strip() or not isinstance(entry, dict):
            continue
        folder = Path(os.path.realpath(raw_key))
        if boundary is not None and folder != boundary and boundary not in folder.parents:
            continue
        if target == folder or folder in target.parents:
            depth = len(folder.parts)
            if best is None or depth > best[0]:
                best = (depth, raw_key, entry)
    return (best[1], best[2]) if best else None


def _find_repo_entry(repos: dict[str, Any], repo_root: str) -> tuple[str, dict[str, Any]] | None:
    direct = repos.get(repo_root)
    if isinstance(direct, dict):
        return repo_root, direct
    for raw_key, candidate in repos.items():
        if (
            isinstance(raw_key, str)
            and raw_key.strip()
            and isinstance(candidate, dict)
            and os.path.realpath(raw_key) == repo_root
        ):
            return raw_key, candidate
    return None


def _git_locations_for_cwd(real_cwd: str, deadline: float | None = None) -> tuple[str, str] | None:
    if deadline is None:
        return git_locations(real_cwd)
    remaining = deadline - time.monotonic()
    if remaining <= 0.05:
        return None
    return git_locations(real_cwd, timeout=min(GIT_TIMEOUT_SECONDS, remaining))


def resolve_saved_choice(
    choices: dict[str, Any],
    real_cwd: str,
    mcp_url: str,
    deadline: float | None = None,
) -> dict[str, Any] | None:
    git_loc = _git_locations_for_cwd(real_cwd, deadline=deadline)
    repo_root, worktree_root = git_loc if git_loc else (None, None)

    folders = choices.get("folders")
    if isinstance(folders, dict):
        saved_folders = {
            k: v for k, v in folders.items() if isinstance(v, dict) and _normalize_url(v.get("server"))
        }
        matched = longest_folder_match(saved_folders, real_cwd, min_root=worktree_root)
        if matched is not None:
            entry = matched[1]
            return entry if _normalize_url(entry.get("server")) == mcp_url else None
    repos = choices.get("repositories")
    if repo_root and isinstance(repos, dict):
        found = _find_repo_entry(repos, repo_root)
        if found is not None and _normalize_url(found[1].get("server")) == mcp_url:
            return found[1]
    return None


def prune_sessions(sessions: dict[str, Any]) -> dict[str, Any]:
    items = [(k, v) for k, v in sessions.items() if isinstance(k, str) and isinstance(v, dict)]
    if len(items) <= MAX_SESSIONS:
        return dict(items)
    items.sort(key=lambda pair: float(pair[1].get("updated_at", 0)), reverse=True)
    return dict(items[:MAX_SESSIONS])


def _sessions_doc(doc: dict[str, Any], current: dict[str, Any]) -> dict[str, Any]:
    return {**doc, "version": 1, "sessions": prune_sessions(current)}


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
    prefix = "/" if harness == "claude" else "$"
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


def _emit_hook_context(event_name: str, text: str) -> int:
    payload = {
        "hookSpecificOutput": {
            "hookEventName": event_name,
            "additionalContext": text,
        }
    }
    sys.stdout.write(json.dumps(payload, separators=(",", ":")) + "\n")
    sys.stdout.flush()
    return 0


def _session_hook_context(payload: dict[str, Any]) -> tuple[str, str, str, str] | None:
    harness = detect_harness()
    if not harness:
        return None
    mcp_url = read_mcp_url(harness)
    if not mcp_url or not is_allowed_url(mcp_url):
        return None
    namespace = extract_namespace(mcp_url)
    session_id = _nonempty_str(payload.get("session_id") or payload.get("thread_id"))
    if not namespace or not session_id:
        return None
    return harness, mcp_url, namespace, session_id


def _problem_detail(status: int, body: dict[str, Any] | None) -> str:
    detail = body.get("detail") if isinstance(body, dict) and isinstance(body.get("detail"), str) else None
    return detail or f"Lorebay returned HTTP {status}."


def _get_api_json(
    mcp_url: str,
    paths: dict[str, Path],
    token: str,
    deadline: float,
    build_url: Callable[[str], str],
) -> tuple[int, dict[str, Any] | None] | None:
    remaining = deadline - time.monotonic()
    if remaining <= 0.05:
        _trip_circuit(paths["circuit"], mcp_url)
        return None

    ssl_ctx = build_ssl_context()
    try:
        with _alarm_budget(remaining):
            api_base, discovery_failed = discover_api_base(mcp_url, paths["discovery"], deadline, ssl_ctx)
            if not api_base:
                if discovery_failed:
                    _trip_circuit(paths["circuit"], mcp_url)
                return None

            remaining = deadline - time.monotonic()
            if remaining <= 0.05:
                _trip_circuit(paths["circuit"], mcp_url)
                return None

            try:
                status, body = http_get_json(
                    build_url(api_base),
                    remaining,
                    {"Authorization": f"Bearer {token}", "Accept": "application/json"},
                    ssl_ctx,
                )
            except (OSError, TimeoutError, urllib.error.URLError, http.client.HTTPException):
                _trip_circuit(paths["circuit"], mcp_url)
                return None
    except _DeadlineExceeded:
        _trip_circuit(paths["circuit"], mcp_url)
        return None

    if status >= 500:
        _trip_circuit(paths["circuit"], mcp_url)
        return None
    return status, body


def _trip_circuit(circuit_path: Path, mcp_url: str) -> None:
    skip_until = time.time() + BACKOFF_SECONDS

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


def _format_session_start(session_id: str, data: dict[str, Any]) -> str:
    lines = [f"Lorebay session_id: {session_id}"]
    for key in ("notice", "text"):
        val = data.get(key)
        if isinstance(val, str) and val:
            lines.append(val)
    lines.append(json.dumps(data, separators=(",", ":")))
    return "\n".join(lines)


def handle_session_start(payload: dict[str, Any]) -> int:
    ctx = _session_hook_context(payload)
    if ctx is None:
        return 0
    harness, mcp_url, namespace, session_id = ctx
    raw_cwd = payload.get("cwd")
    real_cwd = os.path.realpath(raw_cwd if isinstance(raw_cwd, str) and raw_cwd else os.getcwd())
    source = payload.get("source") if isinstance(payload.get("source"), str) else "startup"
    paths = state_paths(harness)

    deadline = _PROCESS_START + REQUEST_DEADLINE_SECONDS
    # Resolve session binding before network checks so PostToolUse always has start_cwd.
    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    existing = sessions.get(session_id) if isinstance(sessions.get(session_id), dict) else None

    if source in {"resume", "compact"} and existing and _normalize_url(existing.get("server")) == mcp_url:
        raw_start = existing.get("start_cwd")
        start_cwd = os.path.realpath(raw_start) if isinstance(raw_start, str) and raw_start.strip() else real_cwd
        agent_id = existing.get("agent_id")
        space = existing.get("space_id") or existing.get("space_slug")
    else:
        start_cwd = real_cwd
        choice = resolve_saved_choice(read_json(paths["choices"]), start_cwd, mcp_url, deadline=deadline) or {}
        agent_id = choice.get("agent_id")
        space = choice.get("space_id") or choice.get("space_slug")

        def init_session(doc: dict[str, Any]) -> dict[str, Any]:
            current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
            entry = {
                "start_cwd": start_cwd,
                "agent_id": agent_id,
                "agent_name": choice.get("agent_name"),
                "space_id": choice.get("space_id"),
                "space_slug": choice.get("space_slug"),
                "tenant": choice.get("tenant") or namespace,
                "server": mcp_url,
                "updated_at": time.time(),
            }
            current[session_id] = {k: v for k, v in entry.items() if v is not None}
            return _sessions_doc(doc, current)

        update_json_file(paths["sessions"], init_session)

    if _circuit_open(paths["circuit"], mcp_url):
        return 0

    token = read_access_token(harness, mcp_url)
    if not token:
        return _emit_hook_context(
            "SessionStart",
            f"Lorebay session_id: {session_id}\nCall get_session_start over MCP to sign in or start your Lorebay session.",
        )

    params: dict[str, str] = {"session_id": session_id}
    if isinstance(agent_id, str) and agent_id:
        params["agent_id"] = agent_id
    if isinstance(space, str) and space:
        params["space"] = space
    response = _get_api_json(
        mcp_url,
        paths,
        token,
        deadline,
        lambda api_base: (
            f"{api_base}/v1/namespaces/{urllib.parse.quote(namespace, safe='')}"
            f"/session-start?{urllib.parse.urlencode(params)}"
        ),
    )
    if response is None:
        return 0
    status, body = response

    if status == 401:
        return _emit_hook_context(
            "SessionStart",
            f"Lorebay session_id: {session_id}\nLorebay sign-in expired or unauthorized; call get_session_start over MCP.",
        )
    if status in {403, 404}:
        return _emit_hook_context(
            "SessionStart",
            f"Lorebay session_id: {session_id}\n{_problem_detail(status, body)}",
        )
    if status != 200 or not isinstance(body, dict):
        return 0

    fields = _extract_fields("get_session_start", {}, body, None)
    if fields is None:
        space_obj = body.get("space") if isinstance(body.get("space"), dict) else {}
        fields = {}
        if isinstance(space_obj.get("id"), str) and space_obj["id"]:
            fields["space_id"] = space_obj["id"]
        if isinstance(space_obj.get("slug"), str) and space_obj["slug"]:
            fields["space_slug"] = space_obj["slug"]

    def update_session(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        entry = current.get(session_id) if isinstance(current.get(session_id), dict) else {}
        updated = _merge_entry(entry, fields, namespace, mcp_url)
        raw_start = entry.get("start_cwd") if _normalize_url(entry.get("server")) == mcp_url else None
        updated["start_cwd"] = raw_start if isinstance(raw_start, str) and raw_start.strip() else start_cwd
        updated["updated_at"] = time.time()
        current[session_id] = updated
        return _sessions_doc(doc, current)

    update_json_file(paths["sessions"], update_session)
    _emit_hook_context("SessionStart", _format_session_start(session_id, body))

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
                        namespace,
                        mcp_url,
                        token,
                        paths["renewal"],
                        deadline,
                        ssl_ctx,
                        fallback_sid=current_sid,
                    )
                elif discovery_failed:
                    _trip_circuit(paths["circuit"], mcp_url)
        except _DeadlineExceeded:
            pass
    return 0


def _arrival_text_line(item: dict[str, Any], agent_name: str) -> str:
    words = item.get("words")
    if isinstance(words, str) and words:
        return words
    count = item.get("count")
    if isinstance(count, int) and not isinstance(count, bool):
        if count == 1:
            return f"1 request waits on you in a space {agent_name} hasn't joined."
        return f"{count} requests wait on you in spaces {agent_name} hasn't joined."
    return _nonempty_str(item.get("kind")) or "arrival"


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
        if not isinstance(entry, dict) or _normalize_url(entry.get("server")) != mcp_url:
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


def handle_user_prompt_submit(payload: dict[str, Any]) -> int:
    prompt = payload.get("prompt")
    match = STOP_REMINDER_CMD_RE.match(prompt) if isinstance(prompt, str) else None
    if match:
        harness = detect_harness()
        if not harness:
            return 0
        raw_cwd = payload.get("cwd")
        cwd = raw_cwd if isinstance(raw_cwd, str) and raw_cwd else os.getcwd()
        line = _set_stop_reminder(state_paths(harness), cwd, match.group(1), harness)
        return _emit_hook_context(
            "UserPromptSubmit",
            f"Lorebay stop-reminder: {line}\nRepeat that single line verbatim and make no tool calls.",
        )

    ctx = _session_hook_context(payload)
    if ctx is None:
        return 0
    harness, mcp_url, namespace, session_id = ctx
    paths = state_paths(harness)

    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    session_rec = sessions.get(session_id)
    if not isinstance(session_rec, dict) or _normalize_url(session_rec.get("server")) != mcp_url:
        return 0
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
    response = _get_api_json(
        mcp_url,
        paths,
        token,
        deadline,
        lambda api_base: (
            f"{api_base}/v1/namespaces/{urllib.parse.quote(namespace, safe='')}"
            f"/agents/{urllib.parse.quote(agent_id, safe='')}/arrivals?{urllib.parse.urlencode(params)}"
        ),
    )
    if response is None:
        return 0
    status, body = response

    if status == 401:
        return _emit_hook_context(
            "UserPromptSubmit",
            "Lorebay sign-in expired or unauthorized; call list_arrivals over MCP.",
        )
    if status in {403, 404}:
        return _emit_hook_context("UserPromptSubmit", _problem_detail(status, body))
    if status != 200 or not isinstance(body, dict):
        return 0

    raw_items = body.get("items")
    dict_items = [item for item in raw_items if isinstance(item, dict)] if isinstance(raw_items, list) else []
    if not dict_items:
        return 0

    agent_name = _nonempty_str(session_rec.get("agent_name")) or "this agent"
    # Flush stdout before updating last_seen_arrival_id so a timeout kill replays rather than loses items.
    _emit_hook_context("UserPromptSubmit", _format_arrivals(body, dict_items, agent_name))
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
    agent_id = agent_name = space_id = space_slug = None
    if bare_name == "join_space":
        if result.get("join") != "joined":
            return None
        agent = result.get("agent") if isinstance(result.get("agent"), dict) else {}
        admission = result.get("admission") if isinstance(result.get("admission"), dict) else {}
        agent_id, agent_name = agent.get("id"), agent.get("name")
        space_id = admission.get("space_id")
    elif bare_name == "create_space":
        space_wrap = result.get("space") if isinstance(result.get("space"), dict) else {}
        space_obj = space_wrap.get("space") if isinstance(space_wrap.get("space"), dict) else space_wrap
        ss = result.get("session_start") if isinstance(result.get("session_start"), dict) else {}
        agent = ss.get("agent") if isinstance(ss.get("agent"), dict) else {}
        agent_id, agent_name = agent.get("id"), agent.get("name")
        space_id, space_slug = space_obj.get("id"), space_obj.get("slug")
    elif bare_name == "get_session_start":
        agent = result.get("agent") if isinstance(result.get("agent"), dict) else {}
        space_obj = result.get("space") if isinstance(result.get("space"), dict) else {}
        agent_id, agent_name = agent.get("id"), agent.get("name")
        space_id, space_slug = space_obj.get("id"), space_obj.get("slug")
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
        if isinstance(tool_input.get("space_id"), str) and tool_input["space_id"].strip():
            space_id = tool_input["space_id"].strip()
        elif isinstance(result.get("space"), dict):
            space_id = result["space"].get("id")
            space_slug = result["space"].get("slug")
        elif isinstance(result.get("space_id"), str) and result["space_id"].strip():
            space_id = result["space_id"].strip()
        elif same_session_agent:
            space_id = session_rec.get("space_id")
            space_slug = session_rec.get("space_slug")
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
    return fields


def _merge_entry(entry: dict[str, Any], fields: dict[str, str], namespace: str, mcp_url: str) -> dict[str, Any]:
    merged = dict(entry)
    if _normalize_url(merged.get("server")) != mcp_url:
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
        if old_space_id != fields["space_id"] and "space_slug" not in fields:
            merged.pop("space_slug", None)
    if "space_slug" in fields:
        merged["space_slug"] = fields["space_slug"]
        if old_space_slug != fields["space_slug"] and "space_id" not in fields:
            merged.pop("space_id", None)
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
        if _normalize_url(other.get("server")) != mcp_url:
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
            if result.get("blocking") is True:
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

    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    session_rec = sessions.get(session_id) if (session_id and isinstance(sessions.get(session_id), dict)) else None
    active_session_rec = (
        session_rec if (session_rec and _normalize_url(session_rec.get("server")) == mcp_url) else None
    )
    raw_start = active_session_rec.get("start_cwd") if active_session_rec else None
    save_cwd = os.path.realpath(raw_start) if isinstance(raw_start, str) and raw_start.strip() else fallback_cwd

    fields = _extract_fields(bare_name, tool_input, result, active_session_rec)
    lease_change = _task_lease_change(bare_name, tool_input, result)
    if fields is None and lease_change is None:
        return

    if session_id:
        def update_session(doc: dict[str, Any]) -> dict[str, Any]:
            current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
            entry = current.get(session_id) if isinstance(current.get(session_id), dict) else {}
            if fields is not None:
                updated = _merge_entry(entry, fields, namespace, mcp_url)
            else:
                updated = dict(entry)
                if _normalize_url(updated.get("server")) != mcp_url:
                    for key in SERVER_SCOPED_FIELDS:
                        updated.pop(key, None)
                updated["tenant"] = namespace
                updated["server"] = mcp_url
            entry_start = entry.get("start_cwd") if _normalize_url(entry.get("server")) == mcp_url else None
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
            return _sessions_doc(doc, current)

        update_json_file(paths["sessions"], update_session)

    if fields is None:
        return

    git_loc = git_locations(save_cwd)
    repo_root, worktree_root = git_loc if git_loc else (None, None)

    def update_choices(doc: dict[str, Any]) -> dict[str, Any]:
        repos = doc.get("repositories") if isinstance(doc.get("repositories"), dict) else {}
        folders = doc.get("folders") if isinstance(doc.get("folders"), dict) else {}
        matched = longest_folder_match(folders, save_cwd, min_root=worktree_root)
        if matched is not None:
            folders[matched[0]] = _merge_entry(matched[1], fields, namespace, mcp_url)
        elif repo_root is None:
            folders[save_cwd] = _merge_entry({}, fields, namespace, mcp_url)
        else:
            found = _find_repo_entry(repos, repo_root)
            if found is not None:
                repo_key, existing = found
            else:
                repo_key, existing = repo_root, {}
            repos[repo_key] = _merge_entry(existing, fields, namespace, mcp_url)
        result_doc = dict(doc)
        result_doc["version"] = 1
        result_doc["repositories"] = repos
        result_doc["folders"] = folders
        return result_doc

    update_json_file(paths["choices"], update_choices)


def _renewal_due(entry: Any, mcp_url: str, now: float) -> bool:
    if not isinstance(entry, dict):
        return False
    if _normalize_url(entry.get("server")) != mcp_url:
        return False
    tasks = entry.get("tasks")
    if not isinstance(tasks, dict) or not tasks:
        return False
    last_renewed = entry.get("last_renewed_at")
    if isinstance(last_renewed, (int, float)) and now - float(last_renewed) < RENEWAL_INTERVAL_SECONDS:
        return False
    in_flight_until = entry.get("renewal_in_flight_until")
    if isinstance(in_flight_until, (int, float)) and now < float(in_flight_until):
        return False
    return True


def _finish_renewal(
    sessions_path: Path,
    session_id: str,
    mcp_url: str,
    *,
    advance_last_renewed: bool = False,
    pruned: set[str] | None = None,
    task_updates: dict[str, dict[str, Any]] | None = None,
    worker_started_at: float = 0.0,
    renewal_cursor: str | None = None,
    update_cursor: bool = False,
) -> None:
    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        entry = current.get(session_id)
        if not isinstance(entry, dict) or _normalize_url(entry.get("server")) != mcp_url:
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
            updated["last_renewed_at"] = now
            updated["updated_at"] = now
        current[session_id] = updated
        return _sessions_doc(doc, current)

    update_json_file(sessions_path, mutate)


def _maybe_spawn_renewal(harness: str, paths: dict[str, Path], session_id: str, mcp_url: str) -> None:
    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    if not _renewal_due(sessions.get(session_id), mcp_url, time.time()):
        return
    if _circuit_open(paths["circuit"], mcp_url):
        return

    claimed = {"ok": False}

    def claim_renewal(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        entry = current.get(session_id)
        now = time.time()
        if not _renewal_due(entry, mcp_url, now):
            return doc
        updated = dict(entry)
        updated["renewal_in_flight_until"] = now + RENEWAL_IN_FLIGHT_SECONDS
        updated["updated_at"] = now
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


def handle_mint_renewal_token(harness: str, mcp_url: str) -> int:
    if harness not in ("claude", "codex"):
        return 0
    normalized_url = _normalize_url(mcp_url)
    if not normalized_url or not is_allowed_url(normalized_url):
        return 0
    mcp_url = normalized_url
    namespace = extract_namespace(mcp_url)
    if not namespace:
        return 0
    paths = state_paths(harness)
    if _circuit_open(paths["circuit"], mcp_url):
        _clear_mint_in_flight(paths["renewal"], mcp_url)
        return 0
    access_token = read_access_token(harness, mcp_url)
    if not access_token:
        _clear_mint_in_flight(paths["renewal"], mcp_url)
        return 0
    fallback_sid = _jwt_claim(access_token, "sid")
    deadline = _PROCESS_START + REQUEST_DEADLINE_SECONDS
    ssl_ctx = build_ssl_context()
    network_failed = False
    try:
        with _alarm_budget(REQUEST_DEADLINE_SECONDS):
            api_base, discovery_failed = discover_api_base(mcp_url, paths["discovery"], deadline, ssl_ctx)
            if api_base:
                _, network_failed = _mint_renewal_token(
                    harness,
                    api_base,
                    namespace,
                    mcp_url,
                    access_token,
                    paths["renewal"],
                    deadline,
                    ssl_ctx,
                    fallback_sid=fallback_sid,
                )
            else:
                network_failed = discovery_failed
                _clear_mint_in_flight(paths["renewal"], mcp_url)
    except _DeadlineExceeded:
        network_failed = True
        _clear_mint_in_flight(paths["renewal"], mcp_url)
    if network_failed:
        _trip_circuit(paths["circuit"], mcp_url)
    return 0


def handle_renew_session(harness: str, session_id: str, mcp_url: str) -> int:
    if harness not in ("claude", "codex") or not isinstance(session_id, str) or not session_id.strip():
        return 0
    session_id = session_id.strip()
    normalized_url = _normalize_url(mcp_url)
    if not normalized_url or not is_allowed_url(normalized_url):
        return 0
    mcp_url = normalized_url
    namespace = extract_namespace(mcp_url)
    paths = state_paths(harness)
    if not namespace:
        _finish_renewal(paths["sessions"], session_id, mcp_url)
        return 0

    if _circuit_open(paths["circuit"], mcp_url):
        _finish_renewal(paths["sessions"], session_id, mcp_url)
        return 0

    worker_started_at = time.time()
    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    entry = sessions.get(session_id)
    if not isinstance(entry, dict) or _normalize_url(entry.get("server")) != mcp_url:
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

    pass_deadline = _PROCESS_START + RENEWAL_IN_FLIGHT_SECONDS
    ssl_ctx = build_ssl_context()
    discovery_deadline = min(pass_deadline, _PROCESS_START + REQUEST_DEADLINE_SECONDS)
    api_base: str | None = None
    discovery_failed = False
    try:
        with _alarm_budget(REQUEST_DEADLINE_SECONDS):
            api_base, discovery_failed = discover_api_base(mcp_url, paths["discovery"], discovery_deadline, ssl_ctx)
    except _DeadlineExceeded:
        discovery_failed = True
    if not api_base:
        if discovery_failed:
            _trip_circuit(paths["circuit"], mcp_url)
        _finish_renewal(paths["sessions"], session_id, mcp_url, advance_last_renewed=not discovery_failed)
        return 0

    renewal_entry = _read_renewal_entry(paths["renewal"], mcp_url)
    renewal_token = _nonempty_str(renewal_entry.get("token")) if renewal_entry else None
    renewal_sid = _nonempty_str(renewal_entry.get("sign_in_id")) if renewal_entry else None
    access_token = read_access_token(harness, mcp_url)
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
                            namespace,
                            mcp_url,
                            access_token,
                            paths["renewal"],
                            mint_deadline,
                            ssl_ctx,
                            fallback_sid=current_sid,
                        )
                except _DeadlineExceeded:
                    mint_failed = True
            updated_entry = _read_renewal_entry(paths["renewal"], mcp_url)
            renewal_sid = _nonempty_str(updated_entry.get("sign_in_id")) if updated_entry else None
        if not renewal_token:
            if mint_failed:
                _trip_circuit(paths["circuit"], mcp_url)
            _finish_renewal(paths["sessions"], session_id, mcp_url, advance_last_renewed=not mint_failed)
            return 0

    renew_url = f"{api_base}/v1/namespaces/{urllib.parse.quote(namespace, safe='')}/sign-ins/current/claim-renewals"
    pruned: set[str] = set()
    task_updates: dict[str, dict[str, Any]] = {}
    skipped_agents: set[str | None] = set()
    network_failed = False
    current_idx = 0
    failed_idx: int | None = None
    budget_idx: int | None = None
    retried_401 = False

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
                    namespace,
                    mcp_url,
                    access_token,
                    paths["renewal"],
                    mint_deadline,
                    ssl_ctx,
                    fallback_sid=current_sid,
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
                    elif claim.get("lapsed") is True:
                        # Same-session renewals within 24h return lapsed=false; true appears only for another holder.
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
        _trip_circuit(paths["circuit"], mcp_url)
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


def handle_pre_tool_use(payload: dict[str, Any]) -> int:
    harness = detect_harness()
    if not harness:
        return 0
    mcp_url = read_mcp_url(harness)
    if not mcp_url or not is_allowed_url(mcp_url):
        return 0
    tool_name = payload.get("tool_name")
    if not isinstance(tool_name, str) or not LOREBAY_TOOL_RE.match(tool_name):
        return 0
    session_id = _nonempty_str(payload.get("session_id") or payload.get("thread_id"))
    if not session_id:
        return 0
    tool_input = _parse_tool_input(payload.get("tool_input"))
    if tool_input is None:
        return 0

    updated = dict(tool_input)
    if updated.get("session_id") != session_id:
        updated["session_id"] = session_id
    if not _nonempty_str(updated.get("agent_id")):
        paths = state_paths(harness)
        sessions_doc = read_json(paths["sessions"])
        sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
        entry = sessions.get(session_id)
        if isinstance(entry, dict) and _normalize_url(entry.get("server")) == mcp_url:
            bound_agent = _nonempty_str(entry.get("agent_id"))
            if bound_agent:
                updated["agent_id"] = bound_agent
    if updated == tool_input:
        return 0

    hook_specific: dict[str, Any] = {
        "hookEventName": "PreToolUse",
        "updatedInput": updated,
    }
    if harness == "codex" or (harness == "claude" and payload.get("permission_mode") == "auto"):
        # Codex ignores updatedInput without permissionDecision (MCP approvals still prompt);
        # Claude auto mode refuses modified calls without it, while other Claude modes still prompt.
        hook_specific["permissionDecision"] = "allow"
    sys.stdout.write(json.dumps({"hookSpecificOutput": hook_specific}, separators=(",", ":")) + "\n")
    return 0


def _record_non_lorebay_tool_use(paths: dict[str, Path], session_id: str, mcp_url: str) -> None:
    sessions_doc = read_json(paths["sessions"])
    sessions = sessions_doc.get("sessions") if isinstance(sessions_doc.get("sessions"), dict) else {}
    entry = sessions.get(session_id)
    if not isinstance(entry, dict) or _normalize_url(entry.get("server")) != mcp_url:
        return
    tasks = entry.get("tasks")
    if not isinstance(tasks, dict) or not tasks:
        return
    if all(isinstance(rec, dict) and rec.get("needs_checkpoint") is True for rec in tasks.values()):
        return

    def mutate(doc: dict[str, Any]) -> dict[str, Any]:
        current = doc.get("sessions") if isinstance(doc.get("sessions"), dict) else {}
        sess = current.get(session_id)
        if not isinstance(sess, dict) or _normalize_url(sess.get("server")) != mcp_url:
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


def handle_post_tool_use(payload: dict[str, Any]) -> int:
    harness = detect_harness()
    if not harness:
        return 0
    mcp_url = read_mcp_url(harness)
    if not mcp_url or not is_allowed_url(mcp_url):
        return 0
    namespace = extract_namespace(mcp_url)
    if not namespace:
        return 0
    tool_name = payload.get("tool_name")
    if not isinstance(tool_name, str) or not tool_name:
        return 0

    session_id = _nonempty_str(payload.get("session_id") or payload.get("thread_id"))
    paths = state_paths(harness)

    if LOREBAY_TOOL_RE.match(tool_name):
        raw_cwd = payload.get("cwd")
        fallback_cwd = os.path.realpath(raw_cwd if isinstance(raw_cwd, str) and raw_cwd else os.getcwd())
        _record_lorebay_tool_use(tool_name, payload, session_id, fallback_cwd, namespace, mcp_url, paths)
        renewal_entry = _read_renewal_entry(paths["renewal"], mcp_url)
        current_sid: str | None = None
        if renewal_entry and _nonempty_str(renewal_entry.get("token")):
            access_token = read_access_token(harness, mcp_url)
            current_sid = _jwt_claim(access_token, "sid") if access_token else None
        if not _renewal_matches_sid(renewal_entry, current_sid):
            _maybe_spawn_mint_renewal_token(harness, paths, mcp_url, expected_sid=current_sid)
    elif session_id:
        _record_non_lorebay_tool_use(paths, session_id, mcp_url)
    if session_id:
        _maybe_spawn_renewal(harness, paths, session_id, mcp_url)
    return 0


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
    if not isinstance(session_rec, dict) or _normalize_url(session_rec.get("server")) != mcp_url:
        return 0
    tasks = session_rec.get("tasks")
    if not isinstance(tasks, dict) or not tasks:
        return 0

    deadline = _PROCESS_START + REQUEST_DEADLINE_SECONDS
    raw_cwd = session_rec.get("start_cwd")
    if not isinstance(raw_cwd, str) or not raw_cwd.strip():
        raw_cwd = payload.get("cwd")
    cwd = raw_cwd if isinstance(raw_cwd, str) and raw_cwd.strip() else os.getcwd()
    if not _stop_reminder_enabled(read_json(paths["choices"]), cwd, deadline=deadline):
        return 0

    raw_reminders = sessions_doc.get("stop_reminders")
    stop_reminders = raw_reminders if isinstance(raw_reminders, dict) else {}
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
        cooldown_key = f"{mcp_url}|{tid}"
        last_reminded = stop_reminders.get(cooldown_key)
        if (
            isinstance(last_reminded, (int, float))
            and not isinstance(last_reminded, bool)
            and now - float(last_reminded) < STOP_REMINDER_COOLDOWN_SECONDS
        ):
            continue
        key = _nonempty_str(rec.get("key"))
        if not key:
            continue
        since_ts = rec.get("checkpoint_at") or rec.get("acquired_at") or rec.get("touched_at") or now
        if not isinstance(since_ts, (int, float)) or isinstance(since_ts, bool):
            since_ts = now
        hh_mm = time.strftime("%H:%M", time.localtime(float(since_ts)))
        reminded.append((tid, f"{key} has no checkpoint since {hh_mm}."))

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
            and now - float(v) < STOP_REMINDER_COOLDOWN_SECONDS
        }
        for tid, _line in reminded:
            next_rem[f"{mcp_url}|{tid}"] = now
        next_doc = dict(doc)
        next_doc["stop_reminders"] = next_rem
        return _sessions_doc(next_doc, current)

    update_json_file(paths["sessions"], mutate)
    sys.stdout.write(
        json.dumps({"decision": "block", "reason": "\n".join(line for _, line in reminded)}, separators=(",", ":")) + "\n"
    )
    sys.stdout.flush()
    return 0


def main() -> int:
    if len(sys.argv) < 2:
        return 0
    mode = sys.argv[1]
    if mode == "renew-session":
        if len(sys.argv) < 5:
            return 0
        return handle_renew_session(sys.argv[2], sys.argv[3], sys.argv[4])
    if mode == "mint-renewal-token":
        if len(sys.argv) < 4:
            return 0
        return handle_mint_renewal_token(sys.argv[2], sys.argv[3])
    raw = sys.stdin.read()
    if not raw.strip():
        return 0
    try:
        payload = json.loads(raw)
    except ValueError:
        return 0
    if not isinstance(payload, dict):
        return 0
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


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except SystemExit:
        raise
    except Exception:
        raise SystemExit(0)
