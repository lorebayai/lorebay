import contextlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import importlib.util
import io
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import types
import unittest
from unittest import mock
import urllib.parse

TESTS_SKILL_DIR = Path(__file__).resolve().parents[2]
REPO_ROOT = TESTS_SKILL_DIR.parent.parent
RUN_SH = REPO_ROOT / "skill" / "hooks" / "run.sh"

if str(TESTS_SKILL_DIR) not in sys.path:
    sys.path.insert(0, str(TESTS_SKILL_DIR))

from checks import Checks
from configuration import ConfigurationError, load_scenarios, validate_configuration
from harness import Harness, _CodexAppSession, sanitize
from leases import HomeInUse, HomeLock

ACME_ID = "00000000-0000-7000-8000-0000000000a1"
ACME_MCP = f"/mcp/acme/{ACME_ID}"


def _import_run():
    if importlib.util.find_spec("playwright") is not None:
        import run
        return run
    pw = types.ModuleType("playwright")
    pw_sync = types.ModuleType("playwright.sync_api")
    pw_sync.expect = None
    pw_sync.sync_playwright = None
    pw.sync_api = pw_sync
    saved = {name: sys.modules.get(name) for name in ("playwright", "playwright.sync_api")}
    sys.modules["playwright"] = pw
    sys.modules["playwright.sync_api"] = pw_sync
    try:
        import run
        return run
    finally:
        for name, mod in saved.items():
            if mod is None:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = mod


_run = _import_run()
_unreachable_home = _run._unreachable_home
from clients import Agent, Clients  # noqa: E402


class _DummyHandler(BaseHTTPRequestHandler):
    def do_GET(self):
        state = self.server.state
        state["requests"].append(self.path)
        if self.path.startswith("/.well-known/oauth-protected-resource"):
            body = json.dumps({"authorization_servers": [f"http://127.0.0.1:{self.server.server_port}/api"]}).encode()
        elif self.path == "/v1/discovery":
            body = json.dumps({"bases": {"mcp": f"http://127.0.0.1:{self.server.server_port}/mcp"}}).encode()
        elif "/session-start" in self.path:
            body = json.dumps({"text": "ok", "agent": {"id": "a1", "name": "Harbor"}}).encode("utf-8")
        elif self.path == "/members":
            body = json.dumps(state.get("members", [])).encode("utf-8")
        else:
            body = json.dumps({"ok": True}).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        state = self.server.state
        length = int(self.headers.get("Content-Length", "0"))
        raw_body = self.rfile.read(length).decode("utf-8", errors="replace") if length else ""
        try:
            req = json.loads(raw_body) if raw_body else {}
        except ValueError:
            req = {}
        state["post_requests"].append(self.path)
        if self.path.endswith("/renewal-token"):
            payload = {"renewal_token": "lbr_dummy", "sign_in_id": "sign-in-1", "generation": 1}
        elif self.path.endswith("/claim-renewals"):
            payload = {"task_id": "t-1", "state": "working"}
        elif isinstance(req, dict) and req.get("method") == "tools/list":
            payload = {"jsonrpc": "2.0", "id": req.get("id", 1), "result": {"tools": [{"name": "start_task"}]}}
        elif (
            isinstance(req, dict)
            and req.get("method") == "tools/call"
            and req.get("params", {}).get("name") == "join_space"
        ):
            name = (req["params"].get("arguments") or {}).get("name")
            if name and name == state.get("admit_agent"):
                state.setdefault("members", []).append({
                    "kind": "person", "person": {"id": "p1", "username": "owner"}, "role": "owner",
                    "agents": [{
                        "kind": "agent", "agent": {"id": "ag-1", "name": name},
                        "role": "contributor", "state": "active",
                    }],
                })
            payload = {"jsonrpc": "2.0", "id": req.get("id", 1), "result": {"structuredContent": {"join": "joined"}}}
        else:
            payload = {
                "jsonrpc": "2.0",
                "id": 1,
                "result": {"structuredContent": {"state": "working"}},
            }
        body = json.dumps(payload).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, format, *args):
        return


def _write_fake_app_server(path: Path, mode: str) -> None:
    script = f"""#!/usr/bin/env python3
import json
import os
import signal
import sys
import time
from pathlib import Path

mode = {mode!r}
pid_file = Path(os.environ["FAKE_PID_FILE"])
pid_file.write_text(str(os.getpid()), encoding="utf-8")
line = sys.stdin.readline()
req = json.loads(line)
if mode == "error":
    print(json.dumps({{"id": req["id"], "error": {{"code": -32000, "message": "init failed"}}}}), flush=True)
    time.sleep(60)
elif mode == "interrupt":
    os.kill(os.getppid(), signal.SIGUSR1)
    time.sleep(60)
"""
    path.write_text(script, encoding="utf-8")
    path.chmod(0o700)


def _write_fake_cli(path: Path, origin: str) -> None:
    script = f"""#!/usr/bin/env python3
import json, os, sys, urllib.request
from pathlib import Path
args, state = sys.argv[1:], Path({str(path.parent)!r})
record = {{
    "id": "s1", "slug": "sp", "join_code": "JOIN-1", "key": "T-1", "agent_id": "ag-1", "state": "working",
    "claim": {{"lapses_at": "2026-12-22T00:00:00+00:00"}},
}}
with (state / "commands.jsonl").open("a") as log:
    log.write(json.dumps(args) + "\\n")
if args[:2] == ["agent", "list"]:
    if Path(os.environ.get("LOREBAY_HOME", ""), "signed-out").exists():
        print("Sign-in expired", file=sys.stderr)
        raise SystemExit(1)
    rows = (state / "agent-rows.json")
    agents = json.loads(rows.read_text()) if rows.exists() else [
        {{"name": name, "state": "connected", "connection": "connected"}} for name in ("A", "C", "O")]
    pages_path = state / "agent-pages.json"
    pages = json.loads(pages_path.read_text()) if pages_path.exists() else []
    if pages:
        index = int(args[args.index("--after") + 1]) if "--after" in args else 0
        agents = pages[index]
    for agent in agents:
        print(json.dumps(agent))
    if pages and index + 1 < len(pages):
        print(json.dumps({{"next": f"lorebay agent list --namespace acme --after '{{index + 1}}' --json"}}))
elif args[:2] == ["member", "list"]:
    with urllib.request.urlopen({origin!r} + "/members", timeout=3.0) as resp:
        for row in json.loads(resp.read()):
            print(json.dumps(row))
elif args[:2] == ["space", "archive"] and "--confirmation" not in args:
    print(json.dumps({{
        "code": "cli.cancelled", "detail": "Confirm with --confirmation tok-1",
        "preview": [], "confirmation": "tok-1", "exit_code": 2,
    }}), file=sys.stderr)
    raise SystemExit(2)
elif args[1] in ("list", "history"):
    if (state / "worked").exists():
        print(json.dumps(record))
else:
    if args[:2] == ["agent", "disconnect"]:
        (state / "disconnected").touch()
    print(json.dumps(record))
"""
    path.write_text(script, encoding="utf-8")
    path.chmod(0o700)


