import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

from test_harness import _deployment, _run, HomeLock


SCENARIO = {
    "number": 1, "harnesses": ["claude"], "starting_state": [], "questions": ["Did it work?"],
    "steps": [{"turn": "Create a task", "expect": [
        {"label": "task exists", "query": {"cli": ["task", "list"]}, "op": "count", "value": 1},
    ]}],
}


@contextlib.contextmanager
def _preflight_deployment(root):
    with _deployment(root, "claude", "codex") as (config, _callers):
        config.update(origin=config["mcp"].split("/mcp/")[0], authority=None, cli=str(root / "cli.py"),
                      scenarios=[1], harnesses=["claude", "codex"], output=str(root / "output"))
        config.pop("mcp")
        scenario = SCENARIO | {"harnesses": ["claude", "codex"]}
        for section in ("people", "script_agents", "homes"):
            for name, profile in config[section].items():
                home = root / (section + "-" + name)
                home.mkdir()
                profile["lock"] = str(root / (section + "-" + name + ".lock"))
                if section != "homes":
                    profile["home"] = str(home)
        config["script_agents"]["owner"]["command"] = [sys.executable, "-c",
            'print(\'{"result":{"tools":[{"name":"start_task"}]}}\')']
        with mock.patch.object(_run, "load_scenarios", return_value=[scenario]):
            yield config


