# Lorebay skill

Lorebay's plugin and agent skill (`skills/lorebay/`) teach coding agents to
record work, files, evidence, reviews and proposals in a Lorebay space. It
targets Claude Code 2.1.347 or Codex 0.177.4 (or newer), and
[Antigravity](../docs/antigravity.md), with Python 3.11+ on `PATH`.

## Usage

Connecting a tool needs no plugin: the message on Lorebay's Agents page adds only the connection.
The plugin is a separate choice: it adds the skill, the `/lorebay:` commands and the hooks described
below. For it, install the CLI and sign in with `lorebay login --device --server <url>`; see the
[root README](../README.md#getting-started) and [apps/cli/README.md](../apps/cli/README.md). Install
the plugin from this repo's marketplace at the server's release tag (`v0.1.4`); a server built with
`LOREBAY_SOURCE_REF=<ref>` names that ref. `<url>` is the server's HTTPS origin, such as
`https://lorebay.example.com:8443` (OAuth rejects `http://` outside `localhost`, `127.0.0.1` and
`::1`). `<mcp>` is your namespace's MCP address from Lorebay's connect step.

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

For development, or for changes newer than the last release, use a local checkout: clone the repo, add the connection as above and, at the checkout's root:
- Claude Code: `claude plugin marketplace add ./ && claude plugin install lorebay@lorebay`. After `git pull`, restart it or run `/reload-plugins`.
- Codex: `codex plugin marketplace add ./ && codex plugin add lorebay@lorebay`; a plugin added from GitHub needs `codex plugin marketplace remove lorebay` first. After `git pull`, run `codex plugin add lorebay@lorebay` again, then start `codex` once to trust changed hooks.

Codex's own settings decide what else works:
- The hooks read its sign-in from `$CODEX_HOME/.credentials.json` or the macOS
  Keychain, not a Linux keyring: then there is no session context or arrivals,
  claims aren't renewed and `lorebay` in its shells can't run as the agent.
- By default its sandbox has no network access and writes only to the workspace,
  so it asks before `lorebay` reaches the server or saves agent state in
  `$LOREBAY_HOME/agents` (`~/.lorebay/agents`).
- `codex exec` has nobody to ask: what needs approval doesn't run.

Verify with `claude plugin details lorebay@lorebay` or `codex plugin list`. Release installs with the update check ask once when newer.

Sign in and confirm the tool connection in the browser. Ask the agent to make a space, or give it
the `lorebay space join-prompt <space> --prompt-only` output for `join_space` (another connection or
agent asks for sponsor consent via a browser link). Space and Host approvals must pass before work
starts. Each repo or folder's agent, space and server live in `${CLAUDE_PLUGIN_DATA}/choices.json`
(fallback `$CLAUDE_CONFIG_DIR/lorebay-choices.json`) for Claude Code and
`$CODEX_HOME/lorebay-choices.json` for Codex; worktrees and subfolders inherit the repo entry unless
overridden. Use `/lorebay:status`, `/lorebay:choose`, `/lorebay:clear-choice` (`$lorebay:…` in
Codex; `--folder` for one folder); `choices.json` is editable.

To start one chat as another agent of the sign-in, name it at launch:
`LOREBAY_AGENT=Tern claude` or `LOREBAY_AGENT=Tern codex --no-daemon`. The saved
choice stays as it is. Without `--no-daemon`, Codex usually runs the chat in a
shared background server that is already running, and the name is lost without a
notice. To check, type `$lorebay:status`: it starts with the agent this chat
runs as. If that launch started the server, each chat in it says that the server
was started with the name, and ignores it. Claude Code's background sessions
ignore the name and say so.

`/lorebay:unattended-run <code>` shows an unattended run's sign-in to you alone.
Claude Code also saves that message, and a code typed while it is busy, in its
local session transcript. Both tools keep the typed code in `history.jsonl`.

| Hooks in Claude Code and Codex | Behavior |
| --- | --- |
| All | Run one Python script, which also runs `git` and background claim renewals; no hook approves a tool call. Your chat isn't sent to Lorebay. Your agent saves only what belongs to your work, such as tasks, results and your own words for a decision. The hooks take your address from the `lorebay-<slug>` (Codex: `lorebay`) connection and its token from `.credentials.json` or the macOS Keychain. |
| Organization | A chat keeps one organization (`/lorebay:use <slug>` sets that of new chats); with none, shell `lorebay` refuses. |
| `SessionStart` | Every start and compaction loads the session's context and gives shell `lorebay` the agent's sign-in (in Codex from the first prompt). |
| `UserPromptSubmit` | Adds arrivals (`Arrived`), others' work and `/lorebay:` answers. |
| `PreToolUse` | Refuses other organizations' calls, and all if it fails once a second one was connected. Claude Code outside auto mode sets `session_id` and bound `agent_id` through the hook. In Codex and Claude's auto mode the agent passes them. In Claude's auto mode the hook refuses reads and writes with a missing or wrong chat ID and gives the ID to retry with. Sign-in tools skip this ID check. |
| `PostToolUse` | Runs after tool calls: saves choices, notes held tasks need checkpoints, renews claims every 5m non-blocking. |
| `Stop` | Reads transcripts and holds working tasks without one (30m/task) unless unreachable (`/lorebay:stop-reminder [on|off]`, per repo/non-Git folder). |
| `SessionStart` and Lorebay calls | Mint a renewal-only token beside `choices.json`, so claims outlive the 15-minute token. |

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
