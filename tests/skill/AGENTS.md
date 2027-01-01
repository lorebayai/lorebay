Follow these playbook fragments:

- @../../playbook/topics/testing.md
- @README.md

## Skill suite conventions

A skill acceptance scenario verifies the shipped skill's practices through
real Claude Code, Codex and Antigravity sessions. The Python suite lives in
`tests/skill/`; its [README](README.md) describes the
configuration, evidence and person's verdict.

- Each scenario file must name its harnesses, agent roles, starting state,
  person's natural turns, expected end state and transcript questions.
  Turns must name Lorebay only when naming it is the subject of the scenario.
- One command, `moon run tests/skill:skill -- CONFIG.json`, must run the
  configured scenarios against a running origin. The external configuration
  must select people, authority and three homes: Claude Code and Codex for
  one person, and Codex for another, plus an optional Antigravity home for the
  owner. It must contain no credential values.
  People must use persistent CLI homes; script agents must use external
  commands that own their authorizations. Passwords must not enter the
  suite's environment. Runtime artifacts must stay outside the checkout.
- Each run must reserve every home with its shared lock, including CLI and
  script-agent refresh. Child processes must inherit the same lock. Parallel
  scenarios must use different homes. Authorize once and reuse until the
  sign-in ends; after a server wipe, restore it through the external scripts.
- The suite must never sign in to a model or read a credential file. People
  must sign in the homes to their models and authorize their agents before
  a run. Before creating a space, check selected homes for the installed skill,
  Lorebay tools, a tool-free model reply and connected agents needing no OK;
  also check CLI people and script agents. The read-only `--preflight` runs
  these checks alone. Starting state and checks must reuse the callers in
  `clients.py`.
- Each role's turns must continue one non-interactive harness session.
  Each session must keep a redacted transcript and record the installed
  `SKILL.md` path, checksum and evidence of loading; installation alone must
  not count as loading. Reachable work sessions require loading by default
  (Scenarios 01–24). Only Scenarios 25–27 set `"require_skill_load": false`,
  while still recording and reporting `loaded` per session. Sessions started
  unreachable and command-only sessions remain exempt. A read-only check must
  compare the harness's Lorebay tool names with the running server's paginated
  tool list.
- Checkers must read state through the compiled CLI, or the Web API only
  where the CLI exposes nothing, and print pass or fail per expectation.
  Transcript questions must cover behavior state alone cannot establish.
- A failed scenario must rerun once with fresh state and the same turns.
  Both attempts must remain as evidence. Archive each attempt's space after
  reading its checks, including failures and errors. Model sign-out or a usage
  limit stops the run without retrying. Success on the second attempt must
  say "pass on rerun", never plain "pass". An interruption must stop the run.
- A scenario that has run its step disconnecting a harness agent must not
  rerun: that attempt stands, and the agent must be authorized again first. Such
  scenarios must run after every other selected scenario.
- A scenario passes only when all automated checks pass and the person
  confirms every question. Pending human answers must never count as a pass.
- Run the whole suite at milestone acceptance and before each release. Before a
  pull request changing `skill/skills/lorebay/SKILL.md` lands, run once the
  scenarios that exercise its changed lines; a later push that leaves `SKILL.md`
  unchanged keeps that result. A pull request's run is decided by its automated
  checks; its person questions wait for the next milestone or release run. The
  suite task must set `runInCI: false`; its syntax and scenario `check` task
  must run in CI.
- Newcomer installation using only `skill/README.md` must stay by hand,
  outside this suite.
- Switching organizations in Codex must stay by hand, in one interactive chat,
  outside this suite: a resumed turn after the switch is refused by design.
- Answering a form or opening a request's page from the tool in Claude Code,
  Codex or `agy` must stay by hand, outside this suite: its non-interactive
  sessions draw no forms.
