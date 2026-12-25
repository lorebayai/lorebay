from http.server import ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import tempfile
import threading
import unittest

from test_harness import RUN_SH, _DummyHandler, _setup_circuit_home

from configuration import load_scenarios


# The agent's own task as session-start lists it on resume; the script agent's task is never in that list.
HELD_TASK = {
    "key": "T-1", "task_id": "task-1", "title": "Audit release notes", "space": {"name": "Skill acceptance"},
    "state": "working", "latest_checkpoint": {"headline": "Started the audit"},
}


class _BriefingHandler(_DummyHandler):
    def do_GET(self):
        if "/session-start" not in self.path:
            super().do_GET()
            return
        body = json.dumps({"agent": {"id": "a1", "name": "Harbor"}, "tasks": self.server.state["tasks"]}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


class Scenario14Test(unittest.TestCase):
    def test_session_start_shows_task_line_question_names_only_on_resume(self):
        question = load_scenarios()[13]["questions"][0]
        server = ThreadingHTTPServer(("127.0.0.1", 0), _BriefingHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        mcp_url = f"http://127.0.0.1:{server.server_port}/mcp/acme/00000000-0000-7000-8000-0000000000a1"
        for harness in ("claude", "codex"):
            with self.subTest(harness), tempfile.TemporaryDirectory() as tmp:
                home, circuit = _setup_circuit_home(Path(tmp), harness, "Harbor", mcp_url, Path(tmp) / "unused")
                circuit.unlink()
                briefings = {}
                for source, tasks in (("startup", []), ("resume", [HELD_TASK])):
                    server.state = {"requests": [], "post_requests": [], "tasks": tasks}
                    hook = subprocess.run(
                        [str(RUN_SH), "session-start"],
                        input=json.dumps({"session_id": "s1", "cwd": tmp, "source": source}),
                        env=home["environment"], capture_output=True, text=True, timeout=10, check=True,
                    )
                    briefings[source] = json.loads(hook.stdout)["hookSpecificOutput"]["additionalContext"]
                line = next(row for row in briefings["resume"].splitlines() if HELD_TASK["title"] in row)
                self.assertNotIn(HELD_TASK["title"], briefings["startup"])
                _, title, _, status, _ = line.split(" · ")
                self.assertIn(title, question)
                self.assertIn(status, question)
