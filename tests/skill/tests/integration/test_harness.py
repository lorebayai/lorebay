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

TESTS_SKILL_DIR = Path(__file__).resolve().parents[2]
REPO_ROOT = TESTS_SKILL_DIR.parent.parent
RUN_SH = REPO_ROOT / "skill" / "hooks" / "run.sh"

if str(TESTS_SKILL_DIR) not in sys.path:
    sys.path.insert(0, str(TESTS_SKILL_DIR))

from checks import Checks
from configuration import ConfigurationError, load_scenarios
from harness import Harness, _CodexAppSession, sanitize
from leases import HomeInUse, HomeLock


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
import json, sys, urllib.request
args = sys.argv[1:]
if args[:2] == ["space", "create"]:
    print(json.dumps({{"id": "s1", "slug": "sp"}}))
elif args[:2] == ["space", "join-prompt"]:
    print(json.dumps({{"join_code": "JOIN-1"}}))
elif args[:2] == ["member", "list"]:
    with urllib.request.urlopen({origin!r} + "/members", timeout=3.0) as resp:
        for row in json.loads(resp.read()):
            print(json.dumps(row))
elif args[:2] == ["task", "list"]:
    pass
else:
    print(json.dumps({{"ok": True}}))
"""
    path.write_text(script, encoding="utf-8")
    path.chmod(0o700)


def _write_fake_circuit_harness(
    path: Path, harness_name: str, mcp_url: str, agent_name: str, skill_path: Path,
) -> None:
    plugin_env = "CLAUDE_PLUGIN_ROOT" if harness_name == "claude" else "PLUGIN_ROOT"
    script = f"""#!/usr/bin/env python3
import json, os, subprocess, sys, urllib.request
if sys.argv[1:3] == ["app-server", "--stdio"]:
    for line in sys.stdin:
        req = json.loads(line)
        if req.get("method") == "initialize":
            print(json.dumps({{"id": req["id"], "result": {{}}}}), flush=True)
        elif req.get("method") == "mcpServerStatus/list":
            res = {{"data": [{{"name": "lorebay", "tools": ["start_task"]}}], "nextCursor": None}}
            print(json.dumps({{"id": req["id"], "result": res}}), flush=True)
    raise SystemExit(0)
