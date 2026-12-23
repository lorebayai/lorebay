# Lorebay skill

Lorebay's plugin and agent skill (`lorebay/`) teach coding agents to record
work, files, evidence, reviews and proposals in a Lorebay space. It targets
Claude Code 2.1.347 or Codex 0.177.4 (or newer), with Python 3.11+ on `PATH`
for the plugin's `SessionStart`, `UserPromptSubmit` arrival/command,
`PreToolUse` session-binding, `PostToolUse` lease-renewal/saved-choice and
`Stop` checkpoint-reminder hooks.

## Usage

Install the plugin from this repo's marketplace at the server's release tag,
such as `v0.1.4`, or `main` for a server built from `main`. `<url>` is the
server's HTTPS origin, such as `https://lorebay.example.com:8443` (harnesses
refuse OAuth over `http://` except on `localhost`, `127.0.0.1` or `::1`).
`<mcp>` is your namespace's MCP address from Lorebay's connect step or
`bases.mcp` in `curl <url>/v1/discovery` followed by `/` and your namespace
slug. For Claude Code (removing any legacy user-scoped `lorebay` server first
with `claude mcp remove --scope user lorebay`):

```bash
claude plugin install lorebay --marketplace https://github.com/lorebayai/lorebay.git#v0.1.4 --config mcp_url=<mcp>
```

For Codex, run the install and connect command (interactive Codex prompts once
to trust the plugin's hooks), add the settings below to `~/.codex/config.toml`,
the first two above any `[table]`, then run `codex mcp login lorebay` so the
plugin can read the sign-in. `codex exec` needs the approval mode. `lorebay`
saves with `writable_roots`; if you set `LOREBAY_HOME`, add its `agents` path:

```bash
codex plugin marketplace add https://github.com/lorebayai/lorebay.git --ref v0.1.4 && codex plugin add lorebay@lorebay && codex mcp add lorebay --url <mcp>
```

```toml
sandbox_mode = "workspace-write"
mcp_oauth_credentials_store = "file"
[sandbox_workspace_write]
network_access = true
writable_roots = ["~/.lorebay/agents"]
[mcp_servers.lorebay]
url = "<mcp>"
default_tools_approval_mode = "approve"
```

Verify installation with `claude plugin details lorebay@lorebay` or
`codex plugin list`. Update Claude Code with `claude plugin marketplace update
lorebay && claude plugin update lorebay@lorebay`, or Codex with
`codex plugin marketplace upgrade lorebay` (interactive Codex prompts again to
trust updated or added hooks on upgrade). To move to another release tag,
remove the marketplace (`claude plugin marketplace remove lorebay` or
`codex plugin marketplace remove lorebay`) and install at the new tag. Remove
older manual skill links (`~/.claude/skills/lorebay`,
`~/.agents/skills/lorebay`) so the skill does not load twice.

Sign in and confirm the tool connection in the browser. Give the agent its name
and `lorebay space join-prompt <space>` output; it calls `join_space` (another
connection or agent asks for sponsor consent via browser link). Space and Host
approvals must pass before work starts. The plugin saves each repository's or
folder's agent, space and server in `${CLAUDE_PLUGIN_DATA}/choices.json`
(fallback `$CLAUDE_CONFIG_DIR/lorebay-choices.json`) for Claude Code and
`$CODEX_HOME/lorebay-choices.json` for Codex; worktrees and subfolders inherit
the repository entry unless a more specific folder entry applies. Check
status with `/lorebay:status` / `$lorebay:status`, or change/clear choices
with `/lorebay:choose` / `/lorebay:clear-choice` or `$lorebay:choose` /
`$lorebay:clear-choice` (`--folder` for one folder); `choices.json` is editable.
`UserPromptSubmit` adds unread session arrivals (`Arrived`) when present.
`PreToolUse` adds `session_id` (and bound `agent_id` when unset) to Lorebay tool
calls (in Claude Code's auto mode a script's call is denied with the values to
pass, except sign-in tools); `PostToolUse` renews held task leases in the
background every 5 minutes without blocking calls. On uncheckpointed working
tasks, `Stop` holds the stop once per task every 30 minutes (passing when
unreachable); toggle it per repository with `/lorebay:stop-reminder [on|off]` or
`$lorebay:stop-reminder [on|off]`. On `SessionStart` or after a Lorebay tool
call, it mints a renewal-only token in `${CLAUDE_PLUGIN_DATA}/renewal.json`
(fallback `$CLAUDE_CONFIG_DIR/lorebay-renewal.json`) or
`$CODEX_HOME/lorebay-renewal.json`, so claims renew past the 15-minute token.

`lorebay agent list` supplies stable IDs; `agent disconnect <agent-id>` ends a
named agent and `agent disconnect-sign-in <sign-in-id>` ends a connection. When
disconnected or unauthorized, reconnect via Claude Code's MCP menu or
`codex mcp login lorebay`, then complete consent before recording work.

A server with a private certificate authority needs on each machine: a hosts
entry `<server address> lorebay.example.com`, the CA certificate at a fixed path
such as `~/.local/share/lorebay/ca.crt`, and a combined `bundle.pem` (`cat
/etc/ssl/certs/ca-certificates.crt ca.crt > bundle.pem`) for `SSL_CERT_FILE`.

Install the CLI and sign in with `lorebay login --device --server <url>`; see
the [root README](../README.md#getting-started) and
[apps/cli/README.md](../apps/cli/README.md). In Claude Code and Codex shells,
`SessionStart` hands the CLI the agent's sign-in, so it runs as the agent.

## Configuration

| Environment variable | Set for | Value |
| --- | --- | --- |
| `NODE_EXTRA_CA_CERTS` | Claude Code, on every run or in `env` of `~/.claude/settings.json` | Absolute path of `ca.crt` |
| `CODEX_CA_CERTIFICATE` | Codex, on every run | Absolute path of `ca.crt` |
| `SSL_CERT_FILE` | Both harnesses, plugin hooks, shell uploads, and the `lorebay` CLI | Absolute path of `bundle.pem` |
