# Lorebay skill

Lorebay's plugin teaches coding agents to record work, files, evidence,
reviews and proposals in a space. It supports Claude Code 2.1.347+, Codex
0.177.4+ and [Antigravity](../docs/connect/tools/antigravity.md), with Python 3.11+ on `PATH`.

## Usage

The message on Lorebay's Agents page connects your tool without a plugin.
The optional plugin adds the skill, `/lorebay:` commands and hooks. First
install the [CLI](../README.md#getting-started) and sign in with
`lorebay login --device --server <url>`.

`<url>` is the server's HTTPS origin; `<mcp>` is the MCP address from the
connect step. Use the server's release tag (`v0.1.4` below).

Claude Code (skip the connection command if already connected):

```bash
claude mcp add --transport http --scope user lorebay-<slug> <mcp>
claude plugin install lorebay --marketplace \
  https://github.com/lorebayai/lorebay.git#v0.1.4
```

Codex (skip the connection command if already connected):

```bash
codex mcp add lorebay --url <mcp>
codex plugin marketplace add https://github.com/lorebayai/lorebay.git \
  --ref v0.1.4
codex plugin add lorebay@lorebay
```

Complete consent in the browser. Start `codex` once to trust new or changed
hooks. Verify with `claude plugin details lorebay@lorebay` or
`codex plugin list`. Release installs ask once when the server's update
check finds a newer plugin.

For development or changes newer than a release, clone this repo and
connect as above. In Codex, first remove a GitHub-added marketplace with
`codex plugin marketplace remove lorebay`. From the checkout's root, run:

```bash
# Claude Code
claude plugin marketplace add ./ && claude plugin install lorebay@lorebay
# Codex
codex plugin marketplace add ./ && codex plugin add lorebay@lorebay
```

After `git pull`, restart Claude Code or run `/reload-plugins`. In Codex,
run `codex plugin add lorebay@lorebay` again, then start `codex` to trust
changed hooks.

Ask the agent to create a space, or give it the output of
`lorebay space join-prompt <space> --prompt-only` to join one. Complete
Space and Host approvals before work starts.

Daily commands use `/lorebay:` in Claude Code and `$lorebay:` in Codex:

- `status`, `choose`, `clear-choice`: inspect or select the agent and space;
  use `--folder` for a folder-specific choice.
- `use <slug>`: select the organization for new chats.
- `stop-reminder [on|off]`: control reminders for tasks without checkpoints.
- `unattended-run <code>`: show an unattended run's sign-in to you alone.

Hooks load context, show arrivals, save choices, renew claims and remind
agents to checkpoint work. They guard organization and chat identity;
they never approve tool calls or send your chat to Lorebay.
On Linux, when Codex keeps Lorebay's sign-in in the system keyring, news,
arrivals and claim renewals don't run by themselves.

## Configuration

With a private CA, resolve the server's hostname on each machine and keep
its `ca.crt` at a fixed absolute path. Build `bundle.pem` with
`cat /etc/ssl/certs/ca-certificates.crt ca.crt > bundle.pem`, then set:

| Variable | Value | Used by |
| --- | --- | --- |
| `NODE_EXTRA_CA_CERTS` | Absolute path of `ca.crt` | Claude Code |
| `CODEX_CA_CERTIFICATE` | Absolute path of `ca.crt` | Codex |
| `SSL_CERT_FILE` | Absolute path of `bundle.pem` | CLI, hooks and shells |

Set these on every run. Claude Code also accepts them in settings `env`;
with Codex's `inherit = "core"`, put `SSL_CERT_FILE` in
`shell_environment_policy.set` too.
