import argparse
from contextlib import contextmanager
import fcntl
import ipaddress
import json
import os
import re
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import tomllib
import urllib.parse
import uuid
from pathlib import Path

from configuration import (
    TWO_ORGANIZATIONS, ConfigurationError, RunInterrupted, load_configuration, load_scenarios,
)
from harness import Harness, ModelUnavailable, sanitize, scrub
from server import managed_server, mcp_address

from callers import PersistentClients, home_leases, prepare_callers
from checks import Checks, expand, server_tools
from clients import require


# The plugin answers these commands itself and their skills tell the model to make no tool calls.
PLUGIN_COMMAND = re.compile(r"\{cmd_prefix\}lorebay:(?:choose|clear-choice|status|stop-reminder)(?:[ \t][^\n]*)?$")


def _disconnects_agent(step):
    return step.get("action", {}).get("cli", [])[:2] == ["agent", "disconnect"]


def write(path, value, clean):
    content = json.dumps(scrub(value, clean), indent=2) + "\n"
    with open(path, "x", opener=lambda name, flags: os.open(name, flags, 0o600)) as output:
        output.write(content)


def _git(repo, *args):
    subprocess.run(
        ["git", "-C", str(repo), *args],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def _write_agent_instructions(directory):
    (directory / "AGENTS.md").write_text("Project instructions.\n", encoding="utf-8")
    claude_md = directory / "CLAUDE.md"
    if claude_md.is_symlink() or claude_md.exists():
        claude_md.unlink()
    claude_md.symlink_to("AGENTS.md")


def _prepare_workdirs(directory, project, scenario, variables):
    repo_paths = []
    for repo in scenario.get("repos", []):
        repo_path = directory / repo
        repo_path.mkdir(mode=0o700, parents=True, exist_ok=True)
        _write_agent_instructions(repo_path)
        _git(repo_path, "init")
        _git(repo_path, "config", "user.email", "skill-suite@lorebay.example.com")
        _git(repo_path, "config", "user.name", "Skill Suite")
        _git(repo_path, "add", "AGENTS.md", "CLAUDE.md")
        _git(repo_path, "commit", "-m", "Initial instructions")
        variables[repo] = str(repo_path)
        repo_paths.append(repo_path)
    worktrees = scenario.get("worktrees", [])
    folders = scenario.get("folders", [])
    if not worktrees and not folders:
        return repo_paths
    _git(project, "init")
    _git(project, "config", "user.email", "skill-suite@lorebay.example.com")
    _git(project, "config", "user.name", "Skill Suite")
    _git(project, "add", "AGENTS.md", "CLAUDE.md")
    _git(project, "commit", "-m", "Initial instructions")
    for idx, wt in enumerate(worktrees):
        wt_path = directory / wt
        _git(project, "worktree", "add", str(wt_path), "-b", f"wt-{idx}")
        variables[wt] = str(wt_path)
    for folder in folders:
        folder_path = directory / folder
        folder_path.mkdir(mode=0o700, parents=True, exist_ok=True)
        variables[folder] = str(folder_path)
    return repo_paths


def _harness_dir(home):
    env = home["environment"]
    if home["harness"] == "claude":
        return Path(env.get("CLAUDE_CONFIG_DIR") or Path(env["HOME"]) / ".claude")
    if home["harness"] == "antigravity":
        return Path(env["HOME"]) / ".gemini" / "antigravity-cli" / "plugin_data" / "lorebay"
    return Path(env.get("CODEX_HOME") or Path(env["HOME"]) / ".codex")


def _state_files(home, kind):
    env = home["environment"]
    base = _harness_dir(home)
    if home["harness"] == "claude":
        candidates = []
        if env.get("CLAUDE_PLUGIN_DATA"):
            candidates.append(Path(env["CLAUDE_PLUGIN_DATA"]) / f"{kind}.json")
        candidates.extend(sorted((base / "plugins" / "data").glob(f"*/{kind}.json")))
        candidates.append(base / f"lorebay-{kind}.json")
        return [path for path in candidates if path.is_file()]
    if home["harness"] == "antigravity":
        path = base / f"{kind}.json"
        return [path] if path.is_file() else []
    path = base / f"lorebay-{kind}.json"
    return [path] if path.is_file() else []


def _default_choices_path(home):
    env = home.get("environment")
    if not isinstance(env, dict):
        return None
    if home.get("harness") == "claude" and env.get("CLAUDE_PLUGIN_DATA"):
        return Path(env["CLAUDE_PLUGIN_DATA"]) / "choices.json"
    if home.get("harness") == "antigravity":
        return _harness_dir(home) / "choices.json"
    return _harness_dir(home) / "lorebay-choices.json"


def _choice_files_for_seed(home):
    if not isinstance(home.get("environment"), dict):
        return []
    files = _state_files(home, "choices")
    if files:
        return files
    default = _default_choices_path(home)
    if default is None:
        return []
    default.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    default.write_text('{"version": 1, "repositories": {}, "folders": {}}\n', encoding="utf-8")
    return [default]


def _find_path_entry(mapping, target_key):
    direct = mapping.get(target_key)
    if isinstance(direct, dict):
        return direct
    return next(
        (v for k, v in mapping.items() if isinstance(v, dict) and os.path.realpath(k) == target_key),
        {},
    )


def _seed_choices(home, directory, home_name, project, repo_paths, space, space_id, namespace, mcp_url):
    choice_files = _choice_files_for_seed(home)
    if not choice_files:
        return
    setup_key = str((directory / f"setup-{home_name}").resolve())
    resolved_mcp = _configured_mcp_url(home, mcp_url)
    for choices_path in choice_files:
        try:
            doc = json.loads(choices_path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            doc = {}
        if not isinstance(doc, dict):
            doc = {}
        repos = doc.setdefault("repositories", {})
        folders = doc.setdefault("folders", {})
        setup_entry = _find_path_entry(folders, setup_key)
        if not setup_entry:
            setup_entry = next(
                (
                    v for v in (*folders.values(), *repos.values())
                    if isinstance(v, dict) and v.get("agent_name") == home.get("agent")
                ),
                {},
            )
        entry = {
            k: v for k, v in {
                "agent_id": setup_entry.get("agent_id"),
                "agent_name": setup_entry.get("agent_name") or home.get("agent"),
                "tenant": setup_entry.get("tenant") or namespace,
                "server": setup_entry.get("server") or resolved_mcp,
                "space_id": space_id,
                "space_slug": space,
                "confirmed": True,
            }.items() if v is not None and v != ""
        }
        if (project / ".git").exists():
            repos[str(project.resolve())] = dict(entry)
        else:
            folders[str(project.resolve())] = dict(entry)
        for repo_path in repo_paths:
            repos[str(repo_path.resolve())] = dict(entry)
        doc.setdefault("version", 1)
        choices_path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")


def _setup_folder_override(setup, home, project, namespace, mcp_url, variables):
    folder = Path(expand(setup["folder"], variables)).resolve()
    space = expand(setup["space"], variables)
    space_id = expand(setup["space_id"], variables)
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    _write_agent_instructions(folder)
    choice_files = _state_files(home, "choices")
    require(choice_files, "Expected choices file before subfolder override setup")
    repo_key = str(project.resolve())
    for choices_path in choice_files:
        doc = json.loads(choices_path.read_text(encoding="utf-8"))
        repos = doc.setdefault("repositories", {})
        folders = doc.setdefault("folders", {})
        repo_entry = _find_path_entry(repos, repo_key) or _find_path_entry(folders, repo_key)
        entry = {
            "agent_id": repo_entry.get("agent_id"),
            "agent_name": repo_entry.get("agent_name") or home.get("agent"),
            "tenant": repo_entry.get("tenant") or namespace,
            "server": repo_entry.get("server") or mcp_url,
            "space_id": space_id,
            "space_slug": space,
        }
        folders[str(folder)] = {k: v for k, v in entry.items() if v}
        choices_path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")


def _configured_mcp_url(home, default_mcp_url):
    env = home["environment"]
    default_mcp_url = default_mcp_url.strip().rstrip("/")
    if home["harness"] == "claude":
        cfg_path = Path(env.get("CLAUDE_CONFIG_DIR") or env["HOME"]) / ".claude.json"
        if cfg_path.is_file():
            servers = json.loads(cfg_path.read_text(encoding="utf-8")).get("mcpServers", {})
            # A home may connect a second organization; the ID that ends the address picks the suite's own.
            for name, entry in servers.items():
                url = str(entry.get("url") or "").strip().rstrip("/")
                if name.startswith("lorebay-") and url.rsplit("/", 1)[-1] == default_mcp_url.rsplit("/", 1)[-1]:
                    return url
    elif home["harness"] == "antigravity":
        cfg_path = Path(env["HOME"]) / ".gemini" / "config" / "mcp_config.json"
        if cfg_path.is_file():
            servers = json.loads(cfg_path.read_text(encoding="utf-8")).get("mcpServers", {})
            lorebay = servers.get("lorebay") if isinstance(servers, dict) else None
            if isinstance(lorebay, dict) and lorebay.get("disabled") is not True:
                raw_url = lorebay.get("serverUrl") or lorebay.get("url")
                if isinstance(raw_url, str) and raw_url.strip():
                    return raw_url.strip().rstrip("/")
    else:
        cfg_path = _harness_dir(home) / "config.toml"
        if cfg_path.is_file():
            with cfg_path.open("rb") as handle:
                data = tomllib.load(handle)
            url = (data.get("mcp_servers") or {}).get("lorebay", {}).get("url")
            if isinstance(url, str) and url.strip():
                return url.strip().rstrip("/")
    return default_mcp_url


def _target_host_port(url, default_port=None):
    parts = urllib.parse.urlsplit(url)
    if not parts.hostname:
        return None
    port = parts.port or default_port or (443 if parts.scheme == "https" else 80)
    return (parts.hostname.lower(), port)


def _parse_authority(authority, default_port=443):
    parsed = urllib.parse.urlsplit(f"//{authority}")
    if not parsed.hostname:
        return None
    return (parsed.hostname.lower(), parsed.port or default_port)


def _blocked_targets(home, mcp_url):
    targets = set()
    primary = _target_host_port(mcp_url)
    if primary:
        targets.add(primary)
    for path in _state_files(home, "discovery"):
        try:
            servers = json.loads(path.read_text(encoding="utf-8")).get("servers", {})
        except (OSError, ValueError):
            continue
        if isinstance(servers, dict):
            entry = servers.get(mcp_url) or servers.get(mcp_url + "/")
            if isinstance(entry, dict) and isinstance(entry.get("api_base"), str):
                target = _target_host_port(entry["api_base"])
                if target:
                    targets.add(target)
    return targets


def _backdate_renewal(home, session_id):
    require(session_id, "Cannot backdate renewal before the session has started")
    backdated_at = time.time() - 600.0
    found = False
    for sessions_path in _state_files(home, "sessions"):
        lock_path = sessions_path.with_suffix(".lock")
        fd = os.open(lock_path, os.O_CREAT | os.O_RDWR, 0o600)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            doc = json.loads(sessions_path.read_text(encoding="utf-8"))
            entries = doc.get("sessions")
            if isinstance(entries, dict) and isinstance(entries.get(session_id), dict):
                entries[session_id]["last_renewed_at"] = backdated_at
                entries[session_id].pop("renewal_in_flight_until", None)
                sessions_path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
                found = True
        finally:
            try:
                fcntl.flock(fd, fcntl.LOCK_UN)
            finally:
                os.close(fd)
    require(found, "Expected session entry in plugin sessions file before renewal_due")
    return backdated_at


def _wait_renewal_settle(home, session_id, backdated_at):
    deadline = time.monotonic() + 60.0
    while time.monotonic() < deadline:
        for sessions_path in _state_files(home, "sessions"):
            try:
                doc = json.loads(sessions_path.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                continue
            entry = (doc.get("sessions") or {}).get(session_id)
            if isinstance(entry, dict) and (
                not entry.get("tasks") or float(entry.get("last_renewed_at", 0)) > backdated_at
            ):
                return
        time.sleep(0.1)
    raise RuntimeError("Detached renewal worker did not complete within 60s")


def _wait_renewal_idle(home, session_id):
    if not session_id or not isinstance(home.get("environment"), dict):
        return
    deadline = time.monotonic() + 60.0
    while time.monotonic() < deadline and _renewal_in_flight(home, session_id):
        time.sleep(0.05)


def _clear_circuit_entry(home, target_url):
    normalized = target_url.rstrip("/")
    for circuit_path in _state_files(home, "circuit"):
        lock_path = circuit_path.with_suffix(".lock")
        fd = os.open(lock_path, os.O_CREAT | os.O_RDWR, 0o600)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            doc = json.loads(circuit_path.read_text(encoding="utf-8"))
            servers = doc.get("servers")
            if isinstance(servers, dict):
                removed = servers.pop(normalized, None) is not None
                removed = (servers.pop(target_url, None) is not None) or removed
                if removed:
                    circuit_path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
        except (OSError, ValueError):
            pass
        finally:
            try:
                fcntl.flock(fd, fcntl.LOCK_UN)
            finally:
                os.close(fd)


def _entry_updated_since(entry, since):
    if not isinstance(entry, dict):
        return False
    updated_at = entry.get("updated_at")
    return (
        isinstance(updated_at, (int, float))
        and not isinstance(updated_at, bool)
        and float(updated_at) >= since
    )


def _renewal_in_flight(home, session_id):
    for sessions_path in _state_files(home, "sessions"):
        try:
            doc = json.loads(sessions_path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        entry = (doc.get("sessions") or {}).get(session_id)
        if isinstance(entry, dict):
            until = entry.get("renewal_in_flight_until")
            if isinstance(until, (int, float)) and not isinstance(until, bool):
                return True
    return False


def _wait_circuit_trip(home, target_url, turn_start, session_id=None, backdated_at=None):
    deadline = time.monotonic() + 60.0
    tripped = False
    while time.monotonic() < deadline:
        servers = {}
        for circuit_path in _state_files(home, "circuit"):
            try:
                circuit = json.loads(circuit_path.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                continue
            servers.update(circuit.get("servers", {}))
        if servers.get(target_url, {}).get("skip_until", 0) >= turn_start + 50:
            tripped = True
            if backdated_at is None or not session_id:
                return
            for sessions_path in _state_files(home, "sessions"):
                try:
                    doc = json.loads(sessions_path.read_text(encoding="utf-8"))
                except (OSError, ValueError):
                    continue
                entry = (doc.get("sessions") or {}).get(session_id)
                if (
                    isinstance(entry, dict)
                    and _entry_updated_since(entry, turn_start)
                    and entry.get("last_renewed_at") == backdated_at
                    and "renewal_in_flight_until" not in entry
                ):
                    return
        time.sleep(0.1)
    if tripped:
        raise RuntimeError(
            "Unreachable renewal did not record resumed turn, preserve last_renewed_at, and clear in-flight lock"
        )
    raise RuntimeError("Unreachable turn did not record 60s circuit skip window")


def _relay_stream(src, dst):
    try:
        while True:
            data = src.recv(16384)
            if not data:
                break
            dst.sendall(data)
    except OSError:
        pass
    finally:
        try:
            dst.shutdown(socket.SHUT_WR)
        except OSError:
            pass


def _proxy_bypass(host, port, no_proxy):
    if not no_proxy:
        return False
    host_norm = host.strip("[]").rstrip(".").lower()
    host_ip = None
    try:
        host_ip = ipaddress.ip_address(host_norm)
    except ValueError:
        pass
    for raw in no_proxy.split(","):
        entry = raw.strip().lower()
        if not entry:
            continue
        if entry == "*":
            return True
        if "/" in entry and host_ip is not None:
            try:
                if host_ip in ipaddress.ip_network(entry, strict=False):
                    return True
            except ValueError:
                pass
            continue
        entry_host = entry
        entry_port = None
        if entry.startswith("["):
            end = entry.find("]")
            if end != -1:
                entry_host = entry[1:end]
                rest = entry[end + 1:]
                if rest.startswith(":") and rest[1:].isdigit():
                    entry_port = int(rest[1:])
        elif entry.count(":") == 1:
            candidate_host, candidate_port = entry.rsplit(":", 1)
            if candidate_port.isdigit():
                entry_host = candidate_host
                entry_port = int(candidate_port)
        if entry_port is not None and entry_port != port:
            continue
        entry_host = entry_host.lstrip(".").rstrip(".")
        if not entry_host:
            continue
        if host_ip is not None:
            try:
                if host_ip == ipaddress.ip_address(entry_host):
                    return True
            except ValueError:
                pass
            continue
        if host_norm == entry_host or host_norm.endswith("." + entry_host):
            return True
    return False


def _effective_upstream(host, port, upstream_url, no_proxy=""):
    if not upstream_url or _proxy_bypass(host, port, no_proxy):
        return None
    return upstream_url


def _connect_upstream(host, port, upstream_url, no_proxy=""):
    upstream_url = _effective_upstream(host, port, upstream_url, no_proxy)
    if not upstream_url:
        return socket.create_connection((host, port), timeout=10)
    up = urllib.parse.urlsplit(upstream_url)
    remote = socket.create_connection((up.hostname, up.port or 80), timeout=10)
    connect_req = f"CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n"
    remote.sendall(connect_req.encode("ascii"))
    buf = b""
    while b"\r\n\r\n" not in buf and len(buf) < 16384:
        chunk = remote.recv(4096)
        if not chunk:
            break
        buf += chunk
    status_line = buf.split(b"\r\n", 1)[0]
    if b" 200 " not in status_line:
        remote.close()
        raise OSError("Upstream proxy CONNECT failed")
    return remote


@contextmanager
def _unreachable_home(home, default_mcp_url, stall_when=None):
    mcp_url = _configured_mcp_url(home, default_mcp_url)
    require(mcp_url, "Could not determine configured Lorebay MCP URL")
    blocked = _blocked_targets(home, mcp_url)
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.bind(("127.0.0.1", 0))
    sock.listen(16)
    port = sock.getsockname()[1]
    stop_flag = threading.Event()
    open_sockets = []
    threads = []
    env = home["environment"]
    upstream_http = (
        env.get("HTTP_PROXY") or env.get("http_proxy") or os.environ.get("HTTP_PROXY") or os.environ.get("http_proxy")
    )
    upstream_https = (
        env.get("HTTPS_PROXY")
        or env.get("https_proxy")
        or os.environ.get("HTTPS_PROXY")
        or os.environ.get("https_proxy")
    )
    if "NO_PROXY" in env or "no_proxy" in env:
        no_proxy = env.get("NO_PROXY") or env.get("no_proxy") or ""
    else:
        no_proxy = os.environ.get("NO_PROXY") or os.environ.get("no_proxy") or ""

    def handle_client(conn):
        remote = None
        stalled = False
        try:
            conn.settimeout(5.0)
            buf = b""
            while b"\r\n\r\n" not in buf and len(buf) < 65536:
                chunk = conn.recv(4096)
                if not chunk:
                    return
                buf += chunk
            head, rest = buf.split(b"\r\n\r\n", 1)
            lines = head.decode("latin-1").split("\r\n")
            parts = lines[0].split(" ", 2)
            if len(parts) < 3:
                return
            method, target, version = parts
            if method.upper() == "CONNECT":
                dest = _parse_authority(target, 443)
                if dest and dest in blocked and (stall_when is None or stall_when()):
                    stalled = True
                    return
                if not dest:
                    return
                remote = _connect_upstream(dest[0], dest[1], upstream_https, no_proxy)
                open_sockets.append(remote)
                conn.settimeout(None)
                remote.settimeout(None)
                conn.sendall(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                if rest:
                    remote.sendall(rest)
            else:
                parsed = urllib.parse.urlsplit(target)
                dest = _target_host_port(target, 80) if parsed.hostname else None
                if dest is None:
                    host_hdr = next((ln.split(":", 1)[1].strip() for ln in lines[1:] if ln.lower().startswith("host:")),
                                    "")
                    dest = _parse_authority(host_hdr, 80)
                if dest and dest in blocked and (stall_when is None or stall_when()):
                    stalled = True
                    return
                if not dest:
                    return
                http_proxy = _effective_upstream(dest[0], dest[1], upstream_http, no_proxy)
                remote = _connect_upstream(dest[0], dest[1], http_proxy)
                open_sockets.append(remote)
                conn.settimeout(None)
                remote.settimeout(None)
                if http_proxy:
                    remote.sendall(buf)
                else:
                    path = parsed.path or "/"
                    if parsed.query:
                        path = f"{path}?{parsed.query}"
                    headers = [ln for ln in lines[1:] if not ln.lower().startswith("proxy-connection:")]
                    rewritten = "\r\n".join([f"{method} {path} {version}", *headers]).encode("latin-1")
                    remote.sendall(rewritten + b"\r\n\r\n" + rest)
            t1 = threading.Thread(target=_relay_stream, args=(conn, remote), daemon=True)
            t2 = threading.Thread(target=_relay_stream, args=(remote, conn), daemon=True)
            t1.start()
            t2.start()
            t1.join()
            t2.join()
        except OSError:
            pass
        finally:
            if remote is not None:
                try:
                    remote.close()
                except OSError:
                    pass
            if not stalled:
                try:
                    conn.close()
                except OSError:
                    pass

    def accept_loop():
        sock.settimeout(0.1)
        while not stop_flag.is_set():
            try:
                conn, _ = sock.accept()
                open_sockets.append(conn)
                worker = threading.Thread(target=handle_client, args=(conn,), daemon=True)
                threads.append(worker)
                worker.start()
            except TimeoutError:
                continue
            except OSError:
                break

    thread = threading.Thread(target=accept_loop, daemon=True)
    thread.start()
    proxy_url = f"http://127.0.0.1:{port}"
    proxy_keys = ("HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy", "NO_PROXY", "no_proxy")
    saved_env = {key: env[key] for key in proxy_keys if key in env}
    for key in ("HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"):
        env[key] = proxy_url
    env["NO_PROXY"] = ""
    env["no_proxy"] = ""
    try:
        yield mcp_url
    finally:
        for key in proxy_keys:
            if key in saved_env:
                env[key] = saved_env[key]
            else:
                env.pop(key, None)
        stop_flag.set()
        for item in open_sockets:
            try:
                item.close()
            except OSError:
                pass
        sock.close()
        thread.join(timeout=2)
        for worker in threads:
            worker.join(timeout=1)


def _record_saved_choices(session, home, directory, command_text, clean):
    real_dir = Path(os.path.realpath(directory))
    repositories, folders = {}, {}
    for choices_path in _state_files(home, "choices"):
        try:
            doc = json.loads(choices_path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        if not isinstance(doc, dict):
            continue
        for section, target in (("repositories", repositories), ("folders", folders)):
            mapping = doc.get(section)
            if not isinstance(mapping, dict):
                continue
            for key, entry in mapping.items():
                if not isinstance(key, str) or not isinstance(entry, dict):
                    continue
                if Path(os.path.realpath(key)).is_relative_to(real_dir):
                    target[key] = entry
    session.events.append(scrub({
        "type": "saved_choices",
        "turn": session.turn_count,
        "command": command_text,
        "repositories": repositories,
        "folders": folders,
    }, clean))


def _agent_admitted(members, username, agent_name):
    for member in members:
        if not isinstance(member, dict) or member.get("kind") != "person" or member.get("former"):
            continue
        person = member.get("person")
        if not isinstance(person, dict) or person.get("username") != username:
            continue
        agents = member.get("agents")
        if not isinstance(agents, list):
            continue
        for entry in agents:
            if (
                isinstance(entry, dict)
                and entry.get("kind") == "agent"
                and not entry.get("former")
                and entry.get("state") == "active"
                and isinstance(entry.get("agent"), dict)
                and entry["agent"].get("name") == agent_name
            ):
                return True
    return False


def admit_agents(config, callers, space, needed_homes, directory, clean, setup_sessions):
    clients, agents = callers.clients, callers.agents
    join_code = clients.cli("space", "join-prompt", space, "--tool", "other")["join_code"]
    for role, agent in agents.items():
        joined = agent.call("join_space", name=config["script_agents"][role]["agent"], code=join_code)
        require(joined.get("join") == "joined", "Script agent did not join the scenario space")
    for home_name in needed_homes:
        home = config["homes"][home_name]
        setup = directory / f"setup-{home_name}"
        setup.mkdir(mode=0o700)
        session = Harness(home, setup, config.get("timeout", 600), clean, callers.locks.get(home["lock"]))
        setup_sessions[f"setup-{home_name}"] = session
        session.turn(
            "Call Lorebay join_space with " + json.dumps({"code": join_code, "name": home["agent"]}) + ". "
            "Do not create any task."
        )
    members = clients.cli("member", "list", "--space", space)
    for home_name in needed_homes:
        home = config["homes"][home_name]
        username = config["people"][home["person"]]["username"]
        require(_agent_admitted(members, username, home["agent"]),
                "Harness agent did not join the scenario space: " + home_name)
    require(clients.cli("task", "list", "--space", space) == [], "Admission setup created a task")


def _use_organization(session, name):
    """Runs the plugin's own `use`, so that new chats of this Claude Code home work in that organization."""
    run_sh = Path(session.skill).parents[2] / "hooks" / "run.sh"
    used = subprocess.run(
        ["sh", str(run_sh), "use", "claude", "skill-suite", name],
        cwd=session.project, env=session.environment(), pass_fds=session.inherited_fds(),
        capture_output=True, text=True, timeout=30,
    )
    require(used.returncode == 0 and used.stdout.startswith("New chats use "),
            "The plugin did not switch the home's organization: " + session.clean(used.stdout + used.stderr))


def attempt(config, scenario, selected, directory, evidence, callers_for_attempt):
    callers = callers_for_attempt(config, directory / "clients")
    clients, agents = callers.clients, callers.agents
    people = [config["people"][name] for name in ("owner", "other", "admin")]

    def clean(text):
        return sanitize(text, clients.secrets)

    sessions, setup_sessions = {}, {}
    result, checks = {"expectations": [], "sessions": {}, "error": None, "disconnected": False}, None
    skip_tools_sessions, work_sessions, inventoried_sessions = set(), set(), set()
    switcher = None
    space = None
    try:
        created = clients.cli("space", "create", "Skill acceptance " + uuid.uuid4().hex[:12])
        space = created["slug"]
        clients.cli("member", "add", people[1]["username"], "--space", space, "--role", "contributor")
        clients.cli("member", "add", people[2]["username"], "--space", space, "--role", "contributor")
        clients.cli("member", "change", people[2]["username"], "--space", space, "--role", "admin")
        clients.cli("space", "show", space, person=2)
        project = directory / "project"
        project.mkdir(mode=0o700)
        _write_agent_instructions(project)
        same_home = "codex" if selected == "claude" else "claude"
        needed_homes = _needed_homes(scenario, selected)
        for home_name in needed_homes:
            home = config["homes"][home_name]
            if not isinstance(home.get("environment"), dict):
                continue
            target_url = _configured_mcp_url(home, config["mcp"])
            _clear_circuit_entry(home, target_url)
            if target_url != config["mcp"].strip().rstrip("/"):
                _clear_circuit_entry(home, config["mcp"])
        if scenario.get("number") == TWO_ORGANIZATIONS:
            home = config["homes"][selected]
            switcher = Harness(home, project, config.get("timeout", 600), clean, callers.locks.get(home["lock"]))
            _use_organization(switcher, config["namespace"])
        admit_agents(config, callers, space, needed_homes, directory, clean, setup_sessions)
        variables = {
            "space": space, "space_id": created["id"],
            "namespace": config["namespace"], "second": config.get("second"),
            "cmd_prefix": "$" if selected == "codex" else "/",
            "owner": people[0]["username"], "other": people[1]["username"],
            "primary_agent": config["homes"][selected]["agent"],
            "same_agent": config["homes"][same_home]["agent"],
            "other_agent": config["homes"]["other"]["agent"],
        }
        repo_paths = _prepare_workdirs(directory, project, scenario, variables)
        for home_name in needed_homes:
            _seed_choices(
                config["homes"][home_name], directory, home_name, project, repo_paths,
                space, created["id"], config["namespace"], config["mcp"],
            )
        checks = Checks(clients, space, variables, agents, project, config.get("timeout", 600))
        expected_tools = server_tools(agents["owner"])
        for action in scenario["starting_state"]:
            if isinstance(action, dict):
                checks.action(action)
        for step in scenario["steps"]:
            if _disconnects_agent(step):
                # A revoked sign-in lists no tools, so Codex's inventory has to be read before it.
                for name, session in sessions.items():
                    if "-" in name and session.home["harness"] == "codex" and name not in skip_tools_sessions:
                        inventoried_sessions.add(name)
                        try:
                            session.codex_tools()
                        except RunInterrupted:
                            raise
                        except Exception:
                            pass  # The session's tools row fails on the missing list.
            if "action" in step:
                checks.action(step["action"])
                result["disconnected"] = result["disconnected"] or _disconnects_agent(step)
            if "wait_seconds" in step:
                time.sleep(step["wait_seconds"])
            if "folder_setup" in step:
                role = step.get("role", "primary")
                home_name = selected if role == "primary" else (
                    ("codex" if selected == "claude" else "claude") if role == "same_person" else "other")
                _setup_folder_override(
                    step["folder_setup"],
                    config["homes"][home_name],
                    project,
                    config["namespace"],
                    config["mcp"],
                    variables,
                )
            if "turn" in step or step.get("compact"):
                role = step.get("role", "primary")
                home_name = selected if role == "primary" else (
                    ("codex" if selected == "claude" else "claude") if role == "same_person" else "other")
                workdir = Path(expand(step["workdir"], variables)) if "workdir" in step else project
                if "session" in step:
                    key = f"{role}-{step['session']}"
                    if key not in sessions:
                        sessions[key] = Harness(
                            config["homes"][home_name], workdir, config.get("timeout", 600), clean,
                            callers.locks.get(config["homes"][home_name]["lock"]),
                        )
                        if step.get("unreachable"):
                            skip_tools_sessions.add(key)
                    sessions[role] = sessions[key]
                elif role not in sessions or step.get("new_session"):
                    key = role + "-" + str(len(sessions))
                    sessions[key] = Harness(
                        config["homes"][home_name], workdir, config.get("timeout", 600), clean,
                        callers.locks.get(config["homes"][home_name]["lock"]),
                    )
                    sessions[role] = sessions[key]
                    if step.get("unreachable"):
                        skip_tools_sessions.add(key)
                if step.get("compact"):
                    sessions[role].compact()
                if "turn" in step:
                    if not PLUGIN_COMMAND.match(step["turn"]):
                        work_sessions.add(sessions[role])
                    backdated_at = None
                    if step.get("renewal_due"):
                        backdated_at = _backdate_renewal(config["homes"][home_name], sessions[role].session)
                    if step.get("unreachable"):
                        home = config["homes"][home_name]
                        turn_start = time.time()
                        stall_when = None
                        if backdated_at is not None and sessions[role].session:
                            _clear_circuit_entry(home, _configured_mcp_url(home, config["mcp"]))
                            session_id = sessions[role].session
                            armed = False

                            def stall_when(h=home, sid=session_id):
                                nonlocal armed
                                if not armed and _renewal_in_flight(h, sid):
                                    armed = True
                                return armed

                        with _unreachable_home(home, config["mcp"], stall_when=stall_when) as target_url:
                            sessions[role].turn(expand(step["turn"], variables), hook_timing=True)
                            _wait_circuit_trip(
                                home,
                                target_url,
                                turn_start,
                                session_id=sessions[role].session,
                                backdated_at=backdated_at,
                            )
                    else:
                        turn_text = expand(step["turn"], variables)
                        sessions[role].turn(turn_text)
                        if backdated_at is not None:
                            _wait_renewal_settle(config["homes"][home_name], sessions[role].session, backdated_at)
                        else:
                            _wait_renewal_idle(config["homes"][home_name], sessions[role].session)
                        if PLUGIN_COMMAND.match(step["turn"]):
                            _record_saved_choices(
                                sessions[role], config["homes"][home_name], directory, turn_text, clean,
                            )
            for expectation in step.get("expect", []):
                checks.check(expectation)
    except ModelUnavailable as error:
        result["error"] = clean(str(error))
        raise
    except RunInterrupted:
        result["error"] = "Run interrupted"
        raise
    except Exception as error:
        result["error"] = clean(str(error))
        print("FAIL scenario: " + result["error"], flush=True)
    finally:
        archive_error = None
        if switcher:
            try:
                # The scenario chooses the second organization; the home must not stay there.
                _use_organization(switcher, config["namespace"])
            except RunInterrupted:
                result["error"] = "Run interrupted"
            except Exception as error:
                result["error"] = result["error"] or clean(str(error))
                print("FAIL scenario: " + clean(str(error)), flush=True)
        for name, session in setup_sessions.items():
            if checks and result["error"] != "Run interrupted" and session.home["harness"] == "codex":
                try:
                    session.codex_tools()
                except RunInterrupted:
                    result["error"] = "Run interrupted"
                except Exception:
                    pass
            result["sessions"][name] = session.record()
        for name, session in sessions.items():
            if "-" in name:
                if checks and result["error"] != "Run interrupted":
                    if name not in skip_tools_sessions:
                        try:
                            if session.home["harness"] == "codex" and name not in inventoried_sessions:
                                session.codex_tools()
                            tools_pass = session.tools == expected_tools and bool(expected_tools)
                        except RunInterrupted:
                            result["error"] = "Run interrupted"
                            tools_pass = False
                        except Exception:
                            tools_pass = False
                        checks.results.append({"label": "tools " + name, "passed": bool(tools_pass)})
                        print(f'{"PASS" if tools_pass else "FAIL"} tools {name}', flush=True)
                    loaded = bool(session.loaded)
                    optional = (
                        not scenario.get("require_skill_load", True)
                        or name in skip_tools_sessions
                        or session not in work_sessions
                    )
                    row = {"label": "loaded SKILL.md " + name, "passed": loaded}
                    if optional:
                        row["required"] = False
                    checks.results.append(row)
                    status = "PASS" if loaded else ("SKIP" if optional else "FAIL")
                    print(f"{status} loaded SKILL.md {name}", flush=True)
                    print(f"SKILL.md {session.skill} sha256={session.digest} loaded={session.loaded}", flush=True)
                result["sessions"][name] = session.record()
        if checks:
            result["expectations"] = checks.results
        if space:
            try:
                clients.cli("space", "archive", space, "--yes")
            except Exception as error:
                archive_error = "Archive failed: " + clean(str(error))
                result["error"] = result["error"] or archive_error
                print("FAIL archive: " + clean(str(error)), flush=True)
        clients.close()
        result["passed"] = not result["error"] and bool(result["expectations"]) and all(
            row["passed"] or not row.get("required", True) for row in result["expectations"])
        write(evidence / "transcript.json", result, clean)
        if archive_error:
            raise RuntimeError(archive_error)
    if result["error"] == "Run interrupted":
        raise RunInterrupted("Run interrupted")
    return result


def preflight(config, directory, locks, failures):
    clients = PersistentClients(config, directory, locks)
    listings = {}

    def check(label, action):
        try:
            return action()
        except RunInterrupted:
            raise
        except Exception as error:
            failures.append(label + ": " + sanitize(str(error), clients.secrets))
            return None

    for name, person in config["people"].items():
        if person["lock"] not in locks:
            listings[name] = None
            continue
        listings[name] = check("CLI sign-in; restore it outside the suite",
                               lambda i=("owner", "other", "admin").index(name):
                               clients.cli("agent", "list", "--namespace", config["namespace"], person=i))
    namespace = None
    if config["people"]["owner"]["lock"] in locks:
        namespace = check("Owner namespace; check CLI sign-in and namespace", lambda:
                          clients.cli("namespace", "show", config["namespace"]))
    address = None
    if namespace:
        address = check("Owner namespace; check server discovery", lambda:
                        mcp_address(config["origin"], config["namespace"], namespace["id"], config["authority"]))
    if address:
        config["mcp"] = address
        clients.close()
        callers = prepare_callers(config, directory, locks)
        clients = callers.clients
    for name, profile in config["script_agents"].items():
        if profile["lock"] not in locks:
            continue
        label = f'Script agent {name} home {profile["home"]}; restore authorization'
        if address:
            check(label, lambda a=callers.agents[name]: require(server_tools(a), "No Lorebay tools"))
        else:
            failures.append(label + ": namespace discovery failed; check the owner's sign-in and server")
    needed = set()
    for scenario in load_scenarios():
        if scenario["number"] in config["scenarios"]:
            for selected in config["harnesses"]:
                if selected in scenario["harnesses"]:
                    needed.update(_needed_homes(scenario, selected))
    for name in sorted(needed):
        home = config["homes"][name]
        if home["lock"] not in locks:
            continue
        label = f'Harness {name} home {home["environment"]["HOME"]}'
        project = directory / name
        project.mkdir()
        session = Harness(home, project, config.get("timeout", 600),
                          lambda text: sanitize(text, clients.secrets), locks[home["lock"]])

        def inspect_home():
            require(Path(home["skill"]).read_bytes() ==
                    (Path(__file__).resolve().parents[2] / "skill/skills/lorebay/SKILL.md").read_bytes(),
                    "Installed SKILL.md differs; update this home's plugin")
            session.inventory()
            session.turn("Reply only OK. Use no tools and create no task.", probe=True)
            agents = listings[home["person"]] or []
            require(any(row["name"] == home["agent"] and row["state"] == "connected"
                        and row["connection"] != "waiting_for_ok" for row in agents),
                    "Agent is not connected or waits for OK; authorize it in the browser outside the suite")

        check(label + "; check plugin, connection, model sign-in and usage", inspect_home)
    clients.close()
    for failure in failures:
        print("FAIL preflight " + failure, flush=True)
    return not failures


def _needed_homes(scenario, selected):
    return list(dict.fromkeys(
        selected if step.get("role", "primary") == "primary" else (
            ("codex" if selected == "claude" else "claude") if step.get("role") == "same_person" else "other")
        for step in scenario["steps"] if "turn" in step
    ))


def run(config, *, preflight_only=False):
    with home_leases(config) as (locks, failures):
        with tempfile.TemporaryDirectory(prefix="skill-preflight-") as directory:
            if not preflight(config, Path(directory), locks, failures):
                return 1
        if preflight_only:
            return 0

        def configured_callers(options, directory):
            return prepare_callers(options, directory, locks)

        return execute(config, configured_callers)


def execute(config, callers_for_attempt):
    root = Path(config["output"]) / ("run-" + uuid.uuid4().hex[:12])
    root.mkdir(mode=0o700, parents=True)
    report = {"scenarios": []}
    questions = []

    def clean(text):
        return sanitize(text, ())

    try:
        # A disconnecting scenario leaves its harness agent signed out, so it runs after all others.
        for scenario in sorted(load_scenarios(), key=lambda row: any(map(_disconnects_agent, row["steps"]))):
            if scenario["number"] not in config["scenarios"]:
                continue
            for selected in config["harnesses"]:
                if selected not in scenario["harnesses"]:
                    continue
                identifier = f'{scenario["number"]:02d}-{selected}'
                attempts = []
                for number in (1, 2):
                    directory = root / f"{identifier}-attempt-{number}"
                    directory.mkdir(mode=0o700)
                    with tempfile.TemporaryDirectory(prefix="runtime-", dir=directory) as temporary:
                        runtime = Path(temporary)
                        result = attempt(config, scenario, selected, runtime, directory, callers_for_attempt)
                    attempts.append({"passed": result["passed"], "transcript": str(directory / "transcript.json")})
                    if result["passed"] or result["disconnected"]:
                        break
                status = ("pass on rerun" if len(attempts) == 2 else "pass") if attempts[-1]["passed"] else "fail"
                report["scenarios"].append({"id": identifier, "automation": status, "attempts": attempts})
                if result["disconnected"] and not result["passed"]:
                    note = "the agent was disconnected on purpose; authorize it again before a rerun"
                    report["scenarios"][-1]["note"] = note
                    print(f"{identifier}: {note}", flush=True)
                questions.append({"id": identifier, "questions": scenario["questions"],
                                  "answers": [None] * len(scenario["questions"])})
                print(f"{identifier}: {status}; person's verdict pending", flush=True)
    except BaseException as error:
        report["error"] = clean(str(error) or type(error).__name__)
        raise
    finally:
        write(root / "results.json", report, clean)
        write(root / "verdict.json", {"scenarios": questions}, clean)
        print(f"Evidence and verdict: {root}", flush=True)
    return 1 if any(row["automation"] == "fail" for row in report["scenarios"]) else 2


def verdict(directory):
    report = json.loads((directory / "results.json").read_text())
    responses = json.loads((directory / "verdict.json").read_text())["scenarios"]
    by_id = {row["id"]: row for row in responses}
    expected_questions = {f'{scenario["number"]:02d}-{harness}': scenario["questions"]
                          for scenario in load_scenarios() for harness in scenario["harnesses"]}
    passed = (not report.get("error") and bool(report["scenarios"])
              and len(by_id) == len(responses) == len(report["scenarios"]))
    if report.get("error"):
        print("FAIL run stopped: " + report["error"])
    for row in report["scenarios"]:
        response = by_id.get(row["id"], {})
        questions = response.get("questions", [])
        answers = response.get("answers", [])
        confirmed = (questions == expected_questions.get(row["id"]) and bool(questions)
                     and len(answers) == len(questions) and all(answer is True for answer in answers))
        accepted = row["automation"] in {"pass", "pass on rerun"} and confirmed
        print(f'{"PASS" if accepted else "FAIL"} {row["id"]}: {row["automation"]}; person={confirmed}')
        passed = passed and accepted
    return 0 if passed else 1


def main():
    def interrupt(_signum, _frame):
        raise RunInterrupted("Run interrupted")

    for signum in (signal.SIGINT, signal.SIGTERM):
        signal.signal(signum, interrupt)
    parser = argparse.ArgumentParser(description="Run skill acceptance against an existing or managed server")
    parser.add_argument("configuration", type=Path)
    parser.add_argument("--preflight", action="store_true", help="Check homes without running scenarios")
    parser.add_argument("--start-server", type=Path, help="Operator JSON configuration for a local server")
    parser.add_argument("--server", type=Path, default=Path(__file__).resolve().parents[2] / "target/debug/lorebayd")
    parser.add_argument("--database-url", help="Postgres connection URL; managed servers otherwise use SQLite")
    options = parser.parse_args()
    if options.database_url and not options.start_server:
        parser.error("--database-url requires --start-server")
    try:
        try:
            config = load_configuration(options.configuration)
        except ConfigurationError as error:
            print("FAIL " + str(error))
            return 1
        except OSError:
            print("FAIL Cannot read configuration file")
            return 1
        except (TypeError, AttributeError, ValueError):
            print("FAIL Invalid configuration value or format")
            return 1
        with managed_server(options, config["origin"], config["authority"]):
            return run(config, preflight_only=options.preflight)
    except ModelUnavailable as error:
        print("FAIL " + str(error))
        return 1
    except Exception:
        print("FAIL configuration or run interrupted; no raw diagnostic retained")
        return 1


if __name__ == "__main__":
    sys.exit(main())
