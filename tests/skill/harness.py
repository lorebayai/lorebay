from datetime import datetime
import hashlib
import json
import os
import queue
import re
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

from configuration import WORKSPACE, RunInterrupted, require


class ModelUnavailable(RuntimeError):
    pass


def stop(child):
    try:
        os.killpg(child.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        child.wait(timeout=5)
    except subprocess.TimeoutExpired:
        os.killpg(child.pid, signal.SIGKILL)
        child.wait(timeout=5)
    finally:
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass


def scrub(value, clean):
    if isinstance(value, dict):
        return {key: ("<redacted>" if key.lower() in {
            "access_token", "refresh_token", "password", "authorization", "client_secret",
        } else scrub(item, clean)) for key, item in value.items()}
    if isinstance(value, list):
        return [scrub(item, clean) for item in value]
    return clean(value) if isinstance(value, str) else value


class _JsonSession:
    def __init__(self, command, environment, project, *, pass_fds=()):
        self.child = subprocess.Popen(
            command,
            cwd=project,
            env=environment,
            start_new_session=True,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            pass_fds=pass_fds,
        )
        assert self.child.stdin is not None and self.child.stdout is not None
        self.stdin, self.stdout = self.child.stdin, self.child.stdout
        self.incoming = queue.Queue()
        self.notifications = []
        self._number = 0
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()

    def _read(self):
        for line in self.stdout:
            self.incoming.put(line)
        self.incoming.put(None)

    def __enter__(self):
        return self

    def __exit__(self, *_exc):
        try:
            stop(self.child)
        finally:
            try:
                self.reader.join(timeout=5)
            finally:
                for stream in (self.stdin, self.stdout):
                    try:
                        stream.close()
                    except OSError:
                        pass

    def _next_line(self, deadline):
        try:
            return self.incoming.get(timeout=max(0, deadline - time.monotonic()))
        except queue.Empty:
            # `queue.Empty` has no message, and the runner reads an empty error as none.
            raise RuntimeError("Harness app-server timed out") from None

    def request(self, method, params, timeout=60):
        self._number += 1
        req_id = self._number
        self.stdin.write(json.dumps(self._request(req_id, method, params)) + "\n")
        self.stdin.flush()
        deadline = time.monotonic() + timeout
        while True:
            line = self._next_line(deadline)
            require(line is not None, "Harness app-server ended before responding")
            message = json.loads(line)
            response = self._response(message, req_id)
            if response is not None:
                return response
            self.notifications.append(message)

    def _request(self, req_id, method, params):
        return {"id": req_id, "method": method, "params": params}

    def _response(self, message, req_id):
        if message.get("id") == req_id:
            require("error" not in message, "Harness request failed: " + json.dumps(message.get("error")))
            return message["result"]
        return None

    def wait_notification(self, predicate, timeout=120):
        for note in self.notifications:
            if predicate(note):
                return note
        deadline = time.monotonic() + timeout
        while True:
            line = self._next_line(deadline)
            require(line is not None, "Harness app-server ended before notification")
            message = json.loads(line)
            self.notifications.append(message)
            if predicate(message):
                return message


class _CodexAppSession(_JsonSession):
    def __init__(self, command, *args, **kwargs):
        super().__init__([*command, "app-server", "--stdio"], *args, **kwargs)

    def __enter__(self):
        try:
            self.request("initialize", {"clientInfo": {"name": "skill-acceptance", "version": "1"}})
            self.stdin.write('{"method":"initialized"}\n')
            self.stdin.flush()
            return self
        except BaseException:
            self.__exit__(*sys.exc_info())
            raise


class _ClaudeInventory(_JsonSession):
    def _request(self, req_id, method, params):
        return {"type": "control_request", "request_id": str(req_id), "request": {"subtype": method, **params}}

    def _response(self, message, req_id):
        response = message.get("response", {})
        if message.get("type") == "control_response" and response.get("request_id") == str(req_id):
            require(response["subtype"] == "success", "Harness tool discovery failed")
            return response.get("response", {})
        return None


class Harness:
    def __init__(self, home, project, timeout, clean, lock_fd=None):
        self.home, self.project, self.timeout, self.clean = home, project, timeout, clean
        self.session = None
        self.events = []
        self.tools = set()
        self.loaded = False
        self.skill_reads = {}
        self.skill = home["skill"]
        self.digest = None
        self.lock_fd = lock_fd
        self.hook_sessions = []
        self.turn_count = 0
        self.prompt_hooks = []
        self.stop_hooks = []
        self._seen_codex_hook_items = set()
        self._turn_stream_hook_prompts = {}
        self._turn_stream_hook_prompt_events = {}
        self._seen_antigravity_steps = set()
        self._antigravity_tools_captured = False
        self._antigravity_tool_calls = {}
        self._antigravity_stream_error = None
        self._pending_antigravity_timing = None

    def environment(self):
        environment = {
            key: value for key, value in os.environ.items()
            if not key.startswith(("CLAUDE", "CODEX", "ANTHROPIC", "OPENAI", "LOREBAY", "ANTIGRAVITY"))
            and key not in {"PLUGIN_DATA", "PLUGIN_ROOT"}
        }
        environment.update(self.home["environment"])
        if self.lock_fd is not None:
            environment["LOREBAY_TEST_HOME_LOCK_FD"] = str(self.lock_fd)
        return environment

    def inherited_fds(self):
        return (self.lock_fd,) if self.lock_fd is not None else ()

    def inventory(self):
        if self.home["harness"] == "codex":
            self.codex_tools()
        elif self.home["harness"] == "claude":
            command = [*self.home["command"], "--print", "--verbose",
                       "--input-format", "stream-json", "--output-format", "stream-json"]
            with _ClaudeInventory(command, self.environment(), self.project, pass_fds=self.inherited_fds()) as app:
                app.request("initialize", {})
                deadline = time.monotonic() + self.timeout
                while time.monotonic() < deadline:
                    servers = [row for row in app.request("mcp_status", {})["mcpServers"]
                               if row["name"].startswith("lorebay-")]
                    if not any(row["status"] == "pending" for row in servers):
                        self.tools = {tool["name"] for row in servers for tool in row.get("tools", [])}
                        break
                    time.sleep(0.1)
        else:
            invoked = time.time_ns()
            with _JsonSession([*self.home["command"], "acp"], self.environment(), self.project,
                              pass_fds=self.inherited_fds()) as app:
                app.request("initialize", {"protocolVersion": 1, "clientCapabilities": {}})
                app.request("session/new", {"cwd": str(self.project), "mcpServers": []}, timeout=self.timeout)
                self._capture_antigravity_tools(invoked)
        require(self.tools, "No Lorebay tools; reconnect this home's Lorebay connection outside the suite")

    def _model_failure(self, diagnostic):
        if re.search(r"(?i)not (?:logged|signed) in|authentication[_ ](?:failed|required|error)|sign in again|"
                     r"(?:usage|rate)[_ -]limit|quota|out of (?:usage|credits)|hit your limit", diagnostic):
            raise ModelUnavailable(
                f'{self.home["harness"]} home {self.home["environment"]["HOME"]}: '
                "model sign-in or usage unavailable; sign in or restore usage outside the suite. "
                + self.clean(diagnostic)
            )

    def _antigravity_command(self, text):
        command = list(self.home["command"]) + [
            "--no-server", "--output-format", "stream-json",
            "--dangerously-skip-permissions",
        ]
        if self.session:
            command += ["--conversation", self.session]
        command.append(f"--print={text}")
        return command

    def _read_stream_with_timestamps(self, child, timed_lines):
        stderr_chunks = []

        def drain_stdout():
            for line in child.stdout:
                timed_lines.append((time.monotonic(), line))

        def drain_stderr():
            stderr_chunks.append(child.stderr.read())

        t_out = threading.Thread(target=drain_stdout, daemon=True)
        t_err = threading.Thread(target=drain_stderr, daemon=True)
        t_out.start()
        t_err.start()
        try:
            child.wait(timeout=self.timeout)
        except (subprocess.TimeoutExpired, RunInterrupted):
            stop(child)
            t_out.join(timeout=5)
            t_err.join(timeout=5)
            raise
        t_out.join(timeout=5)
        t_err.join(timeout=5)
        return "".join(stderr_chunks)

    @staticmethod
    def _record_stream_hook_timing(timed_events):
        user_ts = None
        pre_turn_system_seconds = None
        saw_turn_work = False
        last_step_done_ts = None
        result_ts = None
        for ts, event in timed_events:
            kind = event.get("event")
            if kind == "step_update" and isinstance(event.get("step_update"), dict):
                su = event["step_update"]
                step_type = su.get("step_type")
                state = su.get("state")
                if step_type == "user_input" and state == "DONE":
                    user_ts = ts
                    pre_turn_system_seconds = None
                    saw_turn_work = False
                    last_step_done_ts = None
                elif (
                    user_ts is not None
                    and not saw_turn_work
                    and step_type == "system_message"
                    and pre_turn_system_seconds is None
                ):
                    pre_turn_system_seconds = round(ts - user_ts, 3)
                elif user_ts is not None and step_type in {"agent_response", "tool"}:
                    saw_turn_work = True
                    if state == "DONE":
                        last_step_done_ts = ts
            elif kind == "result" and user_ts is not None:
                result_ts = ts
        record = {}
        if pre_turn_system_seconds is not None:
            record["pre_turn_system_seconds"] = pre_turn_system_seconds
        if last_step_done_ts is not None and result_ts is not None:
            record["stop_hook_seconds"] = round(result_ts - last_step_done_ts, 3)
        return record

    def _run_stream(self, command, text, *, stdin_text=True, hook_timing=False):
        previous = self.session
        self._antigravity_stream_error = None
        self._pending_antigravity_timing = None
        child = subprocess.Popen(
            command, cwd=self.project, env=self.environment(), start_new_session=True,
            stdin=subprocess.PIPE if stdin_text else subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            pass_fds=self.inherited_fds(),
        )
        timed_lines = []
        stdout = stderr = ""
        parsed_events = []
        try:
            try:
                if hook_timing and self.home["harness"] == "antigravity":
                    stderr = self._read_stream_with_timestamps(child, timed_lines)
                    stdout = "".join(line for _, line in timed_lines)
                else:
                    stdout, stderr = child.communicate(text if stdin_text else None, timeout=self.timeout)
            except (subprocess.TimeoutExpired, RunInterrupted):
                if not (hook_timing and self.home["harness"] == "antigravity"):
                    stop(child)
                    stdout, stderr = child.communicate(timeout=5)
                raise
            finally:
                raw_lines = timed_lines if timed_lines else [(None, line) for line in stdout.splitlines()]
                timed_events = []
                for ts, raw_line in raw_lines:
                    line = raw_line.rstrip("\r\n")
                    try:
                        event = json.loads(line)
                    except ValueError:
                        event = {"diagnostic": line}
                    if not isinstance(event, dict):
                        event = {"diagnostic": line}
                    parsed_events.append(event)
                    if ts is not None:
                        timed_events.append((ts, event))
                    item = event.get("item") if isinstance(event.get("item"), dict) else {}
                    raw_id = item.get("id")
                    is_hp = event.get("type") == "item.completed" and item.get("type") == "hook_prompt"
                    hook_prompt_id = raw_id if (is_hp and isinstance(raw_id, str) and raw_id) else None
                    event_entry = None
                    if not (hook_prompt_id and hook_prompt_id in self._turn_stream_hook_prompts):
                        event_entry = scrub(event, self.clean)
                        self.events.append(event_entry)
                    self.inspect(event, event_entry=event_entry)
                if timed_events:
                    self._pending_antigravity_timing = self._record_stream_hook_timing(timed_events)
            failures = [event for event in parsed_events if event.get("type") == "turn.failed"
                        or (event.get("type") == "result" and event.get("is_error"))]
            if child.returncode or failures or self._antigravity_stream_error:
                diagnostic = failures or [event for event in parsed_events if event.get("type") == "error"]
                diagnostic = json.dumps(diagnostic) + stderr + (self._antigravity_stream_error or "")
                self._model_failure(diagnostic)
                raise RuntimeError("Harness failed: " + self.clean(diagnostic))
            require(self.session, "Harness did not identify its continuing session")
            if previous:
                require(self.session == previous, "Harness changed session ID on resume")
            return parsed_events
        finally:
            stop(child)
            for stream in (child.stdin, child.stdout, child.stderr):
                if stream:
                    stream.close()

    def _run_codex_app_turn(self, text):
        """Run a new thread's first turn where hook runs are reported: `exec --json` and rollouts drop them."""
        with _CodexAppSession(
            self.home["command"], self.environment(), self.project, pass_fds=self.inherited_fds()
        ) as app:
            try:
                # An explicit `cwd` makes Codex save project trust in config.toml; the process's `cwd` is the default.
                started = app.request("thread/start", {
                    "sandbox": "workspace-write", "approvalPolicy": "never",
                    "config": {
                        "bypass_hook_trust": True, "sandbox_workspace_write.network_access": True,
                        "mcp_servers.lorebay.default_tools_approval_mode": "approve",
                    },
                })
                self.session = started["thread"]["id"]
                app.request("turn/start", {"threadId": self.session, "input": [{"type": "text", "text": text}]})
                done = app.wait_notification(
                    lambda note: note.get("method") == "turn/completed", timeout=self.timeout,
                )["params"]["turn"]
                if done["status"] != "completed":
                    self._model_failure(json.dumps(done.get("error")))
                require(done["status"] == "completed", "Harness failed: " + self.clean(json.dumps(done.get("error"))))
            finally:
                for note in app.notifications:
                    if note.get("method") in {"hook/started", "hook/completed", "item/completed", "turn/completed"}:
                        self.events.append(scrub(note, self.clean))
                        item = note.get("params", {}).get("item", {})
                        if item.get("type") == "commandExecution":
                            self._note_skill_read(
                                item.get("command"), item.get("exitCode"), item.get("aggregatedOutput"),
                            )

    def _note_skill_read(self, command, exit_code, output):
        if exit_code == 0 and self.skill in (command or "") and "# Lorebay" in (output or ""):
            self.loaded = True

    def _note_antigravity_skill_read(self, entry):
        if entry.get("type") != "GENERIC" or entry.get("status") != "DONE":
            return
        content = entry.get("content") or ""
        if "# Lorebay" not in content:
            return
        call = self._antigravity_tool_calls.get(entry.get("step_index"))
        if not isinstance(call, dict):
            return
        tool_name = call.get("tool_name")
        params = call.get("parameters") if isinstance(call.get("parameters"), dict) else {}
        skill_real = os.path.realpath(self.skill)
        if tool_name in {"read_file", "view_file"}:
            raw_target = params.get("Path") or params.get("AbsolutePath") or params.get("path")
            if not isinstance(raw_target, str) or not raw_target.strip():
                return
            candidate = raw_target if os.path.isabs(raw_target) else os.path.join(self.project, raw_target)
            if os.path.realpath(candidate) == skill_real:
                self.loaded = True
        elif tool_name == "run_command" and entry.get("exit_code") == 0:
            cmd = params.get("CommandLine")
            if not isinstance(cmd, str) or not cmd:
                return
            targets = {self.skill, skill_real}
            if any(re.search(rf"(?<![\w./-]){re.escape(target)}(?![\w./-])", cmd) for target in targets):
                self.loaded = True

    def _capture_antigravity_tools(self, invoked_at_ns):
        raw_home = (self.home.get("environment") or {}).get("HOME")
        if not raw_home:
            return
        mcp_dir = Path(raw_home) / ".gemini" / "antigravity-cli" / "mcp" / "lorebay"
        if not mcp_dir.is_dir():
            return
        files = sorted(mcp_dir.glob("*.json"))
        if not files:
            return
        discovered = set()
        for path in files:
            try:
                if path.stat().st_mtime_ns < invoked_at_ns:
                    return
                doc = json.loads(path.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                return
            name = doc.get("name") if isinstance(doc, dict) else None
            if not isinstance(name, str) or not name.strip():
                return
            discovered.add(name.strip())
        if discovered:
            self.tools = discovered
            self._antigravity_tools_captured = True

    def _collect_antigravity_transcript(self, *, hook_timing=False):
        raw_home = (self.home.get("environment") or {}).get("HOME")
        if not raw_home or not self.session:
            return []
        transcript = (
            Path(raw_home) / ".gemini" / "antigravity-cli" / "brain" / self.session
            / ".system_generated" / "logs" / "transcript_full.jsonl"
        )
        if not transcript.is_file():
            return []
        try:
            lines = transcript.read_text(encoding="utf-8").splitlines()
        except OSError:
            return []
        new_steps = []
        input_created = None
        first_post_input_created = None
        for line_no, line in enumerate(lines, 1):
            if not line.strip():
                continue
            try:
                entry = json.loads(line)
            except ValueError:
                continue
            if not isinstance(entry, dict):
                continue
            step_key = entry.get("step_index") if isinstance(entry.get("step_index"), int) else f"line:{line_no}"
            if step_key in self._seen_antigravity_steps:
                continue
            self._seen_antigravity_steps.add(step_key)
            new_steps.append(entry)
            self.events.append(scrub(entry, self.clean))
            self._note_antigravity_skill_read(entry)
            etype = entry.get("type")
            if etype == "USER_INPUT" and isinstance(entry.get("created_at"), str):
                input_created = entry["created_at"]
                first_post_input_created = None
            elif (
                input_created is not None
                and first_post_input_created is None
                and etype in {"SYSTEM_MESSAGE", "PLANNER_RESPONSE"}
                and isinstance(entry.get("created_at"), str)
            ):
                first_post_input_created = entry["created_at"]
            if etype == "SYSTEM_MESSAGE":
                content = entry.get("content") or ""
                source = entry.get("source")
                if source == "SYSTEM_SDK":
                    if "SessionStart hook" in content or (
                        "Lorebay session_id:" in content and "PreInvocation hook" not in content
                    ):
                        self.hook_sessions.append(self.session)
                    elif "PreInvocation hook" in content:
                        self.prompt_hooks.append({
                            "turn": self.turn_count, "session_id": self.session, "text": self.clean(content),
                        })
                elif source == "SYSTEM" and "Stop hook blocked termination:" in content:
                    self.stop_hooks.append({
                        "turn": self.turn_count, "session_id": self.session, "text": self.clean(content),
                    })
        if hook_timing or self._pending_antigravity_timing:
            timing = dict(self._pending_antigravity_timing or {})
            if input_created and first_post_input_created:
                try:
                    t0 = datetime.fromisoformat(input_created.replace("Z", "+00:00"))
                    t1 = datetime.fromisoformat(first_post_input_created.replace("Z", "+00:00"))
                    timing["transcript_pre_model_seconds"] = round((t1 - t0).total_seconds(), 3)
                except ValueError:
                    pass
            if timing:
                self.events.append(scrub({
                    "type": "antigravity_hook_timing", "turn": self.turn_count,
                    "session_id": self.session, **timing,
                }, self.clean))
            self._pending_antigravity_timing = None
        return new_steps

    def turn(self, text, hook_timing=False, *, probe=False):
        self.turn_count += 1
        self._turn_stream_hook_prompts = {}
        self._turn_stream_hook_prompt_events = {}
        self.events.append({"person": self.clean(text)})
        installed = Path(self.skill).read_bytes()
        self.digest = hashlib.sha256(installed).hexdigest()
        require(self.digest == hashlib.sha256((WORKSPACE / "skill/skills/lorebay/SKILL.md").read_bytes()).hexdigest(),
                "Installed skill differs from this checkout")
        app_server = hook_timing and self.home["harness"] == "codex" and not self.session
        invoked_at_ns = time.time_ns()
        turn_succeeded = False
        try:
            if app_server:
                self._run_codex_app_turn(text)
            elif self.home["harness"] == "antigravity":
                command = self._antigravity_command(text)
                if probe:
                    command += ["--disable-slash-commands", "--settings", '{"permissions":{"deny":["*"]}}']
                self._run_stream(command, None, stdin_text=False, hook_timing=hook_timing)
            else:
                command = list(self.home["command"])
                if self.home["harness"] == "claude":
                    command += [
                        "--print", "--verbose", "--output-format", "stream-json",
                        "--include-hook-events", "--permission-mode", "auto",
                    ]
                    if probe:
                        command += ["--tools", "", "--strict-mcp-config", "--mcp-config", '{"mcpServers":{}}',
                                    "--disable-slash-commands", "--settings", '{"disableAllHooks":true}']
                    if self.session:
                        command += ["--resume", self.session]
                else:
                    command += ["--no-daemon", "exec"]
                    if self.session:
                        command += ["resume", self.session]
                    command += [
                        "--dangerously-bypass-hook-trust",
                        "-c", 'sandbox_mode="workspace-write"',
                        "-c", "sandbox_workspace_write.network_access=true",
                        "-c", 'mcp_servers.lorebay.default_tools_approval_mode="approve"',
                        "--skip-git-repo-check", "--json", "-",
                    ]
                    if probe:
                        command += ["-c", "mcp_servers.lorebay.enabled=false", "-c", "features.shell_tool=false",
                                    "-c", "features.apply_patch_freeform=false", "-c", "features.multi_agent=false"]
                self._run_stream(command, text)
            if probe:
                require(not any(
                    event.get("item", {}).get("type") in {"mcp_tool_call", "command_execution"}
                    or event.get("step_update", {}).get("step_type") == "tool"
                    or any(block.get("type") == "tool_use" for block in event.get("message", {}).get("content", [])
                           if isinstance(block, dict)) for event in self.events), "Model preflight used a tool")
            turn_succeeded = True
        except Exception as error:
            if str(error).startswith(("Harness failed:", "Harness request failed:")):
                self._model_failure(str(error))
            raise
        finally:
            if self.home["harness"] == "codex" and self.session:
                self._collect_codex_hook_context()
            if self.home["harness"] == "antigravity" and self.session:
                self._collect_antigravity_transcript(hook_timing=hook_timing)
            if (
                turn_succeeded
                and self.home["harness"] == "antigravity"
                and not hook_timing
                and not self._antigravity_tools_captured
            ):
                self._capture_antigravity_tools(invoked_at_ns)

    def _collect_codex_hook_context(self):
        env = self.home["environment"]
        raw = env.get("CODEX_HOME") or ""
        codex_dir = Path(raw) if raw else Path(env.get("HOME") or Path.home()) / ".codex"
        sessions_dir = codex_dir / "sessions"
        if not sessions_dir.is_dir():
            return
        for rollout_path in sorted(sessions_dir.rglob(f"rollout-*-{self.session}.jsonl")):
            try:
                lines = rollout_path.read_text(encoding="utf-8").splitlines()
            except OSError:
                continue
            for line_no, line in enumerate(lines, 1):
                if not line.strip():
                    continue
                try:
                    entry = json.loads(line)
                except ValueError:
                    continue
                if not isinstance(entry, dict):
                    continue
                if entry.get("type") == "event_msg":
                    ev_payload = entry.get("payload")
                    run = ev_payload.get("run") if isinstance(ev_payload, dict) else None
                    if (
                        isinstance(ev_payload, dict)
                        and ev_payload.get("type") == "hook_completed"
                        and isinstance(run, dict)
                        and run.get("event_name") == "stop"
                        and (run.get("status") == "blocked" or run.get("entries"))
                    ):
                        stop_id = run.get("id") or f"stop:{rollout_path}:{line_no}"
                        if stop_id not in self._seen_codex_hook_items:
                            self._seen_codex_hook_items.add(stop_id)
                            entries = scrub(run.get("entries", []), self.clean)
                            self.stop_hooks.append({
                                "turn": self.turn_count, "session_id": self.session,
                                "status": run.get("status"), "entries": entries,
                            })
                            self.events.append(scrub({
                                "type": "codex_stop_hook", "turn": self.turn_count,
                                "session_id": self.session, "status": run.get("status"), "entries": entries,
                            }, self.clean))
                    item = ev_payload.get("item") if isinstance(ev_payload, dict) else None
                    if (
                        isinstance(ev_payload, dict)
                        and ev_payload.get("type") == "item_completed"
                        and isinstance(item, dict)
                        and item.get("type") == "HookPrompt"
                        and isinstance(item.get("fragments"), list)
                    ):
                        raw_id = item.get("id")
                        hook_prompt_id = raw_id if isinstance(raw_id, str) and raw_id else None
                        self._record_codex_hook_prompt(
                            hook_prompt_id,
                            text=self._extract_hook_prompt_text(item),
                            rollout_key=f"hook_prompt:{rollout_path}:{line_no}",
                        )
                    continue
                if entry.get("type") != "response_item":
                    continue
                payload = entry.get("payload")
                if not isinstance(payload, dict) or payload.get("type") != "message":
                    continue
                if payload.get("role") != "developer":
                    continue
                meta = payload.get("internal_chat_message_metadata_passthrough")
                kinds = meta.get("content_item_kinds") if isinstance(meta, dict) else None
                if not isinstance(kinds, list) or "hooks.additional_context" not in kinds:
                    continue
                item_id = payload.get("id") or f"{rollout_path}:{line_no}"
                if item_id in self._seen_codex_hook_items:
                    continue
                self._seen_codex_hook_items.add(item_id)
                content = payload.get("content")
                if not isinstance(content, list):
                    continue
                text = "\n".join(
                    part["text"]
                    for part in content
                    if isinstance(part, dict) and isinstance(part.get("text"), str)
                )
                if not text:
                    continue
                self.hook_sessions.append(self.session)
                self.events.append(
                    scrub({"type": "codex_hook_context", "session_id": self.session, "text": text}, self.clean)
                )

    def compact(self):
        require(self.session, "Cannot compact before starting a session")
        previous = self.session
        self.events.append({"action": "compact", "session": previous})
        if self.home["harness"] == "claude":
            command = list(self.home["command"]) + [
                "--print", "--verbose", "--output-format", "stream-json",
                "--include-hook-events", "--permission-mode", "auto", "--resume", self.session,
            ]
            events = self._run_stream(command, "/compact")
            compacted = any(
                ev.get("type") == "system" and ev.get("subtype") == "compact_boundary"
                for ev in events
            )
            require(compacted, "Claude session did not emit compact_boundary")
            return
        if self.home["harness"] == "antigravity":
            compacted = False
            # `agy --no-server` hydrates `/compact` asynchronously; retry once if the first attempt races startup.
            for _ in range(2):
                events = self._run_stream(self._antigravity_command("/compact summarize"), None, stdin_text=False)
                new_steps = self._collect_antigravity_transcript()
                compacted = any(
                    ev.get("event") == "step_update"
                    and isinstance(ev.get("step_update"), dict)
                    and ev["step_update"].get("step_type") == "checkpoint"
                    for ev in events
                ) or any(step.get("type") == "CHECKPOINT" for step in new_steps)
                if compacted:
                    break
            require(compacted, "Antigravity session did not emit checkpoint compaction")
            return
        with _CodexAppSession(
            self.home["command"], self.environment(), self.project, pass_fds=self.inherited_fds()
        ) as app:
            app.request("thread/resume", {"threadId": self.session})
            app.request("thread/compact/start", {"threadId": self.session})
            note = app.wait_notification(
                lambda msg: (
                    (msg.get("method") == "thread/compacted"
                     and msg.get("params", {}).get("threadId") == previous)
                    or (msg.get("method") == "item/completed"
                        and msg.get("params", {}).get("threadId") == previous
                        and msg.get("params", {}).get("item", {}).get("type") == "contextCompaction")
                ),
                timeout=self.timeout,
            )
            self.events.append(scrub(note, self.clean))

    @staticmethod
    def _extract_hook_prompt_text(item):
        fragments = item.get("fragments")
        if not isinstance(fragments, list):
            return ""
        return "\n".join(
            part["text"] if isinstance(part, dict) else part
            for part in fragments
            if (isinstance(part, dict) and isinstance(part.get("text"), str)) or isinstance(part, str)
        ).strip()

    def _record_codex_hook_prompt(
        self, hook_prompt_id, *, text="", raw_item=None, event_entry=None, rollout_key=None,
    ):
        scrubbed = self.clean(text) if text else ""
        if rollout_key is not None:
            if rollout_key in self._seen_codex_hook_items or not scrubbed:
                return
            self._seen_codex_hook_items.add(rollout_key)
        if hook_prompt_id and hook_prompt_id in self._turn_stream_hook_prompts:
            existing_stop = self._turn_stream_hook_prompts[hook_prompt_id]
            if scrubbed and not existing_stop.get("text"):
                existing_stop["type"] = "codex_hook_prompt"
                existing_stop["text"] = scrubbed
            existing_ev = self._turn_stream_hook_prompt_events.get(hook_prompt_id)
            if scrubbed and existing_ev is not None and not existing_ev.get("text"):
                existing_ev["text"] = scrubbed
            return
        if rollout_key is not None:
            stop_entry = {
                "turn": self.turn_count,
                "session_id": self.session,
                "type": "codex_hook_prompt",
                "text": scrubbed,
            }
            ev_entry = {
                "type": "codex_hook_prompt",
                "turn": self.turn_count,
                "session_id": self.session,
                "text": scrubbed,
            }
            self.stop_hooks.append(stop_entry)
            self.events.append(ev_entry)
        else:
            stop_entry = {
                "turn": self.turn_count,
                "session_id": self.session,
                "type": "codex_hook_prompt" if scrubbed else "hook_prompt",
                "item": scrub(raw_item, self.clean),
            }
            if scrubbed:
                stop_entry["text"] = scrubbed
                if event_entry is not None:
                    event_entry["text"] = scrubbed
            self.stop_hooks.append(stop_entry)
            ev_entry = event_entry
        if hook_prompt_id:
            self._turn_stream_hook_prompts[hook_prompt_id] = stop_entry
            if ev_entry is not None:
                self._turn_stream_hook_prompt_events[hook_prompt_id] = ev_entry

    def inspect(self, event, event_entry=None):
        if event.get("session_id"):
            self.session = event["session_id"]
        if event.get("conversation_id"):
            self.session = event["conversation_id"]
        if isinstance(event.get("result"), dict) and event["result"].get("conversation_id"):
            self.session = event["result"]["conversation_id"]
        if isinstance(event.get("step_update"), dict) and event["step_update"].get("conversation_id"):
            self.session = event["step_update"]["conversation_id"]
        if event.get("type") == "thread.started":
            self.session = event["thread_id"]
        if self.home["harness"] == "antigravity":
            if event.get("event") == "result" and isinstance(event.get("result"), dict):
                res = event["result"]
                if str(res.get("status") or "").lower() == "error" or res.get("error"):
                    self._antigravity_stream_error = str(res.get("error") or res.get("status"))
            if (
                not self._antigravity_tools_captured
                and event.get("event") == "init"
                and isinstance(event.get("init"), dict)
            ):
                matches = (re.match(r"mcp_lorebay_(.+)", name) for name in event["init"].get("tools", []))
                discovered = {match[1] for match in matches if match}
                if discovered:
                    self.tools = discovered
                    self._antigravity_tools_captured = True
            if event.get("event") == "step_update" and isinstance(event.get("step_update"), dict):
                su = event["step_update"]
                if su.get("step_type") == "tool" and isinstance(su.get("step_index"), int):
                    info = su.get("tool_info") if isinstance(su.get("tool_info"), dict) else {}
                    self._antigravity_tool_calls[su["step_index"]] = {
                        "tool_name": su.get("tool_name"),
                        "parameters": info.get("parameters"),
                    }
        if event.get("type") == "system" and event.get("subtype") == "hook_response":
            sid = event.get("session_id")
            hook_event = event.get("hook_event")
            if sid and hook_event == "SessionStart":
                self.hook_sessions.append(sid)
            if hook_event == "UserPromptSubmit":
                self.prompt_hooks.append({
                    "turn": self.turn_count,
                    "session_id": sid,
                    "stdout": scrub(event.get("stdout", ""), self.clean),
                    "exit_code": event.get("exit_code"),
                })
            if hook_event == "Stop":
                self.stop_hooks.append({
                    "turn": self.turn_count,
                    "session_id": sid,
                    "stdout": scrub(event.get("stdout", ""), self.clean),
                    "exit_code": event.get("exit_code"),
                })
        if event.get("type") == "system" and event.get("subtype") == "init":
            matches = (re.match(r"mcp__lorebay-[a-z0-9-]+__(.+)", name) for name in event.get("tools", []))
            self.tools.update(match[1] for match in matches if match)
        raw = json.dumps(event)
        item = event.get("item")
        if not isinstance(item, dict):
            item = {}
        if (event.get("type") == "item.completed" and item.get("type") == "hook_prompt"):
            hook_prompt_id = item.get("id") if isinstance(item.get("id"), str) and item.get("id") else None
            self._record_codex_hook_prompt(
                hook_prompt_id,
                text=self._extract_hook_prompt_text(item),
                raw_item=item,
                event_entry=event_entry,
            )
        if event.get("type") == "item.completed" and item.get("type") == "command_execution":
            self._note_skill_read(item.get("command"), item.get("exit_code"), item.get("aggregated_output"))
        message = event.get("message")
        if not isinstance(message, dict) or not isinstance(message.get("content"), list):
            return
        for block in message["content"]:
            if not isinstance(block, dict):
                continue
            if block.get("type") == "tool_use":
                if (block.get("name") == "Skill" and block.get("input", {}).get("skill") == "lorebay:lorebay"
                        or self.skill in json.dumps(block.get("input", {}))):
                    self.skill_reads[block.get("id")] = block.get("name")
            if (block.get("type") == "tool_result" and block.get("tool_use_id") in self.skill_reads
                    and not block.get("is_error") and (self.skill_reads[block.get("tool_use_id")] == "Skill"
                                                       or "# Lorebay" in raw or self.skill in raw)):
                self.loaded = True

    def codex_tools(self):
        self.tools.update(codex_inventory(self.home["command"], self.environment(), self.project,
                                          pass_fds=self.inherited_fds()))

    def record(self):
        return {
            "session": self.session, "harness": self.home["harness"], "skill": self.skill,
            "sha256": self.digest, "loaded": self.loaded, "tools": sorted(self.tools),
            "hook_sessions": self.hook_sessions, "prompt_hooks": self.prompt_hooks,
            "stop_hooks": self.stop_hooks, "events": self.events,
        }


def codex_inventory(command, environment, project, *, pass_fds=()):
    tools = set()
    with _CodexAppSession(command, environment, project, pass_fds=pass_fds) as app:
        cursor = None
        while True:
            result = app.request("mcpServerStatus/list", {"cursor": cursor, "serverName": "lorebay"})
            for server in result["data"]:
                if server["name"] == "lorebay":
                    require(not server.get("toolsError"), "Harness tool discovery failed")
                    tools.update(server["tools"])
            cursor = result.get("nextCursor")
            if not cursor:
                break
    return tools


def sanitize(text, credentials):
    for secret in sorted(set(credentials), key=len, reverse=True):
        if secret:
            text = text.replace(secret, "<redacted>")
    text = re.sub(r"https?://[^\s\"<>]+", "<url>", text)
    text = re.sub(r"(?:eyJ|gh[pousr]_|github_pat_|sk-)[A-Za-z0-9_.-]+", "<token>", text)
    text = re.sub(r"(?i)Bearer\s+[A-Za-z0-9._~+/-]+=*", "Bearer <redacted>", text)
    text = re.sub(r"(?i)((?:access_token|refresh_token|password|authorization)\"?\s*[:=]\s*\")[^\"]*",
                  r"\1<redacted>", text)
    return text