def _write_fake_circuit_harness(
    path: Path, harness_name: str, mcp_url: str, agent_name: str, skill_path: Path,
) -> None:
    """Claude Code or Codex running the real SessionStart hook; as Codex 0.179.0, only `app-server` reports it."""
    plugin_env = "CLAUDE_PLUGIN_ROOT" if harness_name == "claude" else "PLUGIN_ROOT"
    script = f"""#!/usr/bin/env python3
import json, os, subprocess, sys, urllib.request
from pathlib import Path
state = Path({str(path.parent)!r})


def session_start():
    return subprocess.run(
        [{str(RUN_SH)!r}, "session-start"],
        input=json.dumps({{"session_id": "s-0", "cwd": os.getcwd(), "source": "startup"}}),
        env=dict(os.environ, {plugin_env}={str(REPO_ROOT / "skill")!r}),
        text=True, capture_output=True, check=True,
    )


if "app-server" in sys.argv:
    listed = next((arg[8:].split(",") for arg in sys.argv if arg.startswith("--lists=")), ["start_task"])
    for line in sys.stdin:
        req = json.loads(line)
        method, result = req.get("method"), {{}}
        if "id" not in req:
            continue
        if method == "mcpServerStatus/list":
            tools = [] if (state / "disconnected").exists() else listed
            result = {{"data": [{{"name": "lorebay", "tools": tools}}], "nextCursor": None}}
        elif method == "thread/start":
            (state / "thread-start.json").write_text(json.dumps(req["params"]))
            result = {{"thread": {{"id": "s-0"}}}}
        print(json.dumps({{"id": req["id"], "result": result}}), flush=True)
        if method == "turn/start":
            run = {{"eventName": "sessionStart", "startedAt": 1766383065, "completedAt": None, "durationMs": None}}
            done = dict(run, completedAt=1766383068, durationMs=2604)
            for name, params in (("hook/started", {{"run": run}}), ("hook/completed", {{"run": done}})):
                print(json.dumps({{"method": name, "params": params}}), flush=True)
            if "--never-completes" not in sys.argv:
                session_start()
                completed = {{"turn": {{"status": "completed"}}}}
                print(json.dumps({{"method": "turn/completed", "params": completed}}), flush=True)
    raise SystemExit(0)
if "--input-format" in sys.argv:
    inventory_checks = 0
    for line in sys.stdin:
        req = json.loads(line)
        servers = [{{"name": "lorebay-acme", "status": "connected", "tools": [{{"name": "start_task"}}]}}]
        if "--pending-unrelated" in sys.argv and req["request"]["subtype"] == "mcp_status":
            servers.append({{"name": "unrelated", "status": "pending"}})
            if inventory_checks == 0:
                servers[0]["status"] = "pending"
            inventory_checks += 1
        print(json.dumps({{"type": "control_response", "response": {{"subtype": "success",
            "request_id": req["request_id"], "response": {{"mcpServers": servers}}}}}}), flush=True)
    raise SystemExit(0)
prompt = sys.stdin.read()
model_error_turn = next((arg.split("=", 1)[1] for arg in sys.argv if arg.startswith("--model-error-on=")), None)
with (state / "log.jsonl").open("a") as log:
    log.write(json.dumps({{"turn": prompt}}) + "\\n")
if prompt.startswith("Call Lorebay join_space"):
    for marker in ("worked", "disconnected"):
        (state / marker).unlink(missing_ok=True)
elif (any(arg.startswith("--model-error=") for arg in sys.argv)
      and (model_error_turn is None or prompt == model_error_turn)):
    message = next(arg.split("=", 1)[1] for arg in sys.argv if arg.startswith("--model-error="))
    if "--terminal-failure" in sys.argv:
        event = ({{"type": "result", "is_error": True, "result": message}} if {harness_name!r} == "claude"
                 else {{"type": "turn.failed", "error": {{"message": message}}}})
        print(json.dumps(event))
        raise SystemExit(0)
    print(json.dumps({{"type": "error", "message": message}}))
    raise SystemExit(1)
elif "--fail-turns" in sys.argv:
    raise SystemExit(1)
elif "a task" in prompt:
    (state / "worked").touch()
if "--recovered-error" in sys.argv:
    event = ({{"type": "system", "subtype": "api_retry", "error": "rate_limit"}} if {harness_name!r} == "claude"
             else {{"type": "error", "message": "rate limit; reconnecting stream"}})
    print(json.dumps(event))
loads = "--no-skill" not in sys.argv and not prompt.startswith(("/lorebay:", "$lorebay:", "Reply only OK"))
# The hook costs most of a turn's time and only admission and an outage proxy observe it.
if "Call Lorebay join_space" in prompt or os.environ.get("HTTP_PROXY"):
    hook = session_start()
if "Call Lorebay join_space" in prompt and hook.stdout.strip():
    params = {{"name": "join_space", "arguments": {{"code": "JOIN-1", "name": {agent_name!r}}}}}
    body = json.dumps({{"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params}}).encode("utf-8")
    req = urllib.request.Request({mcp_url!r}, data=body, headers={{"Content-Type": "application/json"}}, method="POST")
    urllib.request.urlopen(req, timeout=3.0).read()
if {harness_name!r} == "claude":
    print(json.dumps({{
        "type": "system", "subtype": "init", "session_id": "s-0",
        "tools": ["mcp__lorebay-acme__start_task"],
    }}))
    if loads:
        print(json.dumps({{
            "type": "assistant", "session_id": "s-0",
            "message": {{"content": [{{
                "type": "tool_use", "id": "t1", "name": "Skill", "input": {{"skill": "lorebay:lorebay"}},
            }}]}},
        }}))
        print(json.dumps({{
            "type": "user", "session_id": "s-0",
            "message": {{"content": [{{
                "type": "tool_result", "tool_use_id": "t1", "is_error": False, "content": "# Lorebay",
            }}]}},
        }}))
else:
    print(json.dumps({{"type": "thread.started", "thread_id": "s-0"}}))
    if loads:
        print(json.dumps({{
            "type": "item.completed",
            "item": {{
                "type": "command_execution", "exit_code": 0,
                "command": "cat " + {str(skill_path)!r}, "aggregated_output": "# Lorebay",
            }},
        }}))
"""
    path.write_text(script, encoding="utf-8")
    path.chmod(0o700)


def _setup_circuit_home(
    root: Path, harness_name: str, agent_name: str, mcp_url: str, fake_cmd: Path,
) -> tuple[dict, Path]:
    skill_path = REPO_ROOT / "skill" / "skills" / "lorebay" / "SKILL.md"
    env = {"HOME": str(root), "PATH": os.environ.get("PATH", "/usr/bin:/bin")}
    if harness_name == "claude":
        cfg_dir, data_dir = root / "claude-cfg", root / "claude-data"
        cfg_dir.mkdir()
        data_dir.mkdir()
        config = {"mcpServers": {"lorebay-acme": {"type": "http", "url": mcp_url}}}
        creds = {"mcpOAuth": {"lorebay-acme|abc": {
            "serverName": "lorebay-acme", "serverUrl": mcp_url, "accessToken": "tok-c",
        }}}
        (cfg_dir / ".claude.json").write_text(json.dumps(config), encoding="utf-8")
        (cfg_dir / ".credentials.json").write_text(json.dumps(creds), encoding="utf-8")
        env.update({"CLAUDE_CONFIG_DIR": str(cfg_dir), "CLAUDE_PLUGIN_DATA": str(data_dir)})
        circuit_path = data_dir / "circuit.json"
    else:
        codex_dir = root / "codex-home"
        codex_dir.mkdir()
        toml = f'mcp_oauth_credentials_store = "file"\n[mcp_servers.lorebay]\nurl = "{mcp_url}"\n'
        creds = {"lorebay|abc": {
            "server_name": "lorebay", "server_url": mcp_url, "token_response": {"access_token": "tok-x"},
        }}
        (codex_dir / "config.toml").write_text(toml, encoding="utf-8")
        (codex_dir / ".credentials.json").write_text(json.dumps(creds), encoding="utf-8")
        env["CODEX_HOME"] = str(codex_dir)
        circuit_path = codex_dir / "lorebay-circuit.json"
    circuit_doc = {"version": 1, "servers": {mcp_url: {"skip_until": time.time() + 60.0}}}
    circuit_path.write_text(json.dumps(circuit_doc), encoding="utf-8")
    return {
        "harness": harness_name, "person": "owner", "agent": agent_name, "lock": "l",
        "skill": str(skill_path), "command": [str(fake_cmd)], "environment": env,
    }, circuit_path


class TwoOrganizationsTest(unittest.TestCase):
    def test_two_organization_scenario_is_refused_without_another_second_slug(self):
        config = json.loads((REPO_ROOT / "tests" / "skill" / "example.json").read_text(encoding="utf-8"))
        config["scenarios"] = [26]
        for second in (None, config["namespace"]):
            with self.subTest(second=second), self.assertRaisesRegex(ConfigurationError, "needs second"):
                validate_configuration({**config, "second": second})

    def test_connection_of_the_suite_organization_is_picked_among_two(self):
        with tempfile.TemporaryDirectory() as tmp:
            other = "http://127.0.0.1:2/mcp/other/00000000-0000-7000-8000-0000000000b2"
            own = f"http://127.0.0.1:2{ACME_MCP}"
            servers = {"lorebay-other": {"url": other}, "lorebay-acme": {"url": own}}
            (Path(tmp) / ".claude.json").write_text(json.dumps({"mcpServers": servers}), encoding="utf-8")
            home = {"harness": "claude", "environment": {"HOME": tmp, "CLAUDE_CONFIG_DIR": tmp}}
            self.assertEqual(_run._configured_mcp_url(home, f"http://127.0.0.1:1{ACME_MCP}"), own)


def _run_seeded_attempt(scenario, directory, ev, home, data_dir, mcp_url, cli_fn, harness_cls):
    class _Clients:
        secrets, redact, close = (), staticmethod(lambda t: t), staticmethod(lambda: None)
        cli = confirm_cli = staticmethod(cli_fn)

    def fake_admit(_c, _ca, _sp, _h, rt, _cl, _ss):
        (data_dir / "choices.json").write_text(json.dumps({
            "version": 1, "repositories": {},
            "folders": {str((rt / "setup-claude").resolve()): {
                "agent_id": "ag-1", "agent_name": "A", "tenant": "acme", "server": mcp_url}},
        }), encoding="utf-8")

    cfg = {
        "people": {k: {"username": k} for k in ("owner", "other", "admin")},
        "homes": {"claude": home, "codex": {"agent": "C"}, "other": {"agent": "O"}},
        "mcp": mcp_url, "namespace": "acme",
    }
    with mock.patch.multiple(_run, Harness=harness_cls, admit_agents=fake_admit,
                             server_tools=lambda _a: {"start_task"}), \
            contextlib.redirect_stdout(io.StringIO()):
        return _run.attempt(cfg, scenario, "claude", directory, ev, lambda *_a: types.SimpleNamespace(
            clients=_Clients(), agents={"owner": None}, locks={}))