class RunnerTest(unittest.TestCase):
    def test_attempt_archives_after_pass_failure_and_error(self):
        for outcome in ("pass", "failure", "error"):
            with self.subTest(outcome), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                flags = ["--fail-turns"] if outcome == "error" else []
                scenario = json.loads(json.dumps(SCENARIO))
                if outcome == "failure":
                    scenario["steps"][0]["expect"][0]["value"] = 0
                with _deployment(root, "claude", flags=flags) as (config, callers):
                    runtime, evidence = root / "runtime", root / "evidence"
                    runtime.mkdir()
                    evidence.mkdir()
                    with contextlib.redirect_stdout(io.StringIO()):
                        result = _run.attempt(config, scenario, "claude", runtime, evidence, callers)
                self.assertEqual(result["passed"], outcome == "pass", result)
                commands = [json.loads(line) for line in (root / "commands.jsonl").read_text().splitlines()]
                self.assertEqual(commands[-2][:4], ["space", "archive", "sp", "--yes"])
                self.assertEqual(commands[-1][:6], ["space", "archive", "sp", "--yes", "--confirmation", "tok-1"])
                self.assertEqual(json.loads((evidence / "transcript.json").read_text())["passed"], result["passed"])

    def test_model_sign_out_and_usage_limit_stop_without_retry(self):
        cases = (("claude", []), ("claude", ["--terminal-failure"]), ("codex", ["--terminal-failure"]))
        for harness, flags in cases:
            for reason in ("authentication failed", "You've hit your usage limit"):
                with self.subTest(harness=harness, flags=flags, reason=reason), tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    errors = [*flags, "--model-error=" + reason, "--model-error-on=Stop with model error"]
                    with _deployment(root, harness, flags=errors) as (config, callers):
                        config.update(output=str(root / "output"), scenarios=[1, 2], harnesses=[harness])
                        scenario = SCENARIO | {"harnesses": [harness]}
                        stopped = scenario | {"number": 2, "steps": [{"turn": "Stop with model error"}]}
                        with mock.patch.object(_run, "load_scenarios", return_value=[scenario, stopped]), \
                                contextlib.redirect_stdout(io.StringIO()):
                            with self.assertRaisesRegex(RuntimeError, "home .*model sign-in or usage"):
                                _run.execute(config, callers)
                    turns = [json.loads(line)["turn"] for line in (root / "log.jsonl").read_text().splitlines()]
                    self.assertEqual(sum(turn.startswith("Call Lorebay join_space") for turn in turns), 2)
                    self.assertEqual(len(list((root / "output").glob("run-*/*/transcript.json"))), 2)
                    report_path = next((root / "output").glob("run-*/results.json"))
                    report = json.loads(report_path.read_text())
                    self.assertIn("model sign-in or usage", report["error"])
                    self.assertEqual([(row["id"], row["automation"]) for row in report["scenarios"]],
                                     [(f"01-{harness}", "pass")])
                    verdict_path = report_path.with_name("verdict.json")
                    verdict = json.loads(verdict_path.read_text())
                    verdict["scenarios"][0]["answers"] = [True]
                    verdict_path.write_text(json.dumps(verdict))
                    with mock.patch.object(_run, "load_scenarios", return_value=[scenario, stopped]), \
                            contextlib.redirect_stdout(io.StringIO()):
                        self.assertEqual(_run.verdict(report_path.parent), 1)

    def test_recovered_model_errors_continue_run(self):
        for harness in ("claude", "codex"):
            with self.subTest(harness=harness), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                with _deployment(root, harness, flags=["--recovered-error"]) as (config, callers):
                    config.update(output=str(root / "output"), scenarios=[1, 2], harnesses=[harness])
                    scenarios = [SCENARIO | {"number": number, "harnesses": [harness]} for number in (1, 2)]
                    with mock.patch.object(_run, "load_scenarios", return_value=scenarios), \
                            contextlib.redirect_stdout(io.StringIO()):
                        self.assertEqual(_run.execute(config, callers), 2)
                report = json.loads(next((root / "output").glob("run-*/results.json")).read_text())
                self.assertEqual([(row["id"], row["automation"]) for row in report["scenarios"]],
                                 [(f"01-{harness}", "pass"), (f"02-{harness}", "pass")])

    def test_preflight_names_failures_and_runs_no_scenario(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with _preflight_deployment(root) as config:
                config["script_agents"]["owner"]["command"][-1] = 'print(\'{"result":{"tools":[]}}\')'
                Path(config["people"]["other"]["home"], "signed-out").touch()
                skill = root / "SKILL.md"
                skill.write_text("Old skill")
                config["homes"]["claude"]["skill"] = str(skill)
                config["homes"]["codex"]["command"].append("--model-error=authentication failed")
                output = io.StringIO()
                with mock.patch.object(_run, "execute", side_effect=AssertionError("Scenario must not run")), \
                        contextlib.redirect_stdout(output):
                    self.assertEqual(_run.run(config), 1)
                for text in ("CLI person other", "Sign-in expired", "Script agent owner", "No Lorebay tools",
                             "Harness claude", "Installed SKILL.md differs", "Harness codex", "model sign-in or usage"):
                    self.assertIn(text, output.getvalue())
                commands = [json.loads(line) for line in (root / "commands.jsonl").read_text().splitlines()]
                self.assertFalse(any(row[:2] == ["space", "create"] for row in commands))

    def test_preflight_only_accepts_healthy_homes_without_running_scenario(self):
        with tempfile.TemporaryDirectory() as tmp, _preflight_deployment(Path(tmp)) as config:
            (Path(tmp) / "agent-pages.json").write_text(json.dumps([
                [{"name": "Unrelated", "state": "connected", "connection": "connected"}],
                [{"name": "A", "state": "connected", "connection": "connected"}],
                [{"name": "C", "state": "connected", "connection": "connected"}],
            ]))
            with mock.patch.object(_run, "execute", side_effect=AssertionError("Scenario must not run")):
                self.assertEqual(_run.run(config, preflight_only=True), 0)

    def test_preflight_refuses_agent_waiting_for_ok(self):
        with tempfile.TemporaryDirectory() as tmp, _preflight_deployment(Path(tmp)) as config:
            (Path(tmp) / "agent-rows.json").write_text(json.dumps([
                {"name": "A", "state": "connected", "connection": "waiting_for_ok"},
                {"name": "C", "state": "connected", "connection": "connected"},
            ]))
            output = io.StringIO()
            with mock.patch.object(_run, "execute", side_effect=AssertionError("Scenario must not run")), \
                    contextlib.redirect_stdout(output):
                self.assertEqual(_run.run(config), 1)
            self.assertIn("waits for OK", output.getvalue())

    def test_busy_home_refusal_names_home(self):
        with tempfile.TemporaryDirectory() as tmp, _preflight_deployment(Path(tmp)) as config:
            Path(config["people"]["other"]["home"], "signed-out").touch()
            output = io.StringIO()
            with HomeLock(config["homes"]["claude"]["lock"]), \
                    HomeLock(config["script_agents"]["owner"]["lock"]), \
                    mock.patch.object(_run, "execute", side_effect=AssertionError("Scenario must not run")), \
                    contextlib.redirect_stdout(output):
                self.assertEqual(_run.run(config), 1)
            for text in ("homes-claude", "script_agents-owner", "close the session",
                         "CLI person other", "Sign-in expired"):
                self.assertIn(text, output.getvalue())
