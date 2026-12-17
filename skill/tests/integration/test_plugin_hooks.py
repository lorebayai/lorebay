from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile
import threading
import time
import unittest
import urllib.parse

REPO_ROOT = Path(__file__).resolve().parents[3]
RUN_SH = REPO_ROOT / "skill" / "hooks" / "run.sh"
CHECK_SCRIPT = REPO_ROOT / ".moon" / "check-skill-plugin.sh"


class _FakeLorebayHandler(BaseHTTPRequestHandler):
    def do_GET(self):
        parsed = urllib.parse.urlsplit(self.path)
        query = urllib.parse.parse_qs(parsed.query)
        auth = self.headers.get("Authorization", "")
        state = self.server.state
        if parsed.path.startswith("/.well-known/oauth-protected-resource"):
            self._send_json(200, {"authorization_servers": [state["api_base"]]})
            return
        if parsed.path == "/v1/discovery":
            self._send_json(200, {"bases": {"api": state["api_base"]}})
            return
        if parsed.path.endswith("/session-start"):
            state["requests"].append({
                "path": parsed.path,
                "query": {k: v[0] for k, v in query.items()},
                "auth": auth,
            })
            responder = state["responder"]
            status, payload = responder(query, auth, len(state["requests"]))
            self._send_json(status, payload)
            return
        self._send_json(404, {"detail": "Unknown route."})

    def _send_json(self, status: int, body: dict):
        raw = json.dumps(body).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def log_message(self, format, *args):
        return


def _start_fake_server(responder):
    server = ThreadingHTTPServer(("127.0.0.1", 0), _FakeLorebayHandler)
    port = server.server_address[1]
    server.state = {
        "api_base": f"http://127.0.0.1:{port}/api",
        "requests": [],
        "responder": responder,
    }
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server


def _run_hook(mode: str, payload: dict, env: dict[str, str], timeout: float = 5.0) -> subprocess.CompletedProcess:
    return subprocess.run(
        [str(RUN_SH), mode],
        input=json.dumps(payload),
        text=True,
        capture_output=True,
        env=env,
        timeout=timeout,
        check=False,
    )


def _setup_claude_env(root: Path, mcp_url: str, token: str | None = "tok-claude-secret") -> tuple[dict[str, str], Path]:
    cfg_dir = root / "claude-cfg"
    data_dir = root / "claude-data"
    cfg_dir.mkdir(parents=True, exist_ok=True)
    data_dir.mkdir(parents=True, exist_ok=True)
    (cfg_dir / "settings.json").write_text(
        json.dumps({"pluginConfigs": {"lorebay@lorebay": {"options": {"mcp_url": mcp_url}}}}),
        encoding="utf-8",
    )
    if token is not None:
        (cfg_dir / ".credentials.json").write_text(
            json.dumps({
                "mcpOAuth": {
                    "plugin:lorebay:lorebay|abc": {
                        "serverName": "plugin:lorebay:lorebay",
                        "serverUrl": mcp_url,
                        "accessToken": token,
                    }
                }
            }),
            encoding="utf-8",
        )
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": str(root),
        "CLAUDE_CONFIG_DIR": str(cfg_dir),
        "CLAUDE_PLUGIN_DATA": str(data_dir),
        "CLAUDE_PLUGIN_ROOT": str(REPO_ROOT / "skill"),
    }
    return env, data_dir


def _setup_codex_env(root: Path, mcp_url: str, token: str | None = "tok-codex-secret") -> tuple[dict[str, str], Path]:
    codex_dir = root / "codex-home"
    codex_dir.mkdir(parents=True, exist_ok=True)
    (codex_dir / "config.toml").write_text(
        f'mcp_oauth_credentials_store = "file"\n[mcp_servers.lorebay]\nurl = "{mcp_url}"\n',
        encoding="utf-8",
    )
    if token is not None:
        (codex_dir / ".credentials.json").write_text(
            json.dumps({
                "lorebay|abc": {
                    "server_name": "lorebay",
                    "server_url": mcp_url,
                    "token_response": {"access_token": token},
                }
            }),
            encoding="utf-8",
        )
    plugin_root = REPO_ROOT / "skill"
    plugin_data = codex_dir / "plugins" / "data" / "lorebay-lorebay"
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": str(root),
        "CODEX_HOME": str(codex_dir),
        "PLUGIN_ROOT": str(plugin_root),
        "PLUGIN_DATA": str(plugin_data),
        "CLAUDE_PLUGIN_ROOT": str(plugin_root),
        "CLAUDE_PLUGIN_DATA": str(plugin_data),
    }
    return env, codex_dir


