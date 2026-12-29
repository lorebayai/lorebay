# Skill acceptance

Run fixed natural-language scenarios through Claude Code, Codex and Antigravity
against a deployment, check work via shared callers, and keep transcripts.

## Usage

Use Python 3.12+, Playwright 1.56.0, the compiled CLI and installed harnesses.
Prepare the homes in the configuration below, then authorize externally; only
the person signs in to a model. Never pass credentials.

Copy `example.json` outside the checkout and replace every placeholder. Trust
the authority in each process; never disable verification. From the repo root:

```bash
moon run tests/skill:check
moon run tests/skill:skill -- /path/to/config.json
```

`--preflight` checks homes; direct: `python3 -B tests/skill/run.py CONFIG.json`.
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
harness processes inherit it through `LOREBAY_TEST_HOME_LOCK_FD`, including
refreshes. A busy home refuses the run; parallel runs need different homes.
Authorization, reset and interactive sessions use the same locks beside
profiles, outside reset contents.

Before creating a space, preflight checks CLI sign-ins, script-agent tools and
selected homes: matching skill, Lorebay tools read without a model turn, one
tool-free model reply and a connected agent needing no OK. Failure exits 1 with
each home or person, reason and fix; it signs nothing in or reads credentials.

Each attempt seeds saved choices in a fresh space and project with the other
person and admin. Agents and harnesses join first; setup checks membership and
no tasks. Roles continue by session ID: `session` names it; `renewal_due`
backdates `last_renewed_at` and awaits renewal. After checks, all attempts
archive their spaces, even on failure or error, ending work and open requests.
Transcripts keep the evidence. Homes survive; projects are removed. Reset homes
before real sessions, keeping authorization and model sign-in; restore
authorization externally after a wipe.

Sessions compare the server's paginated tools and record the skill path, SHA-256
and loading: an exact-path read or Claude Skill call, never installation alone.
SKIP marks optional misses; FAIL required ones. Claude's control protocol,
Codex's app-server and Antigravity's inventories read tools without a model.
Transcripts are private and sanitized. Failures retry once with fresh state and
the same turns; success is `pass on rerun`. Interruption, model sign-out or
usage limits stop; timeouts keep partial events and retry once. Scenario 19 runs
last; after disconnect it never retries and needs reauthorization.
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
