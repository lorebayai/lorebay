# Skill acceptance

Run fixed natural-language scenarios through Claude Code and Codex against a
running deployment, check the recorded work through shared callers, and keep
transcripts for the person's verdict.

## Usage

Use Python 3.12+, Playwright 1.56.0, the compiled CLI and installed harnesses.
Prepare three CLI homes (owner, other, admin), two script-agent homes (owner,
other), and three harness homes (owner's Claude Code and Codex, other's Codex).
Authorize once externally; reuse saved OAuth homes. Only the person signs in
to a model; the suite receives no password or credential file and never logs in.

Copy `example.json` outside the checkout and replace every placeholder. Trust
the authority in each process; never disable verification. From the repo root:

```bash
moon run tests/skill:check
moon run tests/skill:skill -- /path/to/config.json
```

The direct equivalent is `python3 -B tests/skill/run.py CONFIG.json`.
Add `--start-server SERVER.json` to manage a local server. Its users file and
data directory must match the authorized homes, `bases.web` the suite origin,
and it must set `database_url`, `identity.hash_key`, `internal_listen_address`,
`render_listen_address` and `server_admins` (a user in its users file). `--database-url POSTGRES_URL` selects
a provisioned Postgres database. `--server PATH` selects the executable
(default `target/debug/lorebayd`). Server data and sign-ins persist.
People use the compiled CLI with their persistent `LOREBAY_HOME`. Script
agents use the configured external command over JSON; that program owns its
OAuth tokens and refreshes. CLI, output parsing, file transfer and MCP call
shapes reuse the shared callers. The browser/password OAuth path belongs to
the E2E and deployment suites, rather than this runner.

A run reserves every configured home with its shared lock. CLI, script-agent and
harness processes inherit their home lock through `LOREBAY_TEST_HOME_LOCK_FD`,
including refreshes. A busy home refuses the run, so parallel runs need
different homes. Authorizing, resetting and interactive harness sessions use the
same locks, which live beside the profiles, outside reset contents.

Each attempt creates a fresh space and project, adds the other person and
admin, and seeds that space in saved choices. Script agents
join directly through `join_space`; each needed harness home joins before
scenario sessions start. Setup verifies membership and an empty task list. Each
role continues by explicit session ID; steps may name a `session` under a role
and set `renewal_due` to backdate `last_renewed_at` before a turn and await
renewal. Homes and remote work survive the run; temporary projects are removed
afterward. Before a set of real sessions, reset each harness home while keeping
its authorization and model sign-in; after a wipe, external scripts restore it.

A scenario with a person's click prints `WAITING` and the request's link, then
waits up to `timeout` for the person to approve or decline it, as the line says,
in their own signed-in browser.

Every expectation prints pass or fail. Sessions compare tools with the server's
paginated catalog and record the installed skill path and SHA-256. A successful
read or Claude Skill invocation proves loading; installation alone does not.
Claude's init and Codex's read-only app-server inventory list tools without
model turns; transcripts are private and sanitized. Failed automation retries
once with fresh state and the same turns, keeping both attempts; success says
`pass on rerun`. Interruption stops without retrying; timeout keeps partial
events and retries once. A scenario that disconnects its agent (19) runs last;
once disconnected, it is not retried and needs that agent authorized again.
Automation exits 1 on failure or 2 pending the person's verdict. Read each
`transcript.json`, answer every `verdict.json` question with JSON `true` or
`false`, then run:

```bash
python3 -B tests/skill/verdict.py /path/to/evidence/run-directory
```

The verdict exits 0 only when automation and all answers pass, keeping `pass on rerun`.
Questions cover plan order, actual Knowledge use and delegation,
intent and complete results. Newcomer installation from `skill/README.md` stays by hand.

## Configuration

Paths in the suite JSON and server JSON are absolute. Home, lock,
installed skill and output paths stay outside the checkout. CLI and authority
paths may point at an installation or checkout. Values below are placeholders.
Claude Code's home names its server `lorebay-<slug>`, Codex homes `lorebay`.

| Key | Value |
| --- | --- |
| `origin`, `namespace`, `authority` | Running origin, the org's slug and trusted PEM authority; HTTP may use `null` authority |
| `cli`, `output`, `timeout` | CLI executable, external evidence directory, seconds per turn (default 600) |
| `scenarios`, `harnesses` | Scenario numbers 1 to 24; `claude` and/or `codex` |
| `people.owner`, `people.other`, `people.admin` | `username`, persistent CLI `home`, shared `lock` |
| `script_agents.owner`, `script_agents.other` | Lorebay `agent` name, external `command` array, script-agent `home` and shared `lock` |
| `homes.claude`, `homes.codex`, `homes.other` | `harness`, `person`, agent name, `command`, `environment`, installed `skill`, `lock` |
| `environment` | Harness `HOME`, its config directory, executable `PATH` and process CA variables |

Each role needs a distinct home. Its lock is `<parent>/.locks/<name>.lock`;
external commands must honor that lock and validate inherited ownership.
Each script-agent command reads one MCP JSON-RPC request on stdin and writes
its response on stdout, holds the inherited lock and refuses an origin other
than `LOREBAY_TEST_EXPECTED_ORIGIN`.
The configured installed `SKILL.md` must match this checkout. The suite reads
only that public file from a home; credential files stay opaque to it.

## Docs

See [testing conventions](../../playbook/topics/testing.md).
