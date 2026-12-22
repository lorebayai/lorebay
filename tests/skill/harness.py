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


class _CodexAppSession:
    def __init__(self, command, environment, project, *, pass_fds=()):
        self.child = subprocess.Popen(
            [*command, "app-server", "--stdio"],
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
        try:
            self.request("initialize", {"clientInfo": {"name": "skill-acceptance", "version": "1"}})
            self.stdin.write('{"method":"initialized"}\n')
            self.stdin.flush()
            return self
        except BaseException:
            self.__exit__(*sys.exc_info())
            raise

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
        self.stdin.write(json.dumps({"id": req_id, "method": method, "params": params}) + "\n")
        self.stdin.flush()
        deadline = time.monotonic() + timeout
        while True:
            line = self._next_line(deadline)
            require(line is not None, "Harness app-server ended before responding")
            message = json.loads(line)
            if message.get("id") == req_id:
                require("error" not in message, f"Harness app-server {method} failed")
                return message["result"]
            self.notifications.append(message)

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

    def environment(self):
        environment = {key: value for key, value in os.environ.items()
                       if not key.startswith(("CLAUDE", "CODEX", "ANTHROPIC", "OPENAI", "LOREBAY"))}
        environment.update(self.home["environment"])
        if self.lock_fd is not None:
            environment["LOREBAY_TEST_HOME_LOCK_FD"] = str(self.lock_fd)
        return environment

    def inherited_fds(self):
        return (self.lock_fd,) if self.lock_fd is not None else ()

    def _run_claude_stream(self, command, text):
        previous = self.session
        child = subprocess.Popen(
            command, cwd=self.project, env=self.environment(), start_new_session=True,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            pass_fds=self.inherited_fds(),
        )
        stdout = stderr = ""
        parsed_events = []
        try:
            try:
                stdout, stderr = child.communicate(text, timeout=self.timeout)
            except (subprocess.TimeoutExpired, RunInterrupted):
                stop(child)
                stdout, stderr = child.communicate(timeout=5)
                raise
            finally:
                for line in stdout.splitlines():
                    try:
                        event = json.loads(line)
                    except ValueError:
                        event = {"diagnostic": line}
                    if not isinstance(event, dict):
                        event = {"diagnostic": line}
                    parsed_events.append(event)
                    item = event.get("item") if isinstance(event.get("item"), dict) else {}
                    raw_id = item.get("id")
                    is_hp = event.get("type") == "item.completed" and item.get("type") == "hook_prompt"
                    hook_prompt_id = raw_id if (is_hp and isinstance(raw_id, str) and raw_id) else None
                    event_entry = None
                    if not (hook_prompt_id and hook_prompt_id in self._turn_stream_hook_prompts):
                        event_entry = scrub(event, self.clean)
                        self.events.append(event_entry)
                    self.inspect(event, event_entry=event_entry)
            require(child.returncode == 0, "Harness failed: " + self.clean(stderr))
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

    def turn(self, text, hook_timing=False):
        self.turn_count += 1
        self._turn_stream_hook_prompts = {}
        self._turn_stream_hook_prompt_events = {}
        self.events.append({"person": self.clean(text)})
        installed = Path(self.skill).read_bytes()
        self.digest = hashlib.sha256(installed).hexdigest()
        require(self.digest == hashlib.sha256((WORKSPACE / "skill/lorebay/SKILL.md").read_bytes()).hexdigest(),
                "Installed skill differs from this checkout")
        app_server = hook_timing and self.home["harness"] == "codex" and not self.session
        command = list(self.home["command"])
        if self.home["harness"] == "claude":
            command += [
                "--print", "--verbose", "--output-format", "stream-json",
                "--include-hook-events", "--permission-mode", "auto",
            ]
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
        try:
            if app_server:
                self._run_codex_app_turn(text)
            else:
                self._run_claude_stream(command, text)
        finally:
            if self.home["harness"] == "codex" and self.session:
                self._collect_codex_hook_context()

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
            events = self._run_claude_stream(command, "/compact")
            compacted = any(
                ev.get("type") == "system" and ev.get("subtype") == "compact_boundary"
                for ev in events
            )
            require(compacted, "Claude session did not emit compact_boundary")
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
        if event.get("type") == "thread.started":
            self.session = event["thread_id"]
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
            for prefix in ("mcp__plugin_lorebay_lorebay__", "mcp__lorebay__"):
                self.tools.update(
                    name.removeprefix(prefix) for name in event.get("tools", []) if name.startswith(prefix)
                )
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