class PluginHooksIntegrationTest(unittest.TestCase):
    def test_plugin_check_accepts_hooks_and_rejects_embedded_address(self):
        proc = subprocess.run(["bash", str(CHECK_SCRIPT)], cwd=REPO_ROOT, capture_output=True, text=True, check=False)
        self.assertEqual(proc.returncode, 0, proc.stderr)

        with tempfile.TemporaryDirectory() as tmp:
            tmp_root = Path(tmp)
            for rel in (".claude-plugin", ".agents", ".moon", "skill"):
                shutil.copytree(REPO_ROOT / rel, tmp_root / rel, symlinks=True)

            # Reject literal URL in plugin.json mcpServers.
            claude_manifest = tmp_root / "skill" / ".claude-plugin" / "plugin.json"
            data = json.loads(claude_manifest.read_text(encoding="utf-8"))
            data["mcpServers"]["lorebay"]["url"] = "https://staging.example.org/mcp/team"
            claude_manifest.write_text(json.dumps(data), encoding="utf-8")
            bad_manifest = subprocess.run(
                ["bash", str(tmp_root / ".moon" / "check-skill-plugin.sh")],
                cwd=tmp_root,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(bad_manifest.returncode, 0)

            # Restore manifest, inject /mcp path and disallowed host in SKILL.md -> must fail.
            shutil.copy2(REPO_ROOT / "skill" / ".claude-plugin" / "plugin.json", claude_manifest)
            skill_md = tmp_root / "skill" / "lorebay" / "SKILL.md"
            original_skill = skill_md.read_text(encoding="utf-8")
            skill_md.write_text(original_skill + "\nConnect to https://internal.corp.test/mcp/acme\n", encoding="utf-8")
            bad_url = subprocess.run(
                ["bash", str(tmp_root / ".moon" / "check-skill-plugin.sh")],
                cwd=tmp_root,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(bad_url.returncode, 0)
            self.assertIn("disallowed", bad_url.stderr)

    def test_session_start_delivers_fresh_briefing_on_start_resume_and_compact(self):
        calls = []

        def responder(query, _auth, count):
            calls.append((count, query.get("session_id")))
            return 200, {
                "agent": {"id": "agent-1", "name": "Harbor"},
                "space": {"id": "space-1", "slug": "annual-plans", "name": "Annual plans"},
                "notice": f"Departure notice #{count}",
                "text": f"Fresh briefing #{count}",
                "waiting": {"waiting": count},
            }

        server = _start_fake_server(responder)
        try:
            port = server.server_address[1]
            mcp_url = f"http://127.0.0.1:{port}/mcp/acme"
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                workdir = root / "proj"
                workdir.mkdir()
                for label, setup_fn, token in (
                    ("claude", _setup_claude_env, "bearer-tok-claude"),
                    ("codex", _setup_codex_env, "bearer-tok-codex"),
                ):
                    sub = root / label
                    sub.mkdir()
                    env, state_dir = setup_fn(sub, mcp_url, token)
                    for source in ("startup", "resume", "compact"):
                        res = _run_hook(
                            "session-start",
                            {"session_id": f"sess-{label}", "cwd": str(workdir), "source": source},
                            env,
                        )
                        self.assertEqual(res.returncode, 0, res.stderr)
                        self.assertEqual(res.stderr, "")
                        self.assertNotIn(token, res.stdout)
                        out = json.loads(res.stdout)
                        self.assertEqual(out["hookSpecificOutput"]["hookEventName"], "SessionStart")
                        ctx = out["hookSpecificOutput"]["additionalContext"]
                        self.assertIn(f"Lorebay session_id: sess-{label}", ctx)
                        self.assertIn("Fresh briefing #", ctx)
                        self.assertIn("Departure notice #", ctx)
                        self.assertIn('"waiting":', ctx)
                    for saved in state_dir.glob("*.json"):
                        if saved.name != ".credentials.json":
                            self.assertNotIn(token, saved.read_text(encoding="utf-8"))

                # Non-loopback http:// is refused silently without hitting the server.
                before_count = len(server.state["requests"])
                bad_env, _ = _setup_claude_env(root / "bad-http", "http://lorebay.example.com/mcp/acme", "tok")
                res = _run_hook("session-start", {"session_id": "s-bad", "cwd": str(workdir), "source": "startup"}, bad_env)
                self.assertEqual(res.returncode, 0)
                self.assertEqual(res.stdout, "")
                self.assertEqual(len(server.state["requests"]), before_count)
                self.assertEqual(len(calls), 6)

                # When CLAUDE_PLUGIN_ROOT and harness home vars are unset, script path under .codex/ still selects Codex.
                both_root = root / "both-harnesses"
                (both_root / ".claude").mkdir(parents=True)
                (both_root / ".claude" / "settings.json").write_text(
                    json.dumps({"pluginConfigs": {"lorebay@lorebay": {"options": {"mcp_url": "http://127.0.0.1:1/mcp/wrong"}}}}),
                    encoding="utf-8",
                )
                (both_root / ".codex").mkdir(parents=True)
                (both_root / ".codex" / "config.toml").write_text(
                    f'mcp_oauth_credentials_store = "file"\n[mcp_servers.lorebay]\nurl = "{mcp_url}"\n',
                    encoding="utf-8",
                )
                (both_root / ".codex" / ".credentials.json").write_text(
                    json.dumps({
                        "lorebay|abc": {
                            "server_name": "lorebay",
                            "server_url": mcp_url,
                            "token_response": {"access_token": "tok-codex-path"},
                        }
                    }),
                    encoding="utf-8",
                )
                codex_hooks = both_root / ".codex" / "plugins" / "lorebay" / "hooks"
                codex_hooks.mkdir(parents=True)
                shutil.copy2(RUN_SH, codex_hooks / "run.sh")
                shutil.copy2(REPO_ROOT / "skill" / "hooks" / "lorebay_hook.py", codex_hooks / "lorebay_hook.py")
                res_unset = subprocess.run(
                    [str(codex_hooks / "run.sh"), "session-start"],
                    input=json.dumps({"session_id": "s-unset-root", "cwd": str(workdir), "source": "startup"}),
                    text=True,
                    capture_output=True,
                    env={"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "HOME": str(both_root)},
                    timeout=5.0,
                    check=False,
                )
                self.assertEqual(res_unset.returncode, 0, res_unset.stderr)
                ctx_unset = json.loads(res_unset.stdout)["hookSpecificOutput"]["additionalContext"]
                self.assertIn("Fresh briefing #7", ctx_unset)
                self.assertEqual(server.state["requests"][-1]["auth"], "Bearer tok-codex-path")
        finally:
            server.shutdown()
            server.server_close()

    def test_codex_hooks_with_claude_plugin_data_ignore_claude_settings_and_write_codex_choices(self):
        def responder(query, _auth, count):
            return 200, {
                "agent": {"id": query.get("agent_id", "agent-codex"), "name": "Harbor"},
                "space": {"id": query.get("space", "space-codex"), "slug": "team", "name": "Team"},
                "text": f"Codex briefing #{count}",
            }

        server = _start_fake_server(responder)
        try:
            port = server.server_address[1]
            mcp_url = f"http://127.0.0.1:{port}/mcp/acme"
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                repo = root / "repo"
                repo.mkdir()
                subprocess.run(["git", "init"], cwd=repo, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                both_root = root / "both-harnesses"
                (both_root / ".claude").mkdir(parents=True)
                (both_root / ".claude" / "settings.json").write_text(
                    json.dumps({"pluginConfigs": {"lorebay@lorebay": {"options": {"mcp_url": "http://127.0.0.1:1/mcp/wrong"}}}}),
                    encoding="utf-8",
                )
                codex_dir = both_root / ".codex"
                codex_dir.mkdir(parents=True)
                (codex_dir / "config.toml").write_text(
                    f'mcp_oauth_credentials_store = "file"\n[mcp_servers.lorebay]\nurl = "{mcp_url}"\n',
                    encoding="utf-8",
                )
                (codex_dir / ".credentials.json").write_text(
                    json.dumps({
                        "lorebay|abc": {
                            "server_name": "lorebay",
                            "server_url": mcp_url,
                            "token_response": {"access_token": "tok-codex-dual"},
                        }
                    }),
                    encoding="utf-8",
                )
                plugin_root = REPO_ROOT / "skill"
                plugin_data = codex_dir / "plugins" / "data" / "lorebay-lorebay"
                env = {
                    "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                    "HOME": str(both_root),
                    "CODEX_HOME": str(codex_dir),
                    "PLUGIN_ROOT": str(plugin_root),
                    "PLUGIN_DATA": str(plugin_data),
                    "CLAUDE_PLUGIN_ROOT": str(plugin_root),
                    "CLAUDE_PLUGIN_DATA": str(plugin_data),
                }
                start = _run_hook(
                    "session-start",
                    {"session_id": "sess-dual", "cwd": str(repo), "source": "startup"},
                    env,
                )
                self.assertEqual(start.returncode, 0, start.stderr)
                out = json.loads(start.stdout)
                self.assertIn("Codex briefing #1", out["hookSpecificOutput"]["additionalContext"])
                self.assertEqual(server.state["requests"][-1]["auth"], "Bearer tok-codex-dual")

                post = _run_hook(
                    "post-tool-use",
                    {
                        "session_id": "sess-dual",
                        "cwd": str(repo),
                        "tool_name": "mcp__lorebay__create_task",
                        "tool_input": {"space_id": "space-codex", "agent_id": "agent-codex", "title": "Dual check"},
                        "tool_response": {
                            "structuredContent": {
                                "task_id": "t-1",
                                "key": "T-1",
                                "space_id": "space-codex",
                            }
                        },
                    },
                    env,
                )
                self.assertEqual(post.returncode, 0, post.stderr)
                codex_choices = json.loads((codex_dir / "lorebay-choices.json").read_text(encoding="utf-8"))
                self.assertEqual(codex_choices["repositories"][str(repo.resolve())]["agent_id"], "agent-codex")
                self.assertEqual(codex_choices["repositories"][str(repo.resolve())]["space_id"], "space-codex")
                self.assertFalse((both_root / ".claude" / "lorebay-choices.json").exists())
                self.assertFalse((plugin_data / "choices.json").exists())
        finally:
            server.shutdown()
            server.server_close()

    def test_saved_choice_shares_worktrees_prefers_specific_folder_and_isolates_non_repo(self):
        def responder(query, _auth, _count):
            return 200, {
                "agent": {"id": query.get("agent_id", "agent-default"), "name": "Harbor"},
                "text": "ok",
            }

        server = _start_fake_server(responder)
        try:
            port = server.server_address[1]
            mcp_url = f"http://127.0.0.1:{port}/mcp/acme"
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                repo_parent = root / "workspace"
                repo_parent.mkdir()
                repo = repo_parent / "repo"
                repo.mkdir()
                subprocess.run(["git", "init"], cwd=repo, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                subprocess.run(["git", "config", "user.email", "a@b.c"], cwd=repo, check=True)
                subprocess.run(["git", "config", "user.name", "Tester"], cwd=repo, check=True)
                (repo / "README.md").write_text("hi\n", encoding="utf-8")
                subprocess.run(["git", "add", "README.md"], cwd=repo, check=True)
                subprocess.run(["git", "commit", "-m", "init"], cwd=repo, check=True, stdout=subprocess.DEVNULL)

                worktree = repo_parent / "repo-wt"
                subprocess.run(
                    ["git", "worktree", "add", str(worktree), "-b", "wt"],
                    cwd=repo,
                    check=True,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
                subfolder = repo / "client" / "tests"
                subfolder.mkdir(parents=True)
                outside = root / "outside"
                outside.mkdir()

                env, data_dir = _setup_claude_env(root / "home", mcp_url)
                choices_path = data_dir / "choices.json"
                choices_path.write_text(
                    json.dumps({
                        "version": 1,
                        "repositories": {},
                        "folders": {
                            str(repo_parent.resolve()): {
                                "agent_id": "agent-parent",
                                "space_id": "space-parent",
                                "tenant": "acme",
                                "server": mcp_url,
                            },
                            str(outside.resolve()): {
                                "agent_id": "foreign-agent",
                                "space_id": "foreign-space",
                                "server": "https://other.lorebay.example.com/mcp/other",
                                "confirmed": True,
                            },
                        },
                    }),
                    encoding="utf-8",
                )

                # Startup in repo, then PostToolUse with a changed cwd must still save under start_cwd's repo
                # and ignore a non-repo ancestor folder entry above the repo.
                _run_hook("session-start", {"session_id": "s1", "cwd": str(repo), "source": "startup"}, env)
                post = _run_hook(
                    "post-tool-use",
                    {
                        "session_id": "s1",
                        "cwd": str(outside),
                        "tool_name": "mcp__plugin_lorebay_lorebay__join_space",
                        "tool_input": {"code": "abc"},
                        "tool_response": {
                            "structuredContent": {
                                "join": "joined",
                                "agent": {"id": "agent-repo", "name": "Harbor"},
                                "admission": {"space_id": "space-repo"},
                            }
                        },
                    },
                    env,
                )
                self.assertEqual(post.returncode, 0)
                after_join = json.loads(choices_path.read_text(encoding="utf-8"))
                self.assertEqual(after_join["repositories"][str(repo.resolve())]["agent_id"], "agent-repo")
                self.assertEqual(after_join["folders"][str(repo_parent.resolve())]["agent_id"], "agent-parent")

                # Failed WORK_TOOLS responses (snake_case is_error or RFC 7807 ProblemDocument) never mutate choices.json.
                for bad_response in (
                    {"is_error": True, "content": [{"type": "text", "text": "forbidden"}]},
                    {
                        "structuredContent": {
                            "type": "about:blank",
                            "title": "Forbidden",
                            "status": 403,
                            "code": "agent.disconnected",
                            "detail": "Disconnected.",
                        }
                    },
                ):
                    bad_post = _run_hook(
                        "post-tool-use",
                        {
                            "session_id": "s1",
                            "cwd": str(repo),
                            "tool_name": "mcp__plugin_lorebay_lorebay__create_task",
                            "tool_input": {"space_id": "space-bad", "title": "Fail"},
                            "tool_response": bad_response,
                        },
                        env,
                    )
                    self.assertEqual(bad_post.returncode, 0)
                after_bad = json.loads(choices_path.read_text(encoding="utf-8"))
                self.assertEqual(after_bad["repositories"][str(repo.resolve())]["space_id"], "space-repo")

                # Linked worktree and subfolder inherit repo choice (not parent folder choice).
                _run_hook("session-start", {"session_id": "s-wt", "cwd": str(worktree), "source": "startup"}, env)
                _run_hook("session-start", {"session_id": "s-sub", "cwd": str(subfolder), "source": "startup"}, env)
                self.assertEqual(server.state["requests"][-2]["query"].get("agent_id"), "agent-repo")
                self.assertEqual(server.state["requests"][-2]["query"].get("space"), "space-repo")
                self.assertEqual(server.state["requests"][-1]["query"].get("agent_id"), "agent-repo")

                # Folder with a different server is ignored (never leaks foreign agent_id).
                _run_hook("session-start", {"session_id": "s-out-other", "cwd": str(outside), "source": "startup"}, env)
                self.assertNotIn("agent_id", server.state["requests"][-1]["query"])

                # More specific folder entry overrides repository entry.
                saved = json.loads(choices_path.read_text(encoding="utf-8"))
                saved["folders"][str(subfolder.resolve())] = {
                    "agent_id": "agent-sub",
                    "space_id": "space-sub",
                    "tenant": "acme",
                    "server": mcp_url,
                }
                choices_path.write_text(json.dumps(saved), encoding="utf-8")
                _run_hook("session-start", {"session_id": "s-sub-2", "cwd": str(subfolder), "source": "startup"}, env)
                self.assertEqual(server.state["requests"][-1]["query"].get("agent_id"), "agent-sub")
                self.assertEqual(server.state["requests"][-1]["query"].get("space"), "space-sub")

                # Outside-repo PostToolUse saves under its own folder without overwriting repo, and keeps unknown keys.
                outside_2 = root / "outside-2"
                outside_2.mkdir()
                _run_hook("session-start", {"session_id": "s-out2", "cwd": str(outside_2), "source": "startup"}, env)
                _run_hook(
                    "post-tool-use",
                    {
                        "session_id": "s-out2",
                        "cwd": str(outside_2),
                        "tool_name": "mcp__plugin_lorebay_lorebay__get_session_start",
                        "tool_input": {},
                        "tool_response": {
                            "agent": {"id": "agent-out2", "name": "Tern"},
                            "space": {"id": "space-out2", "slug": "ops"},
                        },
                    },
                    env,
                )
                saved = json.loads(choices_path.read_text(encoding="utf-8"))
                self.assertEqual(saved["repositories"][str(repo.resolve())]["agent_id"], "agent-repo")
                self.assertEqual(saved["folders"][str(outside_2.resolve())]["agent_id"], "agent-out2")
                self.assertTrue(saved["folders"][str(outside.resolve())]["confirmed"])

                # Concurrent locked updates lose no sessions.
                def write_concurrent(idx: int):
                    d = root / f"concurrent-{idx}"
                    d.mkdir(exist_ok=True)
                    r = _run_hook(
                        "post-tool-use",
                        {
                            "session_id": f"conc-{idx}",
                            "cwd": str(d),
                            "tool_name": "mcp__plugin_lorebay_lorebay__get_session_start",
                            "tool_input": {},
                            "tool_response": {
                                "agent": {"id": f"agent-c-{idx}", "name": f"Agent{idx}"},
                                "space": {"id": f"space-c-{idx}", "slug": f"s-{idx}"},
                            },
                        },
                        env,
                    )
                    self.assertEqual(r.returncode, 0)

                with ThreadPoolExecutor(max_workers=6) as pool:
                    list(pool.map(write_concurrent, range(8)))
                final_choices = json.loads(choices_path.read_text(encoding="utf-8"))
                final_sessions = json.loads((data_dir / "sessions.json").read_text(encoding="utf-8"))["sessions"]
                for idx in range(8):
                    self.assertIn(f"conc-{idx}", final_sessions)
                    self.assertIn(str((root / f"concurrent-{idx}").resolve()), final_choices["folders"])
        finally:
            server.shutdown()
            server.server_close()

    def test_changing_server_clears_server_scoped_fields(self):
        def responder(query, _auth, _count):
            return 200, {"agent": {"id": query.get("agent_id", "agent-new"), "name": "Harbor"}, "text": "ok"}

        server = _start_fake_server(responder)
        try:
            port = server.server_address[1]
            mcp_url = f"http://127.0.0.1:{port}/mcp/acme"
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                repo = root / "repo"
                repo.mkdir()
                subprocess.run(["git", "init"], cwd=repo, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                subfolder = repo / "packages" / "app"
                subfolder.mkdir(parents=True)
                outside = root / "outside"
                outside.mkdir()
                env, data_dir = _setup_claude_env(root / "home", mcp_url)
                choices_path = data_dir / "choices.json"
                choices_path.write_text(
                    json.dumps({
                        "version": 1,
                        "repositories": {
                            str(repo.resolve()): {
                                "agent_id": "old-repo-agent",
                                "agent_name": "OldRepoAgent",
                                "space_id": "old-repo-space-id",
                                "space_slug": "old-repo-space-slug",
                                "tenant": "old-tenant",
                                "namespace": "old-tenant",
                                "server": "https://old.lorebay.example.com/mcp/old-tenant",
                                "confirmed": True,
                            }
                        },
                        "folders": {
                            str(subfolder.resolve()): {
                                "agent_id": "old-sub-agent",
                                "agent_name": "OldSubAgent",
                                "space_id": "old-sub-space-id",
                                "space_slug": "old-sub-space-slug",
                                "tenant": "old-tenant",
                                "namespace": "old-tenant",
                                "server": "https://old.lorebay.example.com/mcp/old-tenant",
                                "confirmed": True,
                            },
                            str(outside.resolve()): {
                                "agent_id": "old-folder-agent",
                                "agent_name": "OldFolderAgent",
                                "space_id": "old-folder-space-id",
                                "space_slug": "old-folder-space-slug",
                                "tenant": "old-tenant",
                                "namespace": "old-tenant",
                                "server": "https://old.lorebay.example.com/mcp/old-tenant",
                                "confirmed": True,
                            },
                        },
                    }),
                    encoding="utf-8",
                )

                for label, workdir in (("repo", repo), ("folder", outside)):
                    _run_hook(
                        "session-start",
                        {"session_id": f"sess-{label}-1", "cwd": str(workdir), "source": "startup"},
                        env,
                    )
                    post = _run_hook(
                        "post-tool-use",
                        {
                            "session_id": f"sess-{label}-1",
                            "cwd": str(workdir),
                            "tool_name": "mcp__plugin_lorebay_lorebay__get_session_start",
                            "tool_input": {},
                            "tool_response": {"agent": {"id": f"new-{label}-agent"}},
                        },
                        env,
                    )
                    self.assertEqual(post.returncode, 0)

                saved = json.loads(choices_path.read_text(encoding="utf-8"))
                repo_entry = saved["repositories"][str(repo.resolve())]
                folder_entry = saved["folders"][str(outside.resolve())]
                for label, entry in (("repo", repo_entry), ("folder", folder_entry)):
                    self.assertEqual(entry["server"], mcp_url)
                    self.assertEqual(entry["tenant"], "acme")
                    self.assertEqual(entry["agent_id"], f"new-{label}-agent")
                    self.assertTrue(entry["confirmed"])
                    for stale_key in ("agent_name", "space_id", "space_slug", "namespace"):
                        self.assertNotIn(stale_key, entry)

                for label, workdir in (("repo", repo), ("folder", outside)):
                    _run_hook(
                        "session-start",
                        {"session_id": f"sess-{label}-2", "cwd": str(workdir), "source": "startup"},
                        env,
                    )
                    query = server.state["requests"][-1]["query"]
                    self.assertEqual(query.get("agent_id"), f"new-{label}-agent")
                    self.assertNotIn("space", query)

                # Git subfolder with an override for the old server must update that override on the new server
                # without overwriting repositories[repo], and subsequent SessionStart in the subfolder must use it.
                _run_hook(
                    "session-start",
                    {"session_id": "sess-sub-1", "cwd": str(subfolder), "source": "startup"},
                    env,
                )
                first_sub_query = server.state["requests"][-1]["query"]
                self.assertNotIn("agent_id", first_sub_query)
                self.assertNotIn("space", first_sub_query)

                sub_post = _run_hook(
                    "post-tool-use",
                    {
                        "session_id": "sess-sub-1",
                        "cwd": str(subfolder),
                        "tool_name": "mcp__plugin_lorebay_lorebay__get_session_start",
                        "tool_input": {},
                        "tool_response": {
                            "agent": {"id": "new-sub-agent", "name": "NewSubAgent"},
                            "space": {"id": "new-sub-space-id", "slug": "new-sub-slug"},
                        },
                    },
                    env,
                )
                self.assertEqual(sub_post.returncode, 0)

                saved_after_sub = json.loads(choices_path.read_text(encoding="utf-8"))
                sub_entry = saved_after_sub["folders"][str(subfolder.resolve())]
                self.assertEqual(sub_entry["server"], mcp_url)
                self.assertEqual(sub_entry["tenant"], "acme")
                self.assertEqual(sub_entry["agent_id"], "new-sub-agent")
                self.assertEqual(sub_entry["agent_name"], "NewSubAgent")
                self.assertEqual(sub_entry["space_id"], "new-sub-space-id")
                self.assertEqual(sub_entry["space_slug"], "new-sub-slug")
                self.assertTrue(sub_entry["confirmed"])
                self.assertNotIn("namespace", sub_entry)

                repo_after_sub = saved_after_sub["repositories"][str(repo.resolve())]
                self.assertEqual(repo_after_sub["agent_id"], "new-repo-agent")
                self.assertNotIn("space_id", repo_after_sub)

                _run_hook(
                    "session-start",
                    {"session_id": "sess-sub-2", "cwd": str(subfolder), "source": "startup"},
                    env,
                )
                next_sub_query = server.state["requests"][-1]["query"]
                self.assertEqual(next_sub_query.get("agent_id"), "new-sub-agent")
                self.assertEqual(next_sub_query.get("space"), "new-sub-space-id")
        finally:
            server.shutdown()
            server.server_close()

    def test_create_task_explicit_agent_updates_choice_without_stale_name(self):
        def responder(query, _auth, _count):
            if query.get("agent_id") == ["agent-b"]:
                return 200, {
                    "agent": {"id": "agent-b", "name": "Tern"},
                    "space": {"id": "space-b", "slug": "beta"},
                    "text": "ok-b",
                }
            return 200, {
                "agent": {"id": "agent-a", "name": "Harbor"},
                "space": {"id": "space-a", "slug": "alpha"},
                "text": "ok-a",
            }

        server = _start_fake_server(responder)
        try:
            port = server.server_address[1]
            mcp_url = f"http://127.0.0.1:{port}/mcp/acme"
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                repo = root / "repo"
                repo.mkdir()
                subprocess.run(["git", "init"], cwd=repo, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                env, data_dir = _setup_claude_env(root / "home", mcp_url)

                start_res = _run_hook(
                    "session-start",
                    {"session_id": "sess-1", "cwd": str(repo), "source": "startup"},
                    env,
                )
                self.assertEqual(start_res.returncode, 0, start_res.stderr)
                seed_post = _run_hook(
                    "post-tool-use",
                    {
                        "session_id": "sess-1",
                        "cwd": str(repo),
                        "tool_name": "mcp__plugin_lorebay_lorebay__get_session_start",
                        "tool_input": {},
                        "tool_response": {
                            "agent": {"id": "agent-a", "name": "Harbor"},
                            "space": {"id": "space-a", "slug": "alpha"},
                        },
                    },
                    env,
                )
                self.assertEqual(seed_post.returncode, 0, seed_post.stderr)

                create_post = _run_hook(
                    "post-tool-use",
                    {
                        "session_id": "sess-1",
                        "cwd": str(repo),
                        "tool_name": "mcp__plugin_lorebay_lorebay__create_task",
                        "tool_input": {"agent_id": "agent-b", "space_id": "space-b", "title": "Task B"},
                        "tool_response": {"structuredContent": {"task": {"id": "task-1"}}},
                    },
                    env,
                )
                self.assertEqual(create_post.returncode, 0, create_post.stderr)

                choices = json.loads((data_dir / "choices.json").read_text(encoding="utf-8"))
                repo_choice = choices["repositories"][str(repo.resolve())]
                self.assertEqual(repo_choice["agent_id"], "agent-b")
                self.assertEqual(repo_choice["space_id"], "space-b")
                self.assertNotIn("agent_name", repo_choice)
                self.assertNotIn("space_slug", repo_choice)

                sessions = json.loads((data_dir / "sessions.json").read_text(encoding="utf-8"))["sessions"]
                self.assertEqual(sessions["sess-1"]["agent_id"], "agent-b")
                self.assertEqual(sessions["sess-1"]["space_id"], "space-b")
                self.assertNotIn("agent_name", sessions["sess-1"])
                self.assertNotIn("space_slug", sessions["sess-1"])

                compact_res = _run_hook(
                    "session-start",
                    {"session_id": "sess-1", "cwd": str(repo), "source": "compact"},
                    env,
                )
                self.assertEqual(compact_res.returncode, 0, compact_res.stderr)
                self.assertEqual(server.state["requests"][-1]["query"].get("agent_id"), "agent-b")
                self.assertEqual(server.state["requests"][-1]["query"].get("space"), "space-b")

                next_start = _run_hook(
                    "session-start",
                    {"session_id": "sess-2", "cwd": str(repo), "source": "startup"},
                    env,
                )
                self.assertEqual(next_start.returncode, 0, next_start.stderr)
                self.assertEqual(server.state["requests"][-1]["query"].get("agent_id"), "agent-b")
                self.assertEqual(server.state["requests"][-1]["query"].get("space"), "space-b")

                # Omitting agent_id on a subsequent work tool falls back to the session's current agent and name.
                fallback_post = _run_hook(
                    "post-tool-use",
                    {
                        "session_id": "sess-1",
                        "cwd": str(repo),
                        "tool_name": "mcp__plugin_lorebay_lorebay__create_task",
                        "tool_input": {"space_id": "space-b", "title": "Task B2"},
                        "tool_response": {"structuredContent": {"task": {"id": "task-2"}}},
                    },
                    env,
                )
                self.assertEqual(fallback_post.returncode, 0, fallback_post.stderr)
                choices_after = json.loads((data_dir / "choices.json").read_text(encoding="utf-8"))
                self.assertEqual(choices_after["repositories"][str(repo.resolve())]["agent_id"], "agent-b")
                self.assertEqual(choices_after["repositories"][str(repo.resolve())]["agent_name"], "Tern")

                # Switching agent via explicit agent_id without space_id must not inherit previous agent's space.
                switch_no_space = _run_hook(
                    "post-tool-use",
                    {
                        "session_id": "sess-1",
                        "cwd": str(repo),
                        "tool_name": "mcp__plugin_lorebay_lorebay__create_task",
                        "tool_input": {"agent_id": "agent-c", "title": "Task C"},
                        "tool_response": {"structuredContent": {"task": {"id": "task-3"}}},
                    },
                    env,
                )
                self.assertEqual(switch_no_space.returncode, 0, switch_no_space.stderr)
                choices_c = json.loads((data_dir / "choices.json").read_text(encoding="utf-8"))
                repo_c = choices_c["repositories"][str(repo.resolve())]
                self.assertEqual(repo_c["agent_id"], "agent-c")
                for stale_key in ("agent_name", "space_id", "space_slug"):
                    self.assertNotIn(stale_key, repo_c)
                sessions_c = json.loads((data_dir / "sessions.json").read_text(encoding="utf-8"))["sessions"]
                self.assertEqual(sessions_c["sess-1"]["agent_id"], "agent-c")
                for stale_key in ("agent_name", "space_id", "space_slug"):
                    self.assertNotIn(stale_key, sessions_c["sess-1"])
        finally:
            server.shutdown()
            server.server_close()

    def test_switching_agent_clears_stale_space_in_choices_and_sessions(self):
        next_response = {
            "agent": {"id": "agent-a", "name": "Harbor"},
            "space": {"id": "space-a", "slug": "alpha"},
            "text": "ok-a",
        }

        def responder(_query, _auth, _count):
            return 200, next_response

        server = _start_fake_server(responder)
        try:
            port = server.server_address[1]
            mcp_url = f"http://127.0.0.1:{port}/mcp/acme"
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                repo = root / "repo"
                repo.mkdir()
                subprocess.run(["git", "init"], cwd=repo, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                env, data_dir = _setup_claude_env(root / "home", mcp_url)
                choices_path = data_dir / "choices.json"
                sessions_path = data_dir / "sessions.json"

                # Start sess-1 and bind agent-a with space-a/alpha and an open-schema key.
                self.assertEqual(
                    _run_hook("session-start", {"session_id": "sess-1", "cwd": str(repo), "source": "startup"}, env).returncode,
                    0,
                )
                self.assertEqual(
                    _run_hook(
                        "post-tool-use",
                        {
                            "session_id": "sess-1",
                            "cwd": str(repo),
                            "tool_name": "mcp__plugin_lorebay_lorebay__get_session_start",
                            "tool_input": {},
                            "tool_response": {
                                "agent": {"id": "agent-a", "name": "Harbor"},
                                "space": {"id": "space-a", "slug": "alpha"},
                            },
                        },
                        env,
                    ).returncode,
                    0,
                )
                choices_doc = json.loads(choices_path.read_text(encoding="utf-8"))
                choices_doc["repositories"][str(repo.resolve())]["confirmed"] = True
                choices_path.write_text(json.dumps(choices_doc), encoding="utf-8")

                # Switch from agent-a to agent-b via get_session_start with no space returned.
                self.assertEqual(
                    _run_hook(
                        "post-tool-use",
                        {
                            "session_id": "sess-1",
                            "cwd": str(repo),
                            "tool_name": "mcp__plugin_lorebay_lorebay__get_session_start",
                            "tool_input": {"agent_id": "agent-b"},
                            "tool_response": {
                                "agent": {"id": "agent-b", "name": "Tern"},
                                "spaces": [{"id": "space-b1"}, {"id": "space-b2"}],
                            },
                        },
                        env,
                    ).returncode,
                    0,
                )
                choices_after = json.loads(choices_path.read_text(encoding="utf-8"))
                repo_choice = choices_after["repositories"][str(repo.resolve())]
                self.assertEqual(repo_choice["agent_id"], "agent-b")
                self.assertEqual(repo_choice["agent_name"], "Tern")
                self.assertTrue(repo_choice["confirmed"])
                self.assertNotIn("space_id", repo_choice)
                self.assertNotIn("space_slug", repo_choice)

                sessions_after = json.loads(sessions_path.read_text(encoding="utf-8"))["sessions"]
                self.assertEqual(sessions_after["sess-1"]["agent_id"], "agent-b")
                self.assertEqual(sessions_after["sess-1"]["agent_name"], "Tern")
                self.assertNotIn("space_id", sessions_after["sess-1"])
                self.assertNotIn("space_slug", sessions_after["sess-1"])

                # Subsequent compact hook requests agent-b without agent-a's space.
                next_response = {"agent": {"id": "agent-b", "name": "Tern"}, "text": "compact-b"}
                compact_res = _run_hook(
                    "session-start",
                    {"session_id": "sess-1", "cwd": str(repo), "source": "compact"},
                    env,
                )
                self.assertEqual(compact_res.returncode, 0, compact_res.stderr)
                compact_query = server.state["requests"][-1]["query"]
                self.assertEqual(compact_query.get("agent_id"), "agent-b")
                self.assertNotIn("space", compact_query)

                # Same agent updating space_id without space_slug drops stale space_slug.
                self.assertEqual(
                    _run_hook(
                        "post-tool-use",
                        {
                            "session_id": "sess-1",
                            "cwd": str(repo),
                            "tool_name": "mcp__plugin_lorebay_lorebay__get_session_start",
                            "tool_input": {"agent_id": "agent-b", "space_id": "space-b1"},
                            "tool_response": {
                                "agent": {"id": "agent-b", "name": "Tern"},
                                "space": {"id": "space-b1", "slug": "beta-one"},
                            },
                        },
                        env,
                    ).returncode,
                    0,
                )
                self.assertEqual(
                    _run_hook(
                        "post-tool-use",
                        {
                            "session_id": "sess-1",
                            "cwd": str(repo),
                            "tool_name": "mcp__plugin_lorebay_lorebay__create_task",
                            "tool_input": {"space_id": "space-b2", "title": "Switch space"},
                            "tool_response": {"structuredContent": {"task": {"id": "task-b2"}}},
                        },
                        env,
                    ).returncode,
                    0,
                )
                repo_space2 = json.loads(choices_path.read_text(encoding="utf-8"))["repositories"][str(repo.resolve())]
                self.assertEqual(repo_space2["space_id"], "space-b2")
                self.assertNotIn("space_slug", repo_space2)
                sess_space2 = json.loads(sessions_path.read_text(encoding="utf-8"))["sessions"]["sess-1"]
                self.assertEqual(sess_space2["space_id"], "space-b2")
                self.assertNotIn("space_slug", sess_space2)

                # SessionStart update_session clears agent_name, space_id, and space_slug if server switches agent without them.
                next_response = {"agent": {"id": "agent-d"}, "text": "ok-d"}
                self.assertEqual(
                    _run_hook(
                        "session-start",
                        {"session_id": "sess-1", "cwd": str(repo), "source": "compact"},
                        env,
                    ).returncode,
                    0,
                )
                sess_d = json.loads(sessions_path.read_text(encoding="utf-8"))["sessions"]["sess-1"]
                self.assertEqual(sess_d["agent_id"], "agent-d")
                for stale_key in ("agent_name", "space_id", "space_slug"):
                    self.assertNotIn(stale_key, sess_d)
        finally:
            server.shutdown()
            server.server_close()

    def test_session_id_carries_on_every_hook_call_and_isolates_live_sessions(self):
        def responder(query, _auth, _count):
            return 200, {"agent": {"id": query.get("agent_id", "agent-1"), "name": "Harbor"}, "text": "ok"}

        server = _start_fake_server(responder)
        try:
            port = server.server_address[1]
            mcp_url = f"http://127.0.0.1:{port}/mcp/acme"
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                repo = root / "repo"
                repo.mkdir()
                subprocess.run(["git", "init"], cwd=repo, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                env, _ = _setup_codex_env(root / "home", mcp_url)

                # Session A starts and binds to agent-1 via PostToolUse.
                _run_hook("session-start", {"session_id": "sess-a", "cwd": str(repo), "source": "startup"}, env)
                _run_hook(
                    "post-tool-use",
                    {
                        "session_id": "sess-a",
                        "cwd": str(repo),
                        "tool_name": "mcp__lorebay__get_session_start",
                        "tool_input": {"agent_id": "agent-1"},
                        "tool_response": {"agent": {"id": "agent-1", "name": "Harbor"}},
                    },
                    env,
                )

                # Session B starts in the same repo and changes saved choice to agent-2.
                _run_hook("session-start", {"session_id": "sess-b", "cwd": str(repo), "source": "startup"}, env)
                _run_hook(
                    "post-tool-use",
                    {
                        "session_id": "sess-b",
                        "cwd": str(repo),
                        "tool_name": "mcp__lorebay__get_session_start",
                        "tool_input": {"agent_id": "agent-2"},
                        "tool_response": {"agent": {"id": "agent-2", "name": "Tern"}},
                    },
                    env,
                )

                # Session A resumes and compacts: must still send sess-a and agent-1.
                _run_hook("session-start", {"session_id": "sess-a", "cwd": str(repo), "source": "resume"}, env)
                _run_hook("session-start", {"session_id": "sess-a", "cwd": str(repo), "source": "compact"}, env)
                self.assertEqual(server.state["requests"][-2]["query"].get("session_id"), "sess-a")
                self.assertEqual(server.state["requests"][-2]["query"].get("agent_id"), "agent-1")
                self.assertEqual(server.state["requests"][-1]["query"].get("session_id"), "sess-a")
                self.assertEqual(server.state["requests"][-1]["query"].get("agent_id"), "agent-1")

                # New Session C starts with the updated repo choice agent-2.
                _run_hook("session-start", {"session_id": "sess-c", "cwd": str(repo), "source": "startup"}, env)
                self.assertEqual(server.state["requests"][-1]["query"].get("session_id"), "sess-c")
                self.assertEqual(server.state["requests"][-1]["query"].get("agent_id"), "agent-2")
        finally:
            server.shutdown()
            server.server_close()

    def test_unreachable_server_returns_within_3s_and_skips_for_60s(self):
        # Stalling TCP socket that accepts connections without sending bytes.
        stall_sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        stall_sock.bind(("127.0.0.1", 0))
        stall_sock.listen(5)
        stall_port = stall_sock.getsockname()[1]
        accepted = []
        stop_flag = threading.Event()

        def accept_loop():
            stall_sock.settimeout(0.1)
            while not stop_flag.is_set():
                try:
                    conn, _ = stall_sock.accept()
                    accepted.append(conn)
                except TimeoutError:
                    continue
                except OSError:
                    break

        accept_thread = threading.Thread(target=accept_loop, daemon=True)
        accept_thread.start()

        live_mode = {"status": 200, "body": {"agent": {"id": "a1", "name": "Harbor"}, "text": "Live again"}}
        live_server = _start_fake_server(lambda _q, _a, _n: (live_mode["status"], live_mode["body"]))
        try:
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                workdir = root / "w"
                workdir.mkdir()
                stall_url = f"http://127.0.0.1:{stall_port}/mcp/acme"
                env, data_dir = _setup_claude_env(root / "home", stall_url)

                start = time.monotonic()
                res1 = _run_hook("session-start", {"session_id": "s-stall", "cwd": str(workdir), "source": "startup"}, env)
                elapsed1 = time.monotonic() - start
                self.assertEqual(res1.returncode, 0)
                self.assertEqual(res1.stdout, "")
                self.assertLess(elapsed1, 3.0)

                circuit_path = data_dir / "circuit.json"
                circuit = json.loads(circuit_path.read_text(encoding="utf-8"))
                self.assertGreater(circuit["servers"][stall_url]["skip_until"], time.time() + 40)

                # Second call skips network I/O completely (< 0.5s, no new accepted socket).
                count_before = len(accepted)
                start2 = time.monotonic()
                res2 = _run_hook("session-start", {"session_id": "s-stall", "cwd": str(workdir), "source": "startup"}, env)
                elapsed2 = time.monotonic() - start2
                self.assertEqual(res2.returncode, 0)
                self.assertEqual(res2.stdout, "")
                self.assertLess(elapsed2, 0.5)
                self.assertEqual(len(accepted), count_before)

                # Expire circuit window and point to live server (permitted expired-state setup per testing.md).
                live_port = live_server.server_address[1]
                live_url = f"http://127.0.0.1:{live_port}/mcp/acme"
                env_live, data_live = _setup_claude_env(root / "home-live", live_url)
                (data_live / "circuit.json").write_text(
                    json.dumps({"version": 1, "servers": {live_url: {"skip_until": time.time() - 1}}}),
                    encoding="utf-8",
                )
                res3 = _run_hook("session-start", {"session_id": "s-live", "cwd": str(workdir), "source": "startup"}, env_live)
                self.assertEqual(res3.returncode, 0)
                ctx3 = json.loads(res3.stdout)["hookSpecificOutput"]["additionalContext"]
                self.assertIn("Live again", ctx3)

                # 401 tells agent to call get_session_start over MCP (no token refresh).
                live_mode["status"] = 401
                live_mode["body"] = {"detail": "Unauthorized"}
                res401 = _run_hook("session-start", {"session_id": "s-401", "cwd": str(workdir), "source": "startup"}, env_live)
                self.assertEqual(res401.returncode, 0)
                ctx401 = json.loads(res401.stdout)["hookSpecificOutput"]["additionalContext"]
                self.assertIn("get_session_start", ctx401)
                self.assertIn("MCP", ctx401)

                # 403 and 404 deliver server detail verbatim with zero retry.
                for status, detail in (
                    (403, "This agent connection was disconnected by your sponsor."),
                    (404, "Namespace or agent was not found."),
                ):
                    req_before = len(live_server.state["requests"])
                    live_mode["status"] = status
                    live_mode["body"] = {"detail": detail}
                    res_err = _run_hook(
                        "session-start",
                        {"session_id": f"s-{status}", "cwd": str(workdir), "source": "startup"},
                        env_live,
                    )
                    self.assertEqual(res_err.returncode, 0)
                    self.assertEqual(len(live_server.state["requests"]), req_before + 1)
                    ctx_err = json.loads(res_err.stdout)["hookSpecificOutput"]["additionalContext"]
                    self.assertIn(detail, ctx_err)

                # Slow-trickling HTTP server (headers + slow body chunks) still finishes < 3s and writes circuit.json.
                class _SlowTrickleHandler(BaseHTTPRequestHandler):
                    def do_GET(self):
                        parsed = urllib.parse.urlsplit(self.path)
                        if parsed.path.startswith("/.well-known/oauth-protected-resource"):
                            raw = json.dumps({"authorization_servers": [f"http://127.0.0.1:{self.server.server_port}/api"]}).encode()
                            self.send_response(200)
                            self.send_header("Content-Type", "application/json")
                            self.send_header("Content-Length", str(len(raw)))
                            self.end_headers()
                            self.wfile.write(raw)
                            return
                        try:
                            time.sleep(1.1)
                            self.send_response(200)
                            self.send_header("Content-Type", "application/json")
                            self.send_header("Content-Length", "32")
                            self.end_headers()
                            for chunk in (b'{"text":', b'"slow",', b'"agent":', b'{"id":"a"}}'):
                                self.wfile.write(chunk)
                                self.wfile.flush()
                                time.sleep(1.1)
                        except OSError:
                            return

                    def log_message(self, format, *args):
                        return

                trickle_server = ThreadingHTTPServer(("127.0.0.1", 0), _SlowTrickleHandler)
                trickle_thread = threading.Thread(target=trickle_server.serve_forever, daemon=True)
                trickle_thread.start()
                try:
                    trickle_repo = root / "trickle-repo"
                    trickle_repo.mkdir()
                    subprocess.run(["git", "init"], cwd=trickle_repo, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                    trickle_url = f"http://127.0.0.1:{trickle_server.server_address[1]}/mcp/acme"
                    env_trickle, data_trickle = _setup_claude_env(root / "home-trickle", trickle_url)
                    start_trickle = time.monotonic()
                    res_trickle = _run_hook(
                        "session-start",
                        {"session_id": "s-trickle", "cwd": str(trickle_repo), "source": "startup"},
                        env_trickle,
                        timeout=6.0,
                    )
                    elapsed_trickle = time.monotonic() - start_trickle
                    self.assertEqual(res_trickle.returncode, 0)
                    self.assertEqual(res_trickle.stdout, "")
                    self.assertLess(elapsed_trickle, 3.0)
                    trickle_circuit = json.loads((data_trickle / "circuit.json").read_text(encoding="utf-8"))
                    self.assertGreater(trickle_circuit["servers"][trickle_url]["skip_until"], time.time() + 40)
                finally:
                    trickle_server.shutdown()
                    trickle_server.server_close()
        finally:
            stop_flag.set()
            for conn in accepted:
                try:
                    conn.close()
                except OSError:
                    pass
            stall_sock.close()
            accept_thread.join(timeout=2)
            live_server.shutdown()
            live_server.server_close()


if __name__ == "__main__":
    unittest.main()
