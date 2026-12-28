# Skill acceptance

Run fixed natural-language scenarios through Claude Code, Codex and Antigravity
against a deployment, check work via shared callers, and keep transcripts.

## Usage

Use Python 3.12+, Playwright 1.56.0, the compiled CLI and installed harnesses.
Prepare three CLI homes (owner, other, admin), two script-agent homes (owner,
other), and three harness homes (owner's Claude Code and Codex, other's Codex),
plus an optional owner Antigravity home (3-home configs stay valid). Authorize
once externally; only the person signs in to a model (never pass credentials).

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

Sessions print pass or fail, compare tools with the server's paginated catalog,
and record the installed skill path and SHA-256. Reading the exact path or a
Claude Skill call proves loading; installation alone does not. SKIP reports a
missed optional load; FAIL marks a required miss. Claude's init, Codex's
read-only app-server and Antigravity's per-conversation inventories list tools
without model turns; transcripts are private and sanitized. Failed automation
retries once with fresh state and the same turns, keeping both attempts; success
says `pass on rerun`. Interruption stops without retrying; timeout keeps partial
events and retries once. Scenario 19 disconnects its agent and runs last; after
disconnect it is never retried and needs that agent authorized again.
Automation exits 1 on failure or 2 pending the person's verdict. Read each
`transcript.json`, answer every `verdict.json` question with JSON `true` or
`false`, then run:

```bash
python3 -B tests/skill/verdict.py /path/to/evidence/run-directory
```

The verdict exits 0 only when automation and all answers pass, keeping
`pass on rerun`. Questions cover plan order, Knowledge use, delegation, intent
and complete results. Newcomer setup from `skill/README.md` stays by hand.

## Configuration

Paths in the suite JSON and server JSON are absolute. Home, lock, installed
skill and output paths stay outside the checkout. CLI and authority paths may
point at an installation or checkout. Values below are placeholders. Claude
Code's home names its server `lorebay-<slug>`, Codex and Antigravity `lorebay`.

| Key | Value |
| --- | --- |
| `origin`, `namespace`, `second`, `authority` | Running origin, the org's slug, scenario 26's other org (which the Claude Code home also connects; best in a configuration and home of its own) and trusted PEM authority; HTTP may use `null` authority |
| `cli`, `output`, `timeout` | CLI, evidence directory, seconds (default 600) per turn and per `WAITING` link, which the person approves or declines in their browser |
| `scenarios`, `harnesses` | Scenario numbers 1 to 27; `claude`, `codex` and/or `antigravity` |
| `people.owner`, `people.other`, `people.admin` | `username`, persistent CLI `home`, shared `lock` |
| `script_agents.owner`, `script_agents.other` | Lorebay `agent` name, external `command` array, script-agent `home` and shared `lock` |
| `homes.claude`, `homes.codex`, `homes.other`, `homes.antigravity` | `harness`, `person`, agent name, `command`, `environment`, installed `skill`, `lock` (`antigravity` optional unless selected) |
| `environment` | Harness `HOME`, its config directory, executable `PATH` and process CA variables (`SSL_CERT_FILE` takes a CA bundle `bundle.pem`) |

Each role needs a distinct home. Its lock is `<parent>/.locks/<name>.lock`;
external commands must honor that lock and validate inherited ownership.
Each script-agent command reads one MCP JSON-RPC request on stdin and writes
its response on stdout, holds the inherited lock and refuses an origin other
than `LOREBAY_TEST_EXPECTED_ORIGIN`.
The configured installed `SKILL.md` must match this checkout. The suite reads
only that public file from a home; credential files stay opaque to it.

## Docs

See [testing conventions](../../playbook/topics/testing.md).
