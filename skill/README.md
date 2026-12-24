# Lorebay skill

Lorebay's plugin and agent skill (`lorebay/`) teach coding agents to record
work, files, evidence, reviews and proposals in a Lorebay space. It targets
Claude Code 2.1.347 or Codex 0.177.4 (or newer), and
[Antigravity](../docs/antigravity.md), with Python 3.11+ on `PATH`.

## Usage

Install the CLI and sign in with `lorebay login --device --server <url>`; see
the [root README](../README.md#getting-started) and
[apps/cli/README.md](../apps/cli/README.md). Install the plugin from this
repo's marketplace at the server's release tag (`v0.1.4`) or `main`; a server
built with `LOREBAY_SOURCE_REF=<ref>` names that ref. `<url>` is the server's
HTTPS origin, such as `https://lorebay.example.com:8443` (OAuth rejects
`http://` outside `localhost`, `127.0.0.1` and `::1`). `<mcp>` is your
namespace's MCP address from Lorebay's connect step, or `bases.mcp` in
`curl <url>/v1/discovery` plus `/` and your namespace slug.

With a private CA, set up each machine before the commands below: add `<server
address> lorebay.example.com` to hosts, keep `ca.crt` at a fixed path (e.g.
`~/.local/share/lorebay/ca.crt`), build `bundle.pem` (`cat
/etc/ssl/certs/ca-certificates.crt ca.crt > bundle.pem`), and set the
[Configuration](#configuration) variables. With `inherit = "core"` and a
private CA in Codex, set `SSL_CERT_FILE` in `shell_environment_policy.set`.

For Claude Code (removing any legacy user-scoped `lorebay` server first with
`claude mcp remove --scope user lorebay`), add `lorebay-<slug>` and the plugin:

```bash
claude mcp add --transport http --scope user lorebay-<slug> <mcp> && claude plugin install lorebay --marketplace https://github.com/lorebayai/lorebay.git#v0.1.4
```

The plugin holds no address: its hooks use that connection, or Codex's
`lorebay`. With two organizations connected they pause and `lorebay` in an
agent's shell refuses. A connection made through the plugin's own address is
connected once more after the update.

For Codex, set the keys below in `~/.codex/config.toml` (top-level keys above
any `[table]`; merge into an existing `[sandbox_workspace_write]` rather than
repeating it) so the plugin reads the sign-in and `writable_roots` lets
`lorebay` save agent state (add `$LOREBAY_HOME/agents` if set). Next run the
command (`codex mcp add` writes `[mcp_servers.lorebay]` and signs in, so no
second sign-in is needed), add only `default_tools_approval_mode = "approve"`
to that table for `codex exec`, and start `codex` once to trust the hooks
(`codex exec` never asks; repeat after an upgrade):

```toml
sandbox_mode = "workspace-write"
mcp_oauth_credentials_store = "file"
[sandbox_workspace_write]
network_access = true
writable_roots = ["~/.lorebay/agents"]
```

```bash
codex plugin marketplace add https://github.com/lorebayai/lorebay.git --ref v0.1.4 && codex plugin add lorebay@lorebay && codex mcp add lorebay --url <mcp>
```

Verify with `claude plugin details lorebay@lorebay` or `codex plugin list`.
Update with `claude plugin marketplace update lorebay && claude plugin update
lorebay@lorebay` or `codex plugin marketplace upgrade lorebay`. To switch tags,
remove the marketplace (`claude plugin marketplace remove lorebay` or `codex
plugin marketplace remove lorebay`) and reinstall. Remove old manual links
(`~/.claude/skills/lorebay`, `~/.agents/skills/lorebay`) so it loads once.

Sign in and confirm the tool connection in the browser. Give the agent the
`lorebay space join-prompt <space> --prompt-only` output; it calls `join_space`
(another connection or agent asks for sponsor consent via browser link). Space and Host
approvals must pass before work starts. Each repo or folder's agent, space and
server live in `${CLAUDE_PLUGIN_DATA}/choices.json` (fallback
`$CLAUDE_CONFIG_DIR/lorebay-choices.json`) for Claude Code and
`$CODEX_HOME/lorebay-choices.json` for Codex; worktrees and subfolders inherit
the repo entry unless overridden. Use `/lorebay:status`, `/lorebay:choose`,
`/lorebay:clear-choice` (`$lorebay:…` in Codex; `--folder` for one folder);
`choices.json` is editable. `UserPromptSubmit` adds unread session arrivals
(`Arrived`). `PreToolUse` adds `session_id` (and bound `agent_id` when unset)
to Lorebay tool calls (in Claude Code's auto mode a script's call is denied
with the values to pass, except sign-in tools); `PostToolUse` renews held task
leases every 5 minutes without blocking. `Stop` holds uncheckpointed working
tasks once per task every 30 minutes (passes if unreachable); toggle per repo
with `/lorebay:stop-reminder [on|off]` (`$lorebay:…` in Codex). `SessionStart`
and Lorebay tool calls mint a renewal-only token beside `choices.json`, so
claims renew past the 15-minute token.

`lorebay agent list` gives stable IDs; `agent disconnect <agent-id>` ends an
agent and `agent disconnect-sign-in <sign-in-id>` ends a connection. When
disconnected or unauthorized, reconnect via Claude Code's MCP menu or
`codex mcp login lorebay` and complete consent. After a new connection, the
agent calls `join_space` again and its sponsor adds the tool. In their shells,
`SessionStart` hands the CLI the agent's sign-in so it runs as the agent (in
Codex from the first prompt).

## Configuration

| Environment variable | Set for | Value |
| --- | --- | --- |
| `NODE_EXTRA_CA_CERTS` | Claude Code, on every run or in `env` of `~/.claude/settings.json` | Absolute path of `ca.crt` |
| `CODEX_CA_CERTIFICATE` | Codex, on every run | Absolute path of `ca.crt` |
| `SSL_CERT_FILE` | Both harnesses, plugin hooks, shell uploads, and the `lorebay` CLI | Absolute path of `bundle.pem` |