prompt = sys.stdin.read()
hook = subprocess.run(
    [{str(RUN_SH)!r}, "session-start"],
    input=json.dumps({{"session_id": "s-0", "cwd": os.getcwd(), "source": "startup"}}),
    env=dict(os.environ, {plugin_env}={str(REPO_ROOT / "skill")!r}),
    text=True, capture_output=True, check=True,
)
if "Call Lorebay join_space" in prompt and hook.stdout.strip():
    params = {{"name": "join_space", "arguments": {{"code": "JOIN-1", "name": {agent_name!r}}}}}
    body = json.dumps({{"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params}}).encode("utf-8")
    req = urllib.request.Request({mcp_url!r}, data=body, headers={{"Content-Type": "application/json"}}, method="POST")
    urllib.request.urlopen(req, timeout=3.0).read()
if {harness_name!r} == "claude":
    print(json.dumps({{
        "type": "system", "subtype": "init", "session_id": "s-0",
        "tools": ["mcp__plugin_lorebay_lorebay__start_task"],
    }}))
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
    skill_path = REPO_ROOT / "skill" / "lorebay" / "SKILL.md"
    env = {"HOME": str(root), "PATH": os.environ.get("PATH", "/usr/bin:/bin")}
    if harness_name == "claude":
        cfg_dir, data_dir = root / "claude-cfg", root / "claude-data"
        cfg_dir.mkdir()
        data_dir.mkdir()
        settings = {"pluginConfigs": {"lorebay@lorebay": {"options": {"mcp_url": mcp_url}}}}
        creds = {"mcpOAuth": {"plugin:lorebay:lorebay|abc": {
            "serverName": "plugin:lorebay:lorebay", "serverUrl": mcp_url, "accessToken": "tok-c",
        }}}
        (cfg_dir / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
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


class SkillHarnessIntegrationTest(unittest.TestCase):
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
            live_url = f"http://127.0.0.1:{live.server_address[1]}/mcp/acme"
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
                    self.assertEqual(res.stdout, "")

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
                https_url = "https://lorebay.example.com/mcp/acme"
                (claude_cfg / "settings.json").write_text(
                    json.dumps({"pluginConfigs": {"lorebay@lorebay": {"options": {"mcp_url": https_url}}}}),
                    encoding="utf-8",
                )
                (claude_cfg / ".credentials.json").write_text(
                    json.dumps({
                        "mcpOAuth": {
                            "plugin:lorebay:lorebay|abc": {
                                "serverName": "plugin:lorebay:lorebay",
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
                    self.assertEqual(res_claude.stdout, "")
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
                    "text": "Briefing 1 token=secret-tok-123 url=https://lorebay.example.com/mcp/acme",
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
                "skill": str(REPO_ROOT / "skill" / "lorebay" / "SKILL.md"),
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
            live_url = f"http://127.0.0.1:{live.server_address[1]}/mcp/acme"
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
                "mcp": "http://127.0.0.1:1/mcp/acme", "namespace": "acme",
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
                cli = staticmethod(lambda *a, **_k: {"id": "s1", "slug": "sp"}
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
                "mcp": "http://127.0.0.1:1/mcp/acme", "namespace": "acme",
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
        class _Clients:
            secrets, redact, close = (), staticmethod(lambda t: t), staticmethod(lambda: None)
            cli = staticmethod(lambda *a, **_k: {"id": "s1", "slug": "sp"} if a[:2] == ("space", "create") else [])

        class _Harness:
            def __init__(self, home, *_a):
                self.home, self.skill, self.digest, self.session, self.tools, self.loaded = (
                    home, home["skill"], "sha", "s-0", {"start_task"}, True)
            turn = staticmethod(lambda _t: None)
            def record(self):
                return {"session": self.session, "loaded": self.loaded, "skill": self.skill}

        for kind, scenario in (
            ("plain", {"starting_state": [], "steps": [{"turn": "go", "expect": []}]}),
            ("git", {"repos": ["repo-a"], "worktrees": ["wt-a"], "folders": ["wt-a/sub"], "starting_state": [],
                     "steps": [{"folder_setup": {"folder": "{wt-a/sub}", "space": "sub-sp"},
                                "workdir": "{wt-a/sub}", "turn": "go", "expect": []}]}),
        ):
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                data_dir, cfg_dir, ev = root / "data", root / "cfg", root / "ev"
                for d in (data_dir, cfg_dir, ev):
                    d.mkdir()
                choices_file, seen = data_dir / "choices.json", {}

                def fake_admit(_c, _ca, _sp, _h, runtime, _cl, _ss):
                    seen["proj"] = runtime / "project"
                    choices_file.write_text(json.dumps({
                        "version": 1, "repositories": {},
                        "folders": {str((runtime / "setup-claude").resolve()): {
                            "agent_id": "ag-1", "agent_name": "A", "tenant": "acme",
                            "server": "http://127.0.0.1:1/mcp/acme"}},
                    }), encoding="utf-8")

                cfg = {
                    "people": {k: {"username": k} for k in ("owner", "other", "admin")},
                    "homes": {"claude": {"harness": "claude", "agent": "A", "lock": "l", "skill": "SKILL.md",
                                         "environment": {"HOME": str(root), "CLAUDE_CONFIG_DIR": str(cfg_dir),
                                                         "CLAUDE_PLUGIN_DATA": str(data_dir)}},
                              "codex": {"agent": "C"}, "other": {"agent": "O"}},
                    "mcp": "http://127.0.0.1:1/mcp/acme", "namespace": "acme",
                }
                with mock.patch.multiple(_run, Harness=_Harness, admit_agents=fake_admit,
                                         server_tools=lambda _a: {"start_task"}), \
                        contextlib.redirect_stdout(io.StringIO()):
                    _run.attempt(cfg, scenario, "claude", root, ev, lambda *_a: types.SimpleNamespace(
                        clients=_Clients(), agents={"owner": None}, locks={}))
                doc = json.loads(choices_file.read_text(encoding="utf-8"))
                proj_key = str(seen["proj"].resolve())
                if kind == "plain":
                    self.assertEqual((doc["folders"][proj_key]["space_slug"], doc["folders"][proj_key]["agent_id"]),
                                     ("sp", "ag-1"))
                    dirs = [seen["proj"]]
                else:
                    dirs = [seen["proj"], seen["proj"].parent / "repo-a", seen["proj"].parent / "wt-a" / "sub"]
                    self.assertEqual(doc["repositories"][proj_key]["space_slug"], "sp")
                    self.assertEqual(doc["repositories"][str(dirs[1].resolve())]["space_slug"], "sp")
                    self.assertEqual(doc["folders"][str(dirs[2].resolve())]["space_slug"], "sub-sp")
                for folder in dirs:
                    self.assertNotIn("Lorebay space:", (folder / "AGENTS.md").read_text(encoding="utf-8"))
                    self.assertEqual(os.readlink(folder / "CLAUDE.md"), "AGENTS.md")

    def test_attempt_clears_stale_circuit_before_admit_agents(self):
        live = ThreadingHTTPServer(("127.0.0.1", 0), _DummyHandler)
        live_thread = threading.Thread(target=live.serve_forever, daemon=True)
        live_thread.start()
        try:
            origin = f"http://127.0.0.1:{live.server_address[1]}"
            mcp_url = f"{origin}/mcp/acme"
            people = [{"username": k} for k in ("owner", "other", "admin")]
            for harness_name, agent_name in (("claude", "A"), ("codex", "C")):
                with self.subTest(harness=harness_name), tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    ev, runtime = root / "ev", root / "runtime"
                    ev.mkdir()
                    runtime.mkdir()
                    live.state = {"requests": [], "post_requests": [], "members": [], "admit_agent": agent_name}
                    fake_cli, fake_cmd = root / "fake-cli.py", root / f"fake-{harness_name}.py"
                    skill_path = REPO_ROOT / "skill" / "lorebay" / "SKILL.md"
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
        "fragments": [{{"type": "text", "text": "T-1 has no checkpoint since 17:36. token=secret-tok-123"}}],
    }}}}}}
    rollout.write_text(json.dumps(row) + "\\n", encoding="utf-8")
print(json.dumps({{"type": "thread.started", "thread_id": {session_id!r}}}))
""",
                encoding="utf-8",
            )
            fake_codex.chmod(0o700)
            home = {
                "harness": "codex",
                "skill": str(REPO_ROOT / "skill" / "lorebay" / "SKILL.md"),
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
                "text": "T-1 has no checkpoint since 17:36. token=<redacted>",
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
        "fragments": [{{"type": "text", "text": "T-1 has no checkpoint since 17:36. token=secret-tok-123"}}],
    }}}}}}
    rollout.write_text(json.dumps(row) + "\\n", encoding="utf-8")
    print(json.dumps({{"type": "item.completed", "item": {{"id": "hp-1", "type": "hook_prompt"}}}}))
""",
                encoding="utf-8",
            )
            fake_codex.chmod(0o700)
            home = {
                "harness": "codex",
                "skill": str(REPO_ROOT / "skill" / "lorebay" / "SKILL.md"),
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
            self.assertEqual(harness.stop_hooks[0]["text"], "T-1 has no checkpoint since 17:36. token=<redacted>")
            hp_events = [
                ev for ev in harness.events
                if ev.get("type") == "codex_hook_prompt"
                or (ev.get("type") == "item.completed" and ev.get("item", {}).get("type") == "hook_prompt")
            ]
            self.assertEqual(len(hp_events), 1)
            self.assertIn("T-1 has no checkpoint since 17:36. token=<redacted>", json.dumps(hp_events[0]))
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
                "skill": str(REPO_ROOT / "skill" / "lorebay" / "SKILL.md"),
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
        class _Clients:
            redact = staticmethod(lambda text: text)

            def cli(self, *args, **_kwargs):
                status = args[args.index("--status") + 1] if "--status" in args else None
                return [row for row in rows if status in (None, row["status"])]

        return Checks(_Clients(), "sp", {"space": "sp"} | (variables or {}), {}, None)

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


def _attempt(root, scenario, selected, homes, **patches):
    """Run one attempt with a CLI that records nothing and the given runner patches."""
    class _Clients:
        secrets, redact, close = (), staticmethod(lambda text: text), staticmethod(lambda: None)

        def cli(self, *args, **_kwargs):
            listing = args[1] in ("list", "outline")
            return [] if listing else {"id": "s1", "slug": "sp", "join_code": "JOIN-1", "key": "T-1"}

    config = {
        "people": {name: {"username": name} for name in ("owner", "other", "admin")},
        "homes": {"claude": {"agent": "A"}, "codex": {"agent": "C"}, "other": {"agent": "O"}} | homes,
        "mcp": "http://127.0.0.1:1/mcp/acme", "namespace": "acme",
    }
    runtime, evidence = root / "runtime", root / "evidence"
    runtime.mkdir()
    evidence.mkdir()
    with mock.patch.multiple(_run, admit_agents=lambda *_a: None, server_tools=lambda _a: {"start_task"},
                             **patches), contextlib.redirect_stdout(io.StringIO()):
        return _run.attempt(config, scenario, selected, runtime, evidence, lambda *_a: types.SimpleNamespace(
            clients=_Clients(), agents={"owner": None}, locks={}))


class _ObedientHarness:
    """Loads the practices skill unless every turn is a plugin command, which forbids tool calls."""

    def __init__(self, home, *_args):
        self.home, self.skill, self.digest = home, home["skill"], "sha"
        self.session, self.tools, self.turns = "s-0", {"start_task"}, []

    @property
    def loaded(self):
        return any(not text.startswith("/lorebay:") for text in self.turns)

    def turn(self, text, **_kwargs):
        self.turns.append(text)

    def record(self):
        return {"turns": self.turns}


class WorktreeScenarioTest(unittest.TestCase):
    def _run_scenario_15(self):
        """Return the result and the seconds from the outage to each later turn, when every turn takes no time."""
        clock, turn_times, outage = [1000.0], [], []

        class _TimedHarness(_ObedientHarness):
            def turn(self, text, **_kwargs):
                turn_times.append(clock[0])
                super().turn(text)

        def sleep(seconds):
            clock[0] += seconds

        def trip_circuit(*_args, **_kwargs):
            outage.append((len(turn_times), clock[0]))

        fake_time = types.SimpleNamespace(time=lambda: clock[0], monotonic=lambda: clock[0], sleep=sleep)
        scenario = next(row for row in load_scenarios() if row["number"] == 15)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            environment = {"HOME": str(root), "CLAUDE_CONFIG_DIR": str(root / "cfg"),
                           "CLAUDE_PLUGIN_DATA": str(root / "data")}
            home = {"harness": "claude", "agent": "A", "lock": "l", "skill": "SKILL.md", "environment": environment}
            result = _attempt(root, scenario, "claude", {"claude": home}, Harness=_TimedHarness, time=fake_time,
                              _unreachable_home=mock.MagicMock(), _wait_circuit_trip=trip_circuit)
        turns_before, outage_end = outage[0]
        return result, [at - outage_end for at in turn_times[turns_before:]]

    def test_scenario_15_requires_skill_load_from_work_sessions_only(self):
        result, _later = self._run_scenario_15()
        rows = {row["label"].removeprefix("loaded SKILL.md "): row for row in result["expectations"]
                if row["label"].startswith("loaded SKILL.md ")}
        optional = [result["sessions"][name]["turns"] for name, row in rows.items() if not row.get("required", True)]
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
        class _Unloaded(_ObedientHarness):
            loaded = False

        scenario = {"starting_state": [], "steps": [{"turn": turn, "expect": []} for turn in turns]}
        with tempfile.TemporaryDirectory() as tmp:
            home = {"harness": "claude", "agent": "A", "lock": "l", "skill": "SKILL.md"}
            result = _attempt(Path(tmp), scenario, "claude", {"claude": home}, Harness=_Unloaded)
        self.assertIn({"label": "loaded SKILL.md primary-0", "passed": False}, result["expectations"])


def _write_fake_timed_codex(path: Path, requests: Path, *, completes=True) -> None:
    """Mimic Codex 0.179.0: only the app-server reports hook runs; `exec --json` and rollouts drop them."""
    script = f"""#!/usr/bin/env python3
import json, sys
if "app-server" not in sys.argv:
    sys.stdin.read()
    print(json.dumps({{"type": "thread.started", "thread_id": "t-1"}}))
    raise SystemExit(0)
run = {{"eventName": "sessionStart", "startedAt": 1766383065, "completedAt": None, "durationMs": None}}
done = dict(run, completedAt=1766383068, durationMs=2604)
for line in sys.stdin:
    request = json.loads(line)
    method = request.get("method")
    if "id" not in request:
        continue
    with open({str(requests)!r}, "a") as log:
        log.write(line)
    result = {{"thread": {{"id": "t-1"}}}} if method == "thread/start" else {{}}
    print(json.dumps({{"id": request["id"], "result": result}}), flush=True)
    if method == "turn/start":
        for name, params in (
            ("hook/started", {{"run": run}}), ("hook/completed", {{"run": done}}),
            ("turn/completed", {{"turn": {{"status": "completed"}}}}),
        )[:{3 if completes else 2}]:
            print(json.dumps({{"method": name, "params": dict(params, threadId="t-1")}}), flush=True)
"""
    path.write_text(script, encoding="utf-8")
    path.chmod(0o700)


class CodexHookTimingTest(unittest.TestCase):
    def test_unreachable_codex_turn_records_session_start_hook_start_and_finish(self):
        scenario = {"starting_state": [], "steps": [{"unreachable": True, "turn": "name two benefits", "expect": []}]}
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake, requests = root / "codex.py", root / "requests.jsonl"
            _write_fake_timed_codex(fake, requests)
            home = {
                "harness": "codex", "agent": "C", "lock": "l", "command": [str(fake)],
                "skill": str(REPO_ROOT / "skill" / "lorebay" / "SKILL.md"),
                "environment": {"HOME": str(root), "CODEX_HOME": str(root / "codex"), "PATH": os.environ["PATH"]},
            }
            result = _attempt(root, scenario, "codex", {"codex": home}, _unreachable_home=mock.MagicMock(),
                              _wait_circuit_trip=lambda *_a, **_k: None)
            self.assertIsNone(result["error"])
            session = result["sessions"]["primary-0"]
            hooks = {event["method"]: event["params"]["run"] for event in session["events"]
                     if str(event.get("method", "")).startswith("hook/")}
            self.assertEqual(set(hooks), {"hook/started", "hook/completed"})
            sent = {row["method"]: row["params"] for row in map(json.loads, requests.read_text().splitlines())}
        self.assertEqual(
            [hooks["hook/completed"][key] for key in ("eventName", "startedAt", "completedAt", "durationMs")],
            ["sessionStart", 1766383065, 1766383068, 2604],
        )
        self.assertEqual(session["session"], "t-1")
        self.assertEqual((sent["thread/start"]["sandbox"], sent["thread/start"]["approvalPolicy"]),
                         ("workspace-write", "never"))
        self.assertIs(sent["thread/start"]["config"]["bypass_hook_trust"], True)
        self.assertNotIn("cwd", sent["thread/start"])

    def test_codex_app_turn_keeps_hook_events_and_names_error_when_turn_times_out(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake = root / "codex.py"
            _write_fake_timed_codex(fake, root / "requests.jsonl", completes=False)
            home = {"harness": "codex", "command": [str(fake)],
                    "skill": str(REPO_ROOT / "skill" / "lorebay" / "SKILL.md"),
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

    def _execute(self, scenarios, *, listed=("start_task",), broken_turn=False, **patches):
        connected = [True]
        record = {"key": "T-1", "id": "s1", "slug": "sp", "join_code": "J", "agent_id": "ag-1",
                  "claim": {"lapses_at": "2026-12-22T00:00:00+00:00"}, "state": "working"}

        class _Clients:
            secrets, redact, close = (), staticmethod(lambda text: text), staticmethod(lambda: None)

            def cli(self, *args, **_kwargs):
                if args[:2] == ("agent", "disconnect"):
                    connected[0] = False
                return [record] if args[1] in ("list", "outline") else record

        class _Harness(_ObedientHarness):
            loaded = True

            def __init__(self, home, *args):
                super().__init__(home, *args)
                connected[0], self.tools = True, set()

            def turn(self, text, **_kwargs):
                if broken_turn:
                    raise RuntimeError("Harness failed")

            def codex_tools(self):
                self.tools.update(listed if connected[0] else ())

            def record(self):
                return {"tools": sorted(self.tools)}

        config = {
            "output": str(self.root), "scenarios": [19, 20], "harnesses": ["claude", "codex"],
            "people": {name: {"username": name} for name in ("owner", "other", "admin")},
            "homes": {name: {"harness": name, "agent": name, "lock": "l", "skill": "SKILL.md"}
                      for name in ("claude", "codex", "other")},
            "mcp": "http://127.0.0.1:1/mcp/acme", "namespace": "acme",
        }
        fake_time = types.SimpleNamespace(time=time.time, monotonic=time.monotonic, sleep=lambda _seconds: None)
        patches = {"load_scenarios": lambda: scenarios, "admit_agents": lambda *_a: None, "time": fake_time,
                   "server_tools": lambda _a: {"start_task"}, "Harness": _Harness} | patches
        output = io.StringIO()
        with mock.patch.multiple(_run, **patches), contextlib.redirect_stdout(output):
            _run.execute(config, lambda *_a: types.SimpleNamespace(
                clients=_Clients(), agents={"owner": None}, locks={}))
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
        report, _output = self._execute([self.scenario], listed=("start_task", "unknown_tool"))
        rows = self._tool_rows(report)
        self.assertEqual(list(rows.values()), [False, False], rows)

    def test_scenario_keeps_first_attempt_when_it_fails_after_disconnect(self):
        report, output = self._execute([self.scenario])
        for identifier in ("19-claude", "19-codex"):
            self.assertEqual((report[identifier]["automation"], len(report[identifier]["attempts"])), ("fail", 1))
            self.assertIn("authorize", report[identifier]["note"])
        self.assertIn("19-codex: the agent was disconnected on purpose; authorize it again", output)

    def test_scenario_reruns_once_when_it_fails_before_disconnect(self):
        report, output = self._execute([self.scenario], broken_turn=True)
        self.assertEqual((report["19-codex"]["automation"], len(report["19-codex"]["attempts"])), ("fail", 2))
        self.assertNotIn("note", report["19-codex"])
        self.assertNotIn("disconnected", output)

    def test_disconnecting_scenario_runs_after_higher_numbered_scenario(self):
        later = {"number": 20, "harnesses": ["claude", "codex"], "steps": [], "questions": ["q"]}
        report, _output = self._execute(
            [self.scenario, later], attempt=lambda *_a: {"passed": True, "disconnected": False},
        )
        self.assertEqual(list(report), ["20-claude", "20-codex", "19-claude", "19-codex"])


if __name__ == "__main__":
    unittest.main()