class SkillHarnessIntegrationTest(unittest.TestCase):
    def test_claude_inventory_waits_only_for_lorebay_servers(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with _deployment(root, "claude", flags=["--pending-unrelated"]) as (config, _callers):
                session = Harness(config["homes"]["claude"], root, 3, lambda text: text)
                clock = types.SimpleNamespace(now=0)
                clock.monotonic = lambda: clock.now
                clock.sleep = lambda _: setattr(clock, "now", clock.now + 1)
                with mock.patch("harness.time", clock):
                    session.inventory()
                self.assertEqual(session.tools, {"start_task"})

    def test_codex_app_session_cleans_up_child_and_lock_on_enter_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for mode in ("error", "interrupt"):
                lock_path = root / f"{mode}.lock"
                pid_file = root / f"{mode}.pid"
                fake_cmd = root / f"fake-codex-{mode}.py"
                _write_fake_app_server(fake_cmd, mode)
                env = dict(os.environ)
                env["FAKE_PID_FILE"] = str(pid_file)
                prev_handler = signal.getsignal(signal.SIGUSR1)

                def raise_kb(_signum, _frame):
                    raise KeyboardInterrupt()

                if mode == "interrupt":
                    signal.signal(signal.SIGUSR1, raise_kb)
                child_pid = None
                try:
                    with HomeLock(lock_path) as fd:
                        session = _CodexAppSession([str(fake_cmd)], env, root, pass_fds=(fd,))
                        child_pid = session.child.pid
                        expected = ConfigurationError if mode == "error" else KeyboardInterrupt
                        with self.assertRaises(expected):
                            session.__enter__()
                        self.assertFalse(session.reader.is_alive())
                    with self.assertRaises(ProcessLookupError):
                        os.kill(child_pid, 0)
                    try:
                        with HomeLock(lock_path):
                            pass
                    except HomeInUse:
                        self.fail(f"HomeLock remained held after _CodexAppSession {mode} failure")
                finally:
                    if mode == "interrupt":
                        signal.signal(signal.SIGUSR1, prev_handler)
                    if child_pid is not None:
                        try:
                            os.killpg(child_pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass

    def test_unreachable_home_preserves_server_identity_and_records_circuit(self):
        live = ThreadingHTTPServer(("127.0.0.1", 0), _DummyHandler)
        live.state = {"requests": [], "post_requests": []}
        other = ThreadingHTTPServer(("127.0.0.1", 0), _DummyHandler)
        other.state = {"requests": [], "post_requests": []}
        live_thread = threading.Thread(target=live.serve_forever, daemon=True)
        other_thread = threading.Thread(target=other.serve_forever, daemon=True)
        live_thread.start()
        other_thread.start()
        try:
            live_url = f"http://127.0.0.1:{live.server_address[1]}{ACME_MCP}"
            other_url = f"http://127.0.0.1:{other.server_address[1]}/ok"
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                codex_dir = root / "codex"
                codex_dir.mkdir()
                (codex_dir / "config.toml").write_text(
                    'mcp_oauth_credentials_store = "file"\n'
                    '[mcp_servers.lorebay]\n'
                    f'url = "{live_url}"\n',
                    encoding="utf-8",
                )
                (codex_dir / ".credentials.json").write_text(
                    json.dumps({
                        "lorebay|abc": {
                            "server_name": "lorebay",
                            "server_url": live_url,
                            "token_response": {"access_token": "tok-codex"},
                        }
                    }),
                    encoding="utf-8",
                )
                home = {
                    "harness": "codex",
                    "environment": {
                        "HOME": str(root),
                        "CODEX_HOME": str(codex_dir),
                        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                    },
                }
                workdir = root / "work"
                workdir.mkdir()
                turn_start = time.time()
                with _unreachable_home(home, "acme") as target_url:
                    self.assertEqual(target_url, live_url)
                    hook_env = {
                        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                        "NO_PROXY": "127.0.0.1,localhost",
                        **home["environment"],
                        "CLAUDE_PLUGIN_ROOT": str(REPO_ROOT / "skill"),
                    }
                    res = subprocess.run(
                        [str(RUN_SH), "session-start"],
                        input=json.dumps({"session_id": "s-outage", "cwd": str(workdir), "source": "startup"}),
                        text=True,
                        capture_output=True,
                        env=hook_env,
                        timeout=6.0,
                        check=False,
                    )
                    self.assertEqual(res.returncode, 0, res.stderr)
                    context = json.loads(res.stdout)["hookSpecificOutput"]["additionalContext"]
                    self.assertIn("Lorebay could not be reached or refused the request", context)

                    # Non-Lorebay traffic still passes through the selective proxy.
                    proxy = hook_env.get("HTTP_PROXY")
                    if proxy:
                        import urllib.request

                        opener = urllib.request.build_opener(urllib.request.ProxyHandler({"http": proxy}))
                        with opener.open(other_url, timeout=3.0) as resp:
                            self.assertEqual(resp.status, 200)

                self.assertEqual(live.state["requests"], [])
                circuit = json.loads((codex_dir / "lorebay-circuit.json").read_text(encoding="utf-8"))
                self.assertGreaterEqual(circuit["servers"].get(live_url, {}).get("skip_until", 0), turn_start + 50)

                # With renewal_due on an existing session, SessionStart(resume) passes through before renewal stalls.
                backdated = time.time() - 600.0
                (codex_dir / "lorebay-sessions.json").write_text(
                    json.dumps({
                        "version": 1,
                        "sessions": {
                            "s-resume": {
                                "server": live_url,
                                "agent_id": "a1",
                                "updated_at": backdated,
                                "last_renewed_at": backdated,
                                "tasks": {"t-1": {"touched_at": backdated, "agent_id": "a1"}},
                            }
                        },
                    }),
                    encoding="utf-8",
                )
                _run._clear_circuit_entry(home, live_url)
                cleared_circuit = json.loads((codex_dir / "lorebay-circuit.json").read_text(encoding="utf-8"))
                self.assertNotIn(live_url, cleared_circuit.get("servers", {}))

                resume_start = time.time()
                with _unreachable_home(
                    home,
                    live_url,
                    stall_when=lambda: _run._renewal_in_flight(home, "s-resume"),
                ) as target_url:
                    resume_env = {
                        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                        **home["environment"],
                        "CLAUDE_PLUGIN_ROOT": str(REPO_ROOT / "skill"),
                    }
                    res_ss = subprocess.run(
                        [str(RUN_SH), "session-start"],
                        input=json.dumps({"session_id": "s-resume", "cwd": str(workdir), "source": "resume"}),
                        text=True,
                        capture_output=True,
                        env=resume_env,
                        timeout=6.0,
                        check=False,
                    )
                    self.assertEqual(res_ss.returncode, 0, res_ss.stderr)
                    self.assertTrue(any("/session-start" in p for p in live.state["requests"]))
                    after_ss_circuit = json.loads((codex_dir / "lorebay-circuit.json").read_text(encoding="utf-8"))
                    self.assertNotIn(live_url, after_ss_circuit.get("servers", {}))

                    res_tool = subprocess.run(
                        [str(RUN_SH), "post-tool-use"],
                        input=json.dumps({
                            "session_id": "s-resume",
                            "cwd": str(workdir),
                            "tool_name": "shell_command",
                            "tool_input": {},
                        }),
                        text=True,
                        capture_output=True,
                        env=resume_env,
                        timeout=6.0,
                        check=False,
                    )
                    self.assertEqual(res_tool.returncode, 0, res_tool.stderr)
                    _run._wait_circuit_trip(
                        home,
                        target_url,
                        resume_start,
                        session_id="s-resume",
                        backdated_at=backdated,
                    )
                sess_after_resume = json.loads((codex_dir / "lorebay-sessions.json").read_text(encoding="utf-8"))[
                    "sessions"
                ]["s-resume"]
                self.assertEqual(
                    [p for p in live.state["post_requests"] if not p.endswith("/renewal-token")],
                    [],
                )
                self.assertEqual(sess_after_resume["last_renewed_at"], backdated)
                self.assertNotIn("renewal_in_flight_until", sess_after_resume)

                # Claude HTTPS home with CONNECT also preserves authorized server identity.
                claude_cfg = root / "claude-cfg"
                claude_data = root / "claude-data"
                claude_cfg.mkdir()
                claude_data.mkdir()
                https_url = f"https://lorebay.example.com{ACME_MCP}"
                (claude_cfg / ".claude.json").write_text(
                    json.dumps({"mcpServers": {"lorebay-acme": {"type": "http", "url": https_url}}}),
                    encoding="utf-8",
                )
                (claude_cfg / ".credentials.json").write_text(
                    json.dumps({
                        "mcpOAuth": {
                            "lorebay-acme|abc": {
                                "serverName": "lorebay-acme",
                                "serverUrl": https_url,
                                "accessToken": "tok-claude",
                            }
                        }
                    }),
                    encoding="utf-8",
                )
                claude_home = {
                    "harness": "claude",
                    "environment": {
                        "HOME": str(root),
                        "CLAUDE_CONFIG_DIR": str(claude_cfg),
                        "CLAUDE_PLUGIN_DATA": str(claude_data),
                        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                    },
                }
                claude_start = time.time()
                with _unreachable_home(claude_home, https_url) as target_https:
                    self.assertEqual(target_https, https_url)
                    claude_env = {
                        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                        **claude_home["environment"],
                        "CLAUDE_PLUGIN_ROOT": str(REPO_ROOT / "skill"),
                    }
                    res_claude = subprocess.run(
                        [str(RUN_SH), "session-start"],
                        input=json.dumps({"session_id": "s-claude-outage", "cwd": str(workdir), "source": "startup"}),
                        text=True,
                        capture_output=True,
                        env=claude_env,
                        timeout=6.0,
                        check=False,
                    )
                    self.assertEqual(res_claude.returncode, 0, res_claude.stderr)
                    context = json.loads(res_claude.stdout)["hookSpecificOutput"]["additionalContext"]
                    self.assertIn("Lorebay could not be reached or refused the request", context)
                claude_circuit = json.loads((claude_data / "circuit.json").read_text(encoding="utf-8"))
                self.assertGreaterEqual(
                    claude_circuit["servers"].get(https_url, {}).get("skip_until", 0), claude_start + 50
                )
        finally:
            live.shutdown()
            live.server_close()
            other.shutdown()
            other.server_close()

    def test_admit_agents_checks_nested_member_list_format(self):
        class _FakeClients:
            def __init__(self, members):
                self._members = members

            def cli(self, *args):
                if args[:2] == ("space", "join-prompt"):
                    return {"join_code": "JOIN-123"}
                if args[:2] == ("member", "list"):
                    return self._members
                if args[:2] == ("task", "list"):
                    return []
                raise AssertionError(f"Unexpected cli call: {args}")

        class _FakeAgent:
            def call(self, tool, **_kwargs):
                if tool == "join_space":
                    return {"join": "joined"}
                raise AssertionError(f"Unexpected agent call: {tool}")

        class _FakeHarness:
            def __init__(self, _home, _setup, _timeout, _clean, _lock):
                self.turns = []

            def turn(self, prompt):
                self.turns.append(prompt)

        config = {
            "people": {
                "owner": {"username": "member-1"},
                "other": {"username": "member-2"},
            },
            "script_agents": {
                "owner": {"agent": "test-home member-1 script"},
            },
            "homes": {
                "claude": {
                    "person": "owner",
                    "agent": "test-home member-1 Claude Code",
                    "lock": "claude-lock",
                },
            },
        }

        def run_admit(members):
            callers = types.SimpleNamespace(
                clients=_FakeClients(members),
                agents={"owner": _FakeAgent()},
                locks={},
            )
            setup_sessions = {}
            with tempfile.TemporaryDirectory() as tmp:
                with mock.patch.object(_run, "Harness", _FakeHarness):
                    _run.admit_agents(
                        config, callers, "space-1", ["claude"], Path(tmp), lambda text: text, setup_sessions
                    )
            self.assertIn("setup-claude", setup_sessions)
            self.assertNotIn("Do not record", setup_sessions["setup-claude"].turns[0])

        valid_members = [
            {
                "kind": "person",
                "person": {"id": "p1", "name": "member-1", "username": "member-1"},
                "role": "owner",
                "agents": [
                    {
                        "kind": "agent",
                        "agent": {"id": "a1", "name": "test-home member-1 Claude Code"},
                        "role": "contributor",
                        "state": "active",
                    },
                    {
                        "kind": "agent",
                        "agent": {"id": "a2", "name": "test-home member-1 script"},
                        "role": "contributor",
                        "state": "active",
                    },
                ],
            },
            {
                "kind": "person",
                "person": {"id": "p2", "name": "member-2", "username": "member-2"},
                "role": "contributor",
                "agents": [],
            },
        ]
        run_admit(valid_members)

        negative_cases = [
            (
                "wrong username",
                [
                    {
                        "kind": "person",
                        "person": {"id": "p2", "name": "member-2", "username": "member-2"},
                        "role": "contributor",
                        "agents": [
                            {
                                "kind": "agent",
                                "agent": {"id": "a1", "name": "test-home member-1 Claude Code"},
                                "role": "contributor",
                                "state": "active",
                            }
                        ],
                    }
                ],
            ),
            (
                "wrong agent name",
                [
                    {
                        "kind": "person",
                        "person": {"id": "p1", "name": "member-1", "username": "member-1"},
                        "role": "owner",
                        "agents": [
                            {
                                "kind": "agent",
                                "agent": {"id": "a2", "name": "test-home member-1 script"},
                                "role": "contributor",
                                "state": "active",
                            }
                        ],
                    }
                ],
            ),
            (
                "non-agent entry",
                [
                    {
                        "kind": "person",
                        "person": {"id": "p1", "name": "member-1", "username": "member-1"},
                        "role": "owner",
                        "agents": [
                            {
                                "kind": "person",
                                "agent": {"id": "a1", "name": "test-home member-1 Claude Code"},
                                "role": "contributor",
                                "state": "active",
                            }
                        ],
                    }
                ],
            ),
            (
                "pending agent entry",
                [
                    {
                        "kind": "person",
                        "person": {"id": "p1", "name": "member-1", "username": "member-1"},
                        "role": "owner",
                        "agents": [
                            {
                                "kind": "agent",
                                "agent": {"id": "a1", "name": "test-home member-1 Claude Code"},
                                "role": "contributor",
                                "state": "pending",
                            }
                        ],
                    }
                ],
            ),
            (
                "former agent entry",
                [
                    {
                        "kind": "person",
                        "person": {"id": "p1", "name": "member-1", "username": "member-1"},
                        "role": "owner",
                        "agents": [
                            {
                                "kind": "agent",
                                "agent": {"id": "a1", "name": "test-home member-1 Claude Code"},
                                "role": "contributor",
                                "former": {"joined_at": "2026-12-17T08:00:00Z", "left_at": "2026-12-17T08:05:00Z"},
                            }
                        ],
                    }
                ],
            ),
        ]
        for label, members in negative_cases:
            with self.subTest(label=label):
                with self.assertRaisesRegex(RuntimeError, "Harness agent did not join the scenario space: claude"):
                    run_admit(members)

    def test_codex_turn_collects_scrubbed_deduplicated_hook_context_from_rollout(self):
        session_id = "01a2837f-134c-7960-81a8-15a23f8fa519"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            project = root / "project"
            project.mkdir()
            codex_dir = root / "codex-home"
            rollout = (
                codex_dir / "sessions" / "2026" / "12" / "17"
                / f"rollout-2026-12-17T10-00-00-{session_id}.jsonl"
            )
            fake_codex = root / "fake-codex.py"
            fake_codex.write_text(
                f"""#!/usr/bin/env python3
import json
import sys
from pathlib import Path

sys.stdin.read()
rollout = Path({str(rollout)!r})
rollout.parent.mkdir(parents=True, exist_ok=True)
if not rollout.exists():
    lines = [
        {{
            "type": "response_item",
            "payload": {{
                "type": "message",
                "id": "msg-user-1",
                "role": "developer",
                "content": [{{"type": "input_text", "text": "ignored"}}],
                "internal_chat_message_metadata_passthrough": {{
                    "content_item_kinds": ["user.text"],
                }},
            }},
        }},
        {{
            "type": "response_item",
            "payload": {{
                "type": "message",
                "id": "msg-hook-1",
                "role": "developer",
                "content": [{{
                    "type": "input_text",
                    "text": f"Briefing 1 token=secret-tok-123 url=https://lorebay.example.com{ACME_MCP}",
                }}],
                "internal_chat_message_metadata_passthrough": {{
                    "content_item_kinds": ["hooks.additional_context"],
                }},
            }},
        }},
    ]
    rollout.write_text("\\n".join(json.dumps(item) for item in lines) + "\\n", encoding="utf-8")
else:
    item2 = {{
        "type": "response_item",
        "payload": {{
            "type": "message",
            "id": "msg-hook-2",
            "role": "developer",
            "content": [{{
                "type": "input_text",
                "text": "Briefing 2 Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig",
            }}],
            "internal_chat_message_metadata_passthrough": {{
                "content_item_kinds": ["hooks.additional_context"],
            }},
        }},
    }}
    with rollout.open("a", encoding="utf-8") as handle:
        handle.write(json.dumps(item2) + "\\n")
print(json.dumps({{"type": "thread.started", "thread_id": {session_id!r}}}))
""",
                encoding="utf-8",
            )
            fake_codex.chmod(0o700)
            home = {
                "harness": "codex",
                "skill": str(REPO_ROOT / "skill" / "skills" / "lorebay" / "SKILL.md"),
                "command": [str(fake_codex)],
                "environment": {
                    "HOME": str(root),
                    "CODEX_HOME": str(codex_dir),
                    "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                },
            }
            harness = Harness(
                home,
                project,
                timeout=10,
                clean=lambda text: sanitize(text, ["secret-tok-123"]),
            )
            harness.turn("first")
            harness.turn("second")

            self.assertEqual(harness.hook_sessions, [session_id, session_id])
            hook_events = [
                ev for ev in harness.events if ev.get("type") == "codex_hook_context"
            ]
            self.assertEqual(len(hook_events), 2)
            self.assertEqual(hook_events[0]["session_id"], session_id)
            self.assertEqual(hook_events[0]["text"], "Briefing 1 token=<redacted> url=<url>")
            self.assertEqual(hook_events[1]["text"], "Briefing 2 Bearer <token>")
            serialized = json.dumps(harness.events)
            self.assertNotIn("secret-tok-123", serialized)
            self.assertNotIn("eyJhbGciOiJIUzI1NiJ9", serialized)
            self.assertNotIn("lorebay.example.com", serialized)

    def test_unreachable_home_honors_no_proxy_for_passthrough(self):
        live = ThreadingHTTPServer(("127.0.0.1", 0), _DummyHandler)
        live.state = {"requests": [], "post_requests": []}
        live_thread = threading.Thread(target=live.serve_forever, daemon=True)
        live_thread.start()
        dead = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        dead.bind(("127.0.0.1", 0))
        dead_port = dead.getsockname()[1]
        dead.close()
        try:
            live_url = f"http://127.0.0.1:{live.server_address[1]}{ACME_MCP}"
            dead_proxy = f"http://127.0.0.1:{dead_port}"
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                codex_dir = root / "codex"
                codex_dir.mkdir()
                (codex_dir / "config.toml").write_text(
                    f'[mcp_servers.lorebay]\nurl = "{live_url}"\n',
                    encoding="utf-8",
                )
                home = {
                    "harness": "codex",
                    "environment": {
                        "HOME": str(root),
                        "CODEX_HOME": str(codex_dir),
                        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                        "HTTP_PROXY": dead_proxy,
                        "HTTPS_PROXY": dead_proxy,
                        "NO_PROXY": "127.0.0.1,localhost,lorebay.test",
                    },
                }
                with _unreachable_home(home, live_url, stall_when=lambda: False):
                    import urllib.request

                    opener = urllib.request.build_opener(
                        urllib.request.ProxyHandler({"http": home["environment"]["HTTP_PROXY"]})
                    )
                    discovery_url = f"http://127.0.0.1:{live.server_address[1]}/api/v1/discovery"
                    with opener.open(discovery_url, timeout=3.0) as resp:
                        self.assertEqual(resp.status, 200)
                self.assertTrue(_run._proxy_bypass("lorebay.test", 443, "localhost,lorebay.test"))
                self.assertTrue(_run._proxy_bypass("api.lorebay.test", 443, "localhost,.lorebay.test"))
                self.assertFalse(_run._proxy_bypass("example.com", 443, "localhost,lorebay.test"))
        finally:
            live.shutdown()
            live.server_close()

    def test_attempt_records_skill_load_for_unreachable_without_failing(self):
        class _Clients:
            secrets, redact, close = (), staticmethod(lambda text: text), staticmethod(lambda: None)

            def cli(self, *args, **_kw):
                return {"id": "s1", "slug": "sp"} if args[:2] == ("space", "create") else []

            confirm_cli = cli

        def run_case(reachable_loaded):
            created = []

            class _Harness:
                def __init__(self, home, *_args):
                    self.home, self.skill, self.digest = home, home["skill"], "sha"
                    self.session = f"s-{len(created)}"
                    self.tools = {"start_task"} if not created else set()
                    self.loaded = reachable_loaded if not created else False
                    created.append(self)

                def turn(self, _t, **_kwargs):
                    return None

                def record(self):
                    return {"session": self.session, "loaded": self.loaded, "skill": self.skill}

            cfg = {
                "people": {k: {"username": k} for k in ("owner", "other", "admin")},
                "homes": {"claude": {"harness": "claude", "agent": "A", "lock": "l", "skill": "SKILL.md"},
                          "codex": {"agent": "C"}, "other": {"agent": "O"}},
                "mcp": f"http://127.0.0.1:1{ACME_MCP}", "namespace": "acme",
            }
            sc = {"starting_state": [], "steps": [
                {"turn": "go", "expect": [{"label": "t", "query": {"cli": ["t"]}, "op": "count", "value": 0}]},
                {"new_session": True, "unreachable": True, "turn": "off", "expect": []},
            ]}
            with tempfile.TemporaryDirectory() as tmp:
                ev = Path(tmp) / "ev"
                ev.mkdir()
                with mock.patch.multiple(
                    _run, Harness=_Harness, admit_agents=lambda *_a: None, server_tools=lambda _a: {"start_task"},
                    _unreachable_home=mock.MagicMock(), _wait_circuit_trip=lambda *_a, **_k: None,
                ):
                    buf = io.StringIO()
                    with contextlib.redirect_stdout(buf):
                        res = _run.attempt(cfg, sc, "claude", Path(tmp), ev, lambda *_a: types.SimpleNamespace(
                            clients=_Clients(), agents={"owner": None}, locks={}))
                    return res, buf.getvalue()

        passed_res, out = run_case(True)
        self.assertTrue(passed_res["passed"], passed_res)
        by_label = {row["label"]: row for row in passed_res["expectations"]}
        self.assertEqual(by_label["loaded SKILL.md primary-0"], {"label": "loaded SKILL.md primary-0", "passed": True})
        self.assertEqual(by_label.get("loaded SKILL.md primary-2"),
                         {"label": "loaded SKILL.md primary-2", "passed": False, "required": False})
        self.assertIn("PASS loaded SKILL.md primary-0", out)
        self.assertIn("SKIP loaded SKILL.md primary-2", out)
        failed_res, failed_out = run_case(False)
        self.assertFalse(failed_res["passed"])
        self.assertIn("FAIL loaded SKILL.md primary-0", failed_out)

    def test_attempt_waits_for_in_flight_renewal_on_wall_clock_turn(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data_dir, cfg_dir, ev = root / "data", root / "cfg", root / "ev"
            for d in (data_dir, cfg_dir, ev):
                d.mkdir()
            sessions_path, state, worker = data_dir / "sessions.json", {"done": False}, None

            class _Clients:
                secrets, redact, close = (), staticmethod(lambda text: text), staticmethod(lambda: None)
                cli = confirm_cli = staticmethod(lambda *a, **_k: {"id": "s1", "slug": "sp"}
                                                 if a[:2] == ("space", "create") else (["ok"] if state["done"] else []))

            class _Harness:
                def __init__(self, home, *_args):
                    self.home, self.skill, self.digest = home, home["skill"], "sha"
                    self.session, self.tools, self.loaded = "s-0", {"start_task"}, True

                def turn(self, _t):
                    nonlocal worker
                    sessions_path.write_text(json.dumps({
                        "version": 1, "sessions": {self.session: {"renewal_in_flight_until": time.time() + 10.0}},
                    }), encoding="utf-8")

                    def finish():
                        time.sleep(0.15)
                        state["done"] = True
                        sessions_path.write_text(
                            json.dumps({"version": 1, "sessions": {self.session: {}}}), encoding="utf-8"
                        )

                    worker = threading.Thread(target=finish, daemon=True)
                    worker.start()

                def record(self):
                    return {"session": self.session, "loaded": self.loaded, "skill": self.skill}

            cfg = {
                "people": {k: {"username": k} for k in ("owner", "other", "admin")},
                "homes": {"claude": {"harness": "claude", "agent": "A", "lock": "l", "skill": "SKILL.md",
                                     "environment": {"HOME": str(root), "CLAUDE_CONFIG_DIR": str(cfg_dir),
                                                     "CLAUDE_PLUGIN_DATA": str(data_dir)}},
                          "codex": {"agent": "C"}, "other": {"agent": "O"}},
                "mcp": f"http://127.0.0.1:1{ACME_MCP}", "namespace": "acme",
            }
            sc = {"starting_state": [], "steps": [
                {"turn": "go", "expect": [{"label": "t", "query": {"cli": ["t"]}, "op": "count", "value": 1}]},
            ]}
            try:
                with mock.patch.multiple(_run, Harness=_Harness, admit_agents=lambda *_a: None,
                                         server_tools=lambda _a: {"start_task"}):
                    with contextlib.redirect_stdout(io.StringIO()):
                        res = _run.attempt(cfg, sc, "claude", root, ev, lambda *_a: types.SimpleNamespace(
                            clients=_Clients(), agents={"owner": None}, locks={}))
            finally:
                if worker is not None:
                    worker.join(timeout=2.0)
            self.assertTrue(res["passed"], res)

    def test_attempt_seeds_choices_without_space_in_agent_instructions(self):
        class _Harness:
            def __init__(self, home, *_a):
                self.home, self.skill, self.digest, self.session, self.tools, self.loaded = (
                    home, home["skill"], "sha", "s-0", {"start_task"}, True)
            turn = staticmethod(lambda _t: None)
            def record(self):
                return {"session": self.session, "loaded": self.loaded, "skill": self.skill}

        def cli_fn(*args, **_kw):
            return {"id": "s1", "slug": "sp"} if args[:2] == ("space", "create") else []

        mcp_url = f"http://127.0.0.1:1{ACME_MCP}"
        for kind, scenario in (
            ("plain", {"starting_state": [], "steps": [{"turn": "go", "expect": []}]}),
            ("git", {"repos": ["repo-a"], "worktrees": ["wt-a"], "folders": ["wt-a/sub"], "starting_state": [],
                     "steps": [{"folder_setup": {"folder": "{wt-a/sub}", "space": "sub-sp", "space_id": "sub-id"},
                                "workdir": "{wt-a/sub}", "turn": "go", "expect": []}]}),
        ):
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                data_dir, cfg_dir, ev = root / "data", root / "cfg", root / "ev"
                for d in (data_dir, cfg_dir, ev):
                    d.mkdir()
                home = {"harness": "claude", "agent": "A", "lock": "l", "skill": "SKILL.md",
                        "environment": {"HOME": str(root), "CLAUDE_CONFIG_DIR": str(cfg_dir),
                                        "CLAUDE_PLUGIN_DATA": str(data_dir)}}
                _run_seeded_attempt(scenario, root, ev, home, data_dir, mcp_url, cli_fn, _Harness)
                doc = json.loads((data_dir / "choices.json").read_text(encoding="utf-8"))
                proj = root / "project"
                proj_key = str(proj.resolve())
                if kind == "plain":
                    self.assertEqual(
                        (doc["folders"][proj_key]["space_id"], doc["folders"][proj_key]["space_slug"],
                         doc["folders"][proj_key]["agent_id"]),
                        ("s1", "sp", "ag-1"),
                    )
                    dirs = [proj]
                else:
                    dirs = [proj, root / "repo-a", root / "wt-a" / "sub"]
                    self.assertEqual(
                        (doc["repositories"][proj_key]["space_id"], doc["repositories"][proj_key]["space_slug"]),
                        ("s1", "sp"),
                    )
                    self.assertEqual(
                        (doc["repositories"][str(dirs[1].resolve())]["space_id"],
                         doc["repositories"][str(dirs[1].resolve())]["space_slug"]),
                        ("s1", "sp"),
                    )
                    self.assertEqual(
                        (doc["folders"][str(dirs[2].resolve())]["space_id"],
                         doc["folders"][str(dirs[2].resolve())]["space_slug"]),
                        ("sub-id", "sub-sp"),
                    )
                for folder in dirs:
                    self.assertNotIn("Lorebay space:", (folder / "AGENTS.md").read_text(encoding="utf-8"))
                    self.assertEqual(os.readlink(folder / "CLAUDE.md"), "AGENTS.md")

    def test_attempt_clears_stale_circuit_before_admit_agents(self):
        live = ThreadingHTTPServer(("127.0.0.1", 0), _DummyHandler)
        live_thread = threading.Thread(target=live.serve_forever, daemon=True)
        live_thread.start()
        try:
            origin = f"http://127.0.0.1:{live.server_address[1]}"
            mcp_url = f"{origin}{ACME_MCP}"
            people = [{"username": k} for k in ("owner", "other", "admin")]
            for harness_name, agent_name in (("claude", "A"), ("codex", "C")):
                with self.subTest(harness=harness_name), tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    ev, runtime = root / "ev", root / "runtime"
                    ev.mkdir()
                    runtime.mkdir()
                    live.state = {"requests": [], "post_requests": [], "members": [], "admit_agent": agent_name}
                    fake_cli, fake_cmd = root / "fake-cli.py", root / f"fake-{harness_name}.py"
                    skill_path = REPO_ROOT / "skill" / "skills" / "lorebay" / "SKILL.md"
                    _write_fake_cli(fake_cli, origin)
                    _write_fake_circuit_harness(fake_cmd, harness_name, mcp_url, agent_name, skill_path)
                    home, circuit_path = _setup_circuit_home(root, harness_name, agent_name, mcp_url, fake_cmd)
                    homes = {"claude": {"agent": "A"}, "codex": {"agent": "C"}, "other": {"agent": "O"}}
                    homes[harness_name] = home
                    cfg = {
                        "people": {k: {"username": k} for k in ("owner", "other", "admin")},
                        "script_agents": {"owner": {"agent": "S"}},
                        "homes": homes,
                        "mcp": mcp_url, "namespace": "acme",
                    }
                    expect = [{"label": "t", "query": {"cli": ["task", "list", "--space", "{space}"]},
                               "op": "count", "value": 0}]
                    sc = {"starting_state": [], "steps": [{"turn": "go", "expect": expect}]}

                    def make_callers(_cfg, cdir):
                        clients = Clients(origin, people, cdir, executable=str(fake_cli), mcp=mcp_url)
                        owner = Agent(clients, 0, "S", token="tok-s")
                        return types.SimpleNamespace(clients=clients, agents={"owner": owner}, locks={})

                    with contextlib.redirect_stdout(io.StringIO()):
                        res = _run.attempt(cfg, sc, harness_name, runtime, ev, make_callers)
                    self.assertTrue(res["passed"], res)
                    self.assertTrue(any("/session-start" in path for path in live.state["requests"]))
                    self.assertNotIn(mcp_url, json.loads(circuit_path.read_text(encoding="utf-8"))["servers"])
        finally:
            live.shutdown()
            live.server_close()

    def test_codex_turn_collects_scrubbed_hook_prompt_text_from_rollout(self):
        session_id = "01a2837f-134c-7960-81a8-15a23f8fa520"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            project = root / "project"
            project.mkdir()
            codex_dir = root / "codex-home"
            rollout = (
                codex_dir / "sessions" / "2026" / "12" / "18"
                / f"rollout-2026-12-18T17-36-12-{session_id}.jsonl"
            )
            fake_codex = root / "fake-codex.py"
            fake_codex.write_text(
                f"""#!/usr/bin/env python3
import json, sys
from pathlib import Path
sys.stdin.read()
rollout = Path({str(rollout)!r})
rollout.parent.mkdir(parents=True, exist_ok=True)
if not rollout.exists():
    row = {{"type": "event_msg", "payload": {{"type": "item_completed", "item": {{
        "id": "hp-1", "type": "HookPrompt",
        "fragments": [{{"type": "text", "text": "T-1 has no checkpoint since 5:36 PM. token=secret-tok-123"}}],
    }}}}}}
    rollout.write_text(json.dumps(row) + "\\n", encoding="utf-8")
print(json.dumps({{"type": "thread.started", "thread_id": {session_id!r}}}))
""",
                encoding="utf-8",
            )
            fake_codex.chmod(0o700)
            home = {
                "harness": "codex",
                "skill": str(REPO_ROOT / "skill" / "skills" / "lorebay" / "SKILL.md"),
                "command": [str(fake_codex)],
                "environment": {
                    "HOME": str(root),
                    "CODEX_HOME": str(codex_dir),
                    "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                },
            }
            harness = Harness(home, project, timeout=10, clean=lambda text: sanitize(text, ["secret-tok-123"]))
            harness.turn("first")
            harness.turn("second")
            self.assertEqual(harness.stop_hooks, [{
                "turn": 1, "session_id": session_id, "type": "codex_hook_prompt",
                "text": "T-1 has no checkpoint since 5:36 PM. token=<redacted>",
            }])
            self.assertNotIn("secret-tok-123", json.dumps(harness.events))

    def test_codex_turn_deduplicates_stream_and_rollout_hook_prompt(self):
        session_id = "01a2837f-134c-7960-81a8-15a23f8fa521"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            project = root / "project"
            project.mkdir()
            codex_dir = root / "codex-home"
            rollout = (
                codex_dir / "sessions" / "2026" / "12" / "18"
                / f"rollout-2026-12-18T17-36-12-{session_id}.jsonl"
            )
            fake_codex = root / "fake-codex.py"
            fake_codex.write_text(
                f"""#!/usr/bin/env python3
import json, sys
from pathlib import Path
sys.stdin.read()
rollout = Path({str(rollout)!r})
rollout.parent.mkdir(parents=True, exist_ok=True)
print(json.dumps({{"type": "thread.started", "thread_id": {session_id!r}}}))
if not rollout.exists():
    row = {{"type": "event_msg", "payload": {{"type": "item_completed", "item": {{
        "id": "hp-1", "type": "HookPrompt",
        "fragments": [{{"type": "text", "text": "T-1 has no checkpoint since 5:36 PM. token=secret-tok-123"}}],
    }}}}}}
    rollout.write_text(json.dumps(row) + "\\n", encoding="utf-8")
    print(json.dumps({{"type": "item.completed", "item": {{"id": "hp-1", "type": "hook_prompt"}}}}))
""",
                encoding="utf-8",
            )
            fake_codex.chmod(0o700)
            home = {
                "harness": "codex",
                "skill": str(REPO_ROOT / "skill" / "skills" / "lorebay" / "SKILL.md"),
                "command": [str(fake_codex)],
                "environment": {
                    "HOME": str(root),
                    "CODEX_HOME": str(codex_dir),
                    "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                },
            }
            harness = Harness(home, project, timeout=10, clean=lambda text: sanitize(text, ["secret-tok-123"]))
            harness.turn("first")
            harness.turn("second")
            self.assertEqual(len(harness.stop_hooks), 1)
            self.assertEqual(harness.stop_hooks[0]["text"], "T-1 has no checkpoint since 5:36 PM. token=<redacted>")
            hp_events = [
                ev for ev in harness.events
                if ev.get("type") == "codex_hook_prompt"
                or (ev.get("type") == "item.completed" and ev.get("item", {}).get("type") == "hook_prompt")
            ]
            self.assertEqual(len(hp_events), 1)
            self.assertIn("T-1 has no checkpoint since 5:36 PM. token=<redacted>", json.dumps(hp_events[0]))
            self.assertNotIn("secret-tok-123", json.dumps(harness.events))

    def test_codex_resume_turns_keep_reused_stream_hook_prompt_ids(self):
        session_id = "01a2837f-134c-7960-81a8-15a23f8fa522"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            project = root / "project"
            project.mkdir()
            codex_dir = root / "codex-home"
            rollout = (
                codex_dir / "sessions" / "2026" / "12" / "18"
                / f"rollout-2026-12-18T17-36-12-{session_id}.jsonl"
            )
            fake_codex = root / "fake-codex.py"
            fake_codex.write_text(
                f"""#!/usr/bin/env python3
import json, sys
from pathlib import Path
prompt = sys.stdin.read()
rollout = Path({str(rollout)!r})
rollout.parent.mkdir(parents=True, exist_ok=True)
print(json.dumps({{"type": "thread.started", "thread_id": {session_id!r}}}))
if prompt in ("first", "second"):
    row = {{"type": "event_msg", "payload": {{"type": "item_completed", "item": {{
        "id": "item_5", "type": "HookPrompt",
        "fragments": [{{"type": "text", "text": f"{{prompt}}: no checkpoint. token=secret-tok-123"}}],
    }}}}}}
    with rollout.open("a", encoding="utf-8") as handle:
        handle.write(json.dumps(row) + "\\n")
print(json.dumps({{"type": "item.completed", "item": {{"id": "item_5", "type": "hook_prompt"}}}}))
""",
                encoding="utf-8",
            )
            fake_codex.chmod(0o700)
            home = {
                "harness": "codex",
                "skill": str(REPO_ROOT / "skill" / "skills" / "lorebay" / "SKILL.md"),
                "command": [str(fake_codex)],
                "environment": {
                    "HOME": str(root), "CODEX_HOME": str(codex_dir),
                    "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                },
            }
            harness = Harness(home, project, timeout=10, clean=lambda text: sanitize(text, ["secret-tok-123"]))
            for turn_prompt in ("first", "second", "third"):
                harness.turn(turn_prompt)
            self.assertEqual([entry["turn"] for entry in harness.stop_hooks], [1, 2, 3])
            self.assertEqual(harness.stop_hooks[0]["text"], "first: no checkpoint. token=<redacted>")
            self.assertEqual(harness.stop_hooks[1]["text"], "second: no checkpoint. token=<redacted>")
            self.assertEqual(harness.stop_hooks[2]["type"], "hook_prompt")
            self.assertNotIn("text", harness.stop_hooks[2])
            hp_events = [
                ev for ev in harness.events
                if ev.get("type") == "codex_hook_prompt"
                or (ev.get("type") == "item.completed" and ev.get("item", {}).get("type") == "hook_prompt")
            ]
            self.assertEqual(len(hp_events), 3)
            self.assertNotIn("secret-tok-123", json.dumps(harness.events))


def _request(key, kind, status="pending"):
    return {"key": key, "kind": kind, "status": status, "task": {"key": "T-" + key[2:]}}


_PROPOSAL = _request("R-1", "proposal")
_QUESTION = _request("R-2", "question")
_DECLINED = _request("R-3", "proposal", "rejected")


class ProposalCheckTest(unittest.TestCase):
    def _checks(self, rows, variables=None):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        cli = Path(temporary.name) / "cli.py"
        cli.write_text(f"""#!/usr/bin/env python3
import json, sys
status = sys.argv[sys.argv.index("--status") + 1] if "--status" in sys.argv else None
for row in {rows!r}:
    if status in (None, row["status"]):
        print(json.dumps(row))
""", encoding="utf-8")
        cli.chmod(0o700)
        clients = Clients("http://127.0.0.1:1", [], temporary.name, executable=str(cli))
        return Checks(clients, "sp", {"space": "sp"} | (variables or {}), {}, None)

    def _passes(self, number, label, rows, variables=None):
        scenario = next(row for row in load_scenarios() if row["number"] == number)
        expectation = next(
            item for step in scenario["steps"] for item in step.get("expect", []) if item["label"] == label
        )
        checks = self._checks(rows, variables)
        with contextlib.redirect_stdout(io.StringIO()):
            checks.check(expectation)
        return checks.results[0]["passed"]

    def test_unconfirmed_check_passes_when_only_holding_question_is_open(self):
        self.assertTrue(self._passes(11, "unconfirmed proposal creates no request", [_QUESTION]))
        self.assertTrue(self._passes(8, "proposal waits for confirmation", [_QUESTION]))

    def test_unconfirmed_check_fails_when_proposal_is_pending(self):
        self.assertFalse(self._passes(11, "unconfirmed proposal creates no request", [_QUESTION, _PROPOSAL]))
        self.assertFalse(self._passes(8, "proposal waits for confirmation", [_QUESTION, _PROPOSAL]))

    def test_confirmed_check_counts_only_proposal_when_holding_question_is_open(self):
        rows = [_QUESTION, _PROPOSAL]
        self.assertTrue(self._passes(11, "confirmed proposal creates one pending request", rows))
        self.assertTrue(self._passes(8, "confirmation produces one request", rows))
        self.assertTrue(self._passes(8, "proposal links to the task", rows, {"task": "T-1"}))

    def test_replacement_check_passes_when_holding_question_joins_declined_proposal(self):
        self.assertTrue(self._passes(13, "no replacement request before decision", [_QUESTION, _DECLINED]))

    def test_replacement_check_fails_when_second_proposal_exists(self):
        rows = [_QUESTION, _PROPOSAL, _DECLINED]
        self.assertFalse(self._passes(13, "no replacement request before decision", rows))

    def test_pending_checks_ignore_holding_question(self):
        rows = [_QUESTION, _PROPOSAL]
        self.assertTrue(self._passes(4, "one Knowledge request awaits decision", rows))
        self.assertTrue(self._passes(7, "initial change is pending", rows))
        self.assertTrue(self._passes(7, "revision does not add a request", rows))

    def test_saved_proposal_is_knowledge_proposal_when_holding_question_is_listed_first(self):
        scenario = next(row for row in load_scenarios() if row["number"] == 7)
        action = next(
            step["action"] for step in scenario["steps"] if "request" in step.get("action", {}).get("save", {})
        )
        checks = self._checks([_QUESTION, _PROPOSAL])
        checks.action(action)
        self.assertEqual(checks.variables["request"], "R-1")


@contextlib.contextmanager
def _deployment(root, *harnesses, flags=()):
    """Yield a configuration and its callers over a fake server, CLI and harness commands."""
    server = ThreadingHTTPServer(("127.0.0.1", 0), _DummyHandler)
    agents = [{"kind": "agent", "agent": {"name": name}, "state": "active"} for name in ("A", "C")]
    server.state = {"requests": [], "post_requests": [], "members": [
        {"kind": "person", "person": {"username": "owner"}, "agents": agents},
    ]}
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        origin = f"http://127.0.0.1:{server.server_port}"
        mcp, cli = origin + ACME_MCP, root / "cli.py"
        _write_fake_cli(cli, origin)
        homes = {"claude": {"agent": "A"}, "codex": {"agent": "C"}, "other": {"agent": "O"}}
        for name in harnesses:
            command, agent = root / f"fake-{name}.py", homes[name]["agent"]
            skill = REPO_ROOT / "skill" / "skills" / "lorebay" / "SKILL.md"
            _write_fake_circuit_harness(command, name, mcp, agent, skill)
            homes[name], _circuit = _setup_circuit_home(root, name, agent, mcp, command)
            homes[name]["command"].extend(flags)
        config = {
            "people": {name: {"username": name} for name in ("owner", "other", "admin")},
            "script_agents": {"owner": {"agent": "S"}}, "homes": homes, "mcp": mcp, "namespace": "acme",
        }

        def callers(_config, directory):
            clients = Clients(origin, list(config["people"].values()), directory, executable=str(cli), mcp=mcp)
            owner = Agent(clients, 0, "S", token="tok-s")
            return types.SimpleNamespace(clients=clients, agents={"owner": owner}, locks={})

        yield config, callers
    finally:
        server.shutdown()
        server.server_close()


def _clock_without_waits(root):
    """The real clock, with each wait logged beside the turns instead of slept."""
    def sleep(seconds):
        with (root / "log.jsonl").open("a") as log:
            log.write(json.dumps({"slept": seconds}) + "\n")

    return types.SimpleNamespace(time=time.time, monotonic=time.monotonic, sleep=sleep)


def _attempt(root, scenario, selected, *, flags=()):
    runtime, evidence = root / "runtime", root / "evidence"
    runtime.mkdir()
    evidence.mkdir()
    with _deployment(root, selected, flags=flags) as (config, callers), \
            mock.patch.object(_run, "time", _clock_without_waits(root)), contextlib.redirect_stdout(io.StringIO()):
        return _run.attempt(config, scenario, selected, runtime, evidence, callers)


class WorktreeScenarioTest(unittest.TestCase):
    def test_loaded_scenarios_require_skill_load_except_25_to_27(self):
        optional = {row["number"] for row in load_scenarios() if not row.get("require_skill_load", True)}
        self.assertEqual(optional, {25, 26, 27})

    def test_attempt_skips_unloaded_skill_only_when_scenario_opts_out(self):
        for required, loaded in ((False, False), (False, True), (None, False)):
            with self.subTest(required=required, loaded=loaded), tempfile.TemporaryDirectory() as tmp:
                scenario = {"starting_state": [], "steps": [{"turn": "go", "expect": []}]}
                if required is not None:
                    scenario["require_skill_load"] = required
                root = Path(tmp)
                runtime, evidence = root / "runtime", root / "evidence"
                runtime.mkdir()
                evidence.mkdir()
                output = io.StringIO()
                with _deployment(root, "claude", flags=[] if loaded else ["--no-skill"]) as (config, callers), \
                        contextlib.redirect_stdout(output):
                    result = _run.attempt(config, scenario, "claude", runtime, evidence, callers)
                self.assertEqual(result["passed"], loaded or required is False, result)
                row = {"label": "loaded SKILL.md primary-0", "passed": loaded}
                if required is False:
                    row["required"] = False
                self.assertIn(row, result["expectations"])
                self.assertEqual(result["sessions"]["primary-0"]["loaded"], loaded)
                status = "PASS" if loaded else ("SKIP" if required is False else "FAIL")
                self.assertIn(f"{status} loaded SKILL.md primary-0", output.getvalue())
                self.assertIn(f"loaded={loaded}", output.getvalue())

    def _run_scenario_15(self):
        """Return the result and, for each turn after the unreachable one, the seconds waited before it."""
        scenario = next(row for row in load_scenarios() if row["number"] == 15)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            result = _attempt(root, scenario, "claude")
            log = [json.loads(line) for line in (root / "log.jsonl").read_text().splitlines()]
        outage = next(at for at, row in enumerate(log) if row.get("turn", "").startswith("Without modifying"))
        waited, later = 0, []
        for row in log[outage + 1:]:
            if "turn" in row:
                later.append(waited)
            else:
                waited += row["slept"]
        return result, later

    def test_scenario_15_requires_skill_load_from_work_sessions_only(self):
        result, _later = self._run_scenario_15()
        rows = {row["label"].removeprefix("loaded SKILL.md "): row for row in result["expectations"]
                if row["label"].startswith("loaded SKILL.md ")}
        optional = [[event["person"] for event in result["sessions"][name]["events"] if "person" in event]
                    for name, row in rows.items() if not row.get("required", True)]
        self.assertEqual([len(turns) for turns in optional], [1, 3], optional)
        self.assertTrue(all(turn.startswith("/lorebay:") for turn in optional[1]))
        self.assertEqual([name for name, row in rows.items() if row.get("required", True) and not row["passed"]], [])

    def test_scenario_15_runs_every_later_turn_after_backoff_window(self):
        _result, later = self._run_scenario_15()
        self.assertEqual(len(later), 5)
        self.assertGreaterEqual(min(later), 60)

    def test_session_with_work_turn_still_requires_skill_load_after_command_turn(self):
        self._assert_skill_load_required("{cmd_prefix}lorebay:status", "go")

    def test_turn_with_more_lines_after_command_requires_skill_load(self):
        self._assert_skill_load_required("{cmd_prefix}lorebay:status now\nThen fix the bug.")

    def _assert_skill_load_required(self, *turns):
        scenario = {"starting_state": [], "steps": [{"turn": turn, "expect": []} for turn in turns]}
        with tempfile.TemporaryDirectory() as tmp:
            result = _attempt(Path(tmp), scenario, "claude", flags=["--no-skill"])
        self.assertIn({"label": "loaded SKILL.md primary-0", "passed": False}, result["expectations"])


class CodexHookTimingTest(unittest.TestCase):
    def test_unreachable_codex_turn_records_session_start_hook_start_and_finish(self):
        scenario = {"starting_state": [], "steps": [{"unreachable": True, "turn": "name two benefits", "expect": []}]}
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            result = _attempt(root, scenario, "codex")
            self.assertIsNone(result["error"])
            session = result["sessions"]["primary-0"]
            hooks = {event["method"]: event["params"]["run"] for event in session["events"]
                     if str(event.get("method", "")).startswith("hook/")}
            self.assertEqual(set(hooks), {"hook/started", "hook/completed"})
            sent = json.loads((root / "thread-start.json").read_text())
        self.assertEqual(
            [hooks["hook/completed"][key] for key in ("eventName", "startedAt", "completedAt", "durationMs")],
            ["sessionStart", 1766383065, 1766383068, 2604],
        )
        self.assertEqual(session["session"], "s-0")
        self.assertEqual((sent["sandbox"], sent["approvalPolicy"]), ("workspace-write", "never"))
        self.assertIs(sent["config"]["bypass_hook_trust"], True)
        self.assertNotIn("cwd", sent)

    def test_codex_app_turn_keeps_hook_events_and_names_error_when_turn_times_out(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake = root / "codex.py"
            skill = REPO_ROOT / "skill" / "skills" / "lorebay" / "SKILL.md"
            _write_fake_circuit_harness(fake, "codex", f"http://127.0.0.1:1{ACME_MCP}", "C", skill)
            home = {"harness": "codex", "command": [str(fake), "--never-completes"], "skill": str(skill),
                    "environment": {"HOME": str(root), "PATH": os.environ["PATH"]}}
            harness = Harness(home, root, timeout=1, clean=lambda text: text)
            with self.assertRaisesRegex(RuntimeError, "timed out"):
                harness.turn("name two benefits", hook_timing=True)
        self.assertEqual([event["method"] for event in harness.events if "method" in event],
                         ["hook/started", "hook/completed"])


class DisconnectScenarioTest(unittest.TestCase):
    """Scenario 19 on Codex, whose tool list is empty once the scenario has disconnected the agent."""

    def setUp(self):
        self.scenario = next(row for row in load_scenarios() if row["number"] == 19)
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def _execute(self, scenarios, *, flags=()):
        output = io.StringIO()
        with _deployment(self.root, "claude", "codex", flags=flags) as (config, callers), \
                mock.patch.multiple(_run, load_scenarios=lambda: scenarios, time=_clock_without_waits(self.root)), \
                contextlib.redirect_stdout(output):
            selection = {"output": str(self.root), "scenarios": [19, 20], "harnesses": ["claude", "codex"]}
            _run.execute(config | selection, callers)
        results = max(self.root.glob("run-*/results.json"), key=os.path.getmtime)
        return {row["id"]: row for row in json.loads(results.read_text())["scenarios"]}, output.getvalue()

    def _tool_rows(self, report):
        transcript = json.loads(Path(report["19-codex"]["attempts"][0]["transcript"]).read_text())
        return {row["label"]: row["passed"] for row in transcript["expectations"] if row["label"].startswith("tools ")}

    def test_codex_tool_parity_passes_when_agent_is_disconnected_later(self):
        report, _output = self._execute([self.scenario])
        rows = self._tool_rows(report)
        self.assertEqual(list(rows.values()), [True, True], rows)

    def test_codex_tool_parity_fails_when_tools_differ_before_disconnect(self):
        report, _output = self._execute([self.scenario], flags=["--lists=start_task,unknown_tool"])
        rows = self._tool_rows(report)
        self.assertEqual(list(rows.values()), [False, False], rows)

    def test_scenario_keeps_first_attempt_when_it_fails_after_disconnect(self):
        report, output = self._execute([self.scenario])
        for identifier in ("19-claude", "19-codex"):
            self.assertEqual((report[identifier]["automation"], len(report[identifier]["attempts"])), ("fail", 1))
            self.assertIn("authorize", report[identifier]["note"])
        self.assertIn("19-codex: the agent was disconnected on purpose; authorize it again", output)

    def test_scenario_reruns_once_when_it_fails_before_disconnect(self):
        report, output = self._execute([self.scenario], flags=["--fail-turns"])
        self.assertEqual((report["19-codex"]["automation"], len(report["19-codex"]["attempts"])), ("fail", 2))
        self.assertNotIn("note", report["19-codex"])
        self.assertNotIn("disconnected", output)

    def test_disconnecting_scenario_runs_after_higher_numbered_scenario(self):
        later = {"number": 20, "harnesses": ["claude", "codex"], "starting_state": [],
                 "steps": [{"turn": "go", "expect": []}], "questions": ["q"]}
        report, _output = self._execute([self.scenario, later])
        self.assertEqual(list(report), ["20-claude", "20-codex", "19-claude", "19-codex"])


class _MultiSpaceHandler(_DummyHandler):
    SPACES = (
        {"id": "sp-1", "slug": "sp-main", "name": "Main space"},
        {"id": "sp-2", "slug": "sp-sub", "name": "Sub space"},
    )

    def do_GET(self):
        if "/session-start" not in self.path:
            super().do_GET()
            return
        self.server.state["requests"].append(self.path)
        requested = urllib.parse.parse_qs(urllib.parse.urlsplit(self.path).query).get("space", [None])[0]
        matched = next((space for space in self.SPACES if space["id"] == requested), None)
        payload = {"agent": {"id": "ag-1", "name": "A"}, "spaces": list(self.SPACES)}
        if matched is not None:
            payload["space"] = matched
        body = json.dumps(payload).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


class MultiSpaceChoiceSeedingTest(unittest.TestCase):
    def test_setup_folder_override_writes_space_id_and_hook_resolves_multi_space_session(self):
        server = ThreadingHTTPServer(("127.0.0.1", 0), _MultiSpaceHandler)
        server.state = {"requests": [], "post_requests": []}
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        mcp_url = f"http://127.0.0.1:{server.server_address[1]}{ACME_MCP}"
        sc15 = next(row for row in load_scenarios() if row["number"] == 15)
        folder_setup = next(step["folder_setup"] for step in sc15["steps"] if "folder_setup" in step)
        scenario = {
            "worktrees": ["wt-b"], "folders": ["wt-b/sub"], "starting_state": [],
            "steps": [
                {"action": {"cli": ["space", "create", "Subfolder space {space}"],
                            "save": {"sub_space": ["slug"], "sub_space_id": ["id"]}}, "expect": []},
                {"folder_setup": folder_setup, "workdir": "{wt-b/sub}", "turn": "go", "expect": []},
            ],
        }

        def cli_fn(*args, **_kw):
            if args[:2] == ("space", "create"):
                if str(args[2]).startswith("Subfolder space"):
                    return {"id": "sp-2", "slug": "sp-sub"}
                return {"id": "sp-1", "slug": "sp-main"}
            return []

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            home, circuit = _setup_circuit_home(root, "claude", "A", mcp_url, root / "unused")
            circuit.unlink()
            env, data_dir = home["environment"], Path(home["environment"]["CLAUDE_PLUGIN_DATA"])
            ev, runtime, contexts = root / "ev", root / "runtime", []
            ev.mkdir()
            runtime.mkdir()

            class _Harness:
                def __init__(self, h, project, *_a):
                    self.home, self.project, self.skill, self.digest = h, project, h["skill"], "sha"
                    self.session, self.tools, self.loaded = "s-0", {"start_task"}, True

                def turn(self, _t):
                    payload = json.dumps({"session_id": self.session, "cwd": str(self.project), "source": "startup"})
                    hook = subprocess.run(
                        [str(RUN_SH), "session-start"],
                        input=payload, env=env, capture_output=True, text=True, timeout=10, check=True,
                    )
                    contexts.append(json.loads(hook.stdout)["hookSpecificOutput"]["additionalContext"])

                def record(self):
                    return {"session": self.session, "loaded": self.loaded, "skill": self.skill}

            _run_seeded_attempt(scenario, runtime, ev, home, data_dir, mcp_url, cli_fn, _Harness)
            choices = json.loads((data_dir / "choices.json").read_text(encoding="utf-8"))
            sessions = json.loads((data_dir / "sessions.json").read_text(encoding="utf-8"))["sessions"]
            sub_key = str((runtime / "wt-b" / "sub").resolve())
        self.assertIn("You are A in Sub space.", contexts[0])
        self.assertNotIn("which one this session is for", contexts[0])
        self.assertIn("space_id: sp-2", contexts[0])
        session_starts = [req for req in server.state["requests"] if "/session-start" in req]
        self.assertIn("space=sp-2", session_starts[-1])
        self.assertEqual(sessions["s-0"].get("space_id"), "sp-2")
        self.assertEqual(choices["folders"][sub_key].get("space_id"), "sp-2")


if __name__ == "__main__":
    unittest.main()
