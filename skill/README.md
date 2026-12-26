# Lorebay skill

Lorebay's plugin and agent skill (`skills/lorebay/`) teach coding agents to
record work, files, evidence, reviews and proposals in a Lorebay space. It
targets Claude Code 2.1.347 or Codex 0.177.4 (or newer), and
[Antigravity](../docs/antigravity.md), with Python 3.11+ on `PATH`.

## Usage

Connecting a tool needs no plugin: the message on Lorebay's Agents page adds only the
connection. The plugin is a separate choice: it adds the skill, the `/lorebay:` commands
and the hooks described below. For it, install the CLI and sign in with
`lorebay login --device --server <url>`; see the [root
README](../README.md#getting-started) and [apps/cli/README.md](../apps/cli/README.md).
Install the plugin from this repo's marketplace at the server's release tag (`v0.1.4`) or
`main`; a server built with `LOREBAY_SOURCE_REF=<ref>` names that ref. `<url>` is the
server's HTTPS origin, such as `https://lorebay.example.com:8443` (OAuth rejects `http://`
outside `localhost`, `127.0.0.1` and `::1`). `<mcp>` is your namespace's MCP address from
Lorebay's connect step.

With a private CA, on each machine add `<server address> lorebay.example.com` to
hosts, keep `ca.crt` at a fixed path (e.g. `~/.local/share/lorebay/ca.crt`),
build `bundle.pem` (`cat /etc/ssl/certs/ca-certificates.crt ca.crt >
bundle.pem`) and set the [Configuration](#configuration) variables.

For Claude Code (after `claude mcp remove --scope user lorebay` for a legacy server), add
`lorebay-<slug>` unless it is already connected, then the plugin:

```bash
claude mcp add --transport http --scope user lorebay-<slug> <mcp>
claude plugin install lorebay --marketplace https://github.com/lorebayai/lorebay.git#v0.1.4
```

For Codex, run the command below (`codex mcp add` writes `[mcp_servers.lorebay]` and signs
in), then start `codex` once to trust the hooks; it skips new or changed hooks until you do.

```bash
codex plugin marketplace add https://github.com/lorebayai/lorebay.git --ref v0.1.4 && codex plugin add lorebay@lorebay && codex mcp add lorebay --url <mcp>
```

Codex's own settings decide what else works:
- The hooks read its sign-in from `$CODEX_HOME/.credentials.json` or the macOS
  Keychain, not a Linux keyring: then there is no session context or arrivals,
  claims aren't renewed and `lorebay` in its shells can't run as the agent.
- By default its sandbox has no network access and writes only to the workspace,
  so it asks before `lorebay` reaches the server or saves agent state in
  `$LOREBAY_HOME/agents` (`~/.lorebay/agents`).
- `codex exec` has nobody to ask: what needs approval doesn't run.

Verify with `claude plugin details lorebay@lorebay` or `codex plugin list`. Codex updates `main` at start; Claude Code needs auto-update under `/plugin`. Plugins with this check ask once when newer. Manual: `claude plugin marketplace update lorebay && claude plugin update lorebay@lorebay`; `codex plugin marketplace upgrade lorebay`.

To upgrade an older pin without removing saved choices, send your agent: "Check my server's plugin ref via `GET /v1/namespaces/<ns>/session-start?plugin=true` (include `agent_id` and `session_id` when available, without `check=true`); stop if `plugin.ref` is absent or fails the ref rule (start `[A-Za-z0-9]`, only `[A-Za-z0-9._/-]`, no `..`, `//`, leading `refs/`, or trailing `/` or `.`). Tell me what you'll run, and wait for my yes. Move the installed marketplace in place.
For Claude Code, keep `extraKnownMarketplaces.lorebay` from `settings.json` in memory, remove that key, then run `claude plugin marketplace add https://github.com/lorebayai/lorebay.git#<ref>`.
After the add, even if it fails, read the cached ref from `plugins/known_marketplaces.json` and reread settings. If the entry is still absent, restore it with the cached ref. If it points to the same repository and ref as the cache, fill in only missing keys such as `autoUpdate`. Leave any other entry alone. Run `claude plugin update lorebay@lorebay` if the add succeeds and the cache has the requested ref.
On `Remote branch ... not found`, tell me to update Claude Code and ask again. For Codex, update `ref` under `[marketplaces.lorebay]` in `config.toml` and run `codex plugin marketplace upgrade lorebay` (restore on failure)."

Sign in and confirm the tool connection in the browser. Ask the agent to make a space, or
give it the `lorebay space join-prompt <space> --prompt-only` output for `join_space`
(another connection or agent asks for sponsor consent via a browser link). Space and Host
approvals must pass before work starts. Each repo or folder's agent, space and server live
in `${CLAUDE_PLUGIN_DATA}/choices.json` (fallback
`$CLAUDE_CONFIG_DIR/lorebay-choices.json`) for Claude Code and
`$CODEX_HOME/lorebay-choices.json` for Codex; worktrees and subfolders inherit the repo
entry unless overridden. Use `/lorebay:status`, `/lorebay:choose`, `/lorebay:clear-choice`
(`$lorebay:…` in Codex; `--folder` for one folder); `choices.json` is editable.
`/lorebay:unattended-run <code>` shows an unattended run's sign-in to you alone.
Claude Code also saves that message, and a code typed while it is busy, in its
local session transcript. Both tools keep the typed code in `history.jsonl`.

In Claude Code and Codex the plugin's hooks run one Python script, which also runs `git` and
background claim renewals; no hook approves a tool call. Your chat isn't sent to Lorebay. Your
agent saves only what belongs to your work, such as tasks, results and your own words for a
decision. The hooks take your address from the `lorebay-<slug>` (Codex: `lorebay`) connection
and its token from `.credentials.json` or the macOS Keychain. With two organizations they pause;
with two or none, shell `lorebay` refuses. `SessionStart` (start, resume, clear, compact and
fork) loads the session's context and hands the CLI in its shells the agent's sign-in to run as
the agent (in Codex from the first prompt). `UserPromptSubmit` (every prompt) adds arrivals
(`Arrived`), others' work in the space, and `/lorebay:` answers. `PreToolUse`
puts `session_id` and bound `agent_id` on Lorebay calls, except in Codex or
Claude Code's auto mode, where the skill has the agent pass them. `PostToolUse`
runs after tool calls: saves choices, notes held tasks need checkpoints, renews
claims every 5m non-blocking. `Stop` reads transcripts and holds working tasks
without one (30m/task) unless unreachable (`/lorebay:stop-reminder [on|off]`,
per repo/non-Git folder). `SessionStart` and Lorebay calls mint a renewal-only
token beside `choices.json`, so claims outlive the 15-minute token.

`lorebay agent list` gives stable IDs; `agent disconnect <agent-id>` ends an agent and
`agent disconnect-sign-in <sign-in-id>` ends a connection. When disconnected or
unauthorized, reconnect via Claude Code's MCP menu or `codex mcp login lorebay` and
complete consent. After a new connection, the agent calls `join_space` again and its
sponsor adds the tool. A connection made through the plugin's own address is connected
once more after the update.

## Configuration

| Environment variable | Set for | Value |
| --- | --- | --- |
| `NODE_EXTRA_CA_CERTS` | Claude Code, on every run or in `env` of `~/.claude/settings.json` | Absolute path of `ca.crt` |
| `CODEX_CA_CERTIFICATE` | Codex, on every run | Absolute path of `ca.crt` |
| `SSL_CERT_FILE` | Both harnesses, plugin hooks, shell uploads, and the `lorebay` CLI; with `inherit = "core"`, in Codex's `shell_environment_policy.set` too | Absolute path of `bundle.pem` |
