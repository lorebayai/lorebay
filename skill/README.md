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
`claude mcp remove --scope user lorebay`):

```bash
claude plugin install lorebay --marketplace https://github.com/lorebayai/lorebay.git#v0.1.4 --config mcp_url=<mcp>
```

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
`choices.json` is editable.

The plugin's hooks run one Python script, which also runs `git` and background
claim renewals. No hook approves a tool call. Hooks read Lorebay's access token
where the tool keeps its sign-ins (`.credentials.json` or the macOS Keychain)
and call your server with it. `SessionStart` loads the session's context and
hands the CLI in its shells the agent's sign-in to run as the agent (in Codex
from the first prompt). `UserPromptSubmit` adds arrivals (`Arrived`) and answers
the commands above. `PreToolUse` adds `session_id` and any bound `agent_id` to
Lorebay calls, but not in Codex or in Claude Code's auto mode, where the skill
has the agent pass them (an auto-mode script's call without them is refused with
the values to pass). `PostToolUse` saves choices and renews held claims every 5
minutes without blocking. `Stop` holds a working task with no checkpoint once
every 30 minutes, unless unreachable (`/lorebay:stop-reminder [on|off]` per
repo). `SessionStart` and Lorebay calls mint a renewal-only token beside
`choices.json`, so claims outlive the 15-minute token.

`lorebay agent list` gives stable IDs; `agent disconnect <agent-id>` ends an
agent and `agent disconnect-sign-in <sign-in-id>` ends a connection. When
disconnected or unauthorized, reconnect via Claude Code's MCP menu or
`codex mcp login lorebay` and complete consent. After a new connection, the
agent calls `join_space` again and its sponsor adds the tool.

## Configuration

| Environment variable | Set for | Value |
| --- | --- | --- |
| `NODE_EXTRA_CA_CERTS` | Claude Code, on every run or in `env` of `~/.claude/settings.json` | Absolute path of `ca.crt` |
| `CODEX_CA_CERTIFICATE` | Codex, on every run | Absolute path of `ca.crt` |
| `SSL_CERT_FILE` | Both harnesses, plugin hooks, shell uploads, and the `lorebay` CLI | Absolute path of `bundle.pem` |
