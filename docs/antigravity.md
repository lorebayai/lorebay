# Use Lorebay with Antigravity

Lorebay's plugin for Antigravity gives an agent the same skill that Claude Code
and Codex load, and runs hooks around its conversations. The oldest supported
versions are `agy` 1.6.3, the Antigravity desktop app 2.43.0 and the Antigravity
IDE 2.10.0. The steps below are for `agy`, the command line, with Python 3.11 or
newer on `PATH`.

## Install

```bash
agy plugin install https://github.com/lorebayai/lorebay/tree/<ref>/skill &&
  agy mcp add lorebay <mcp>
```

`<ref>` is the server's release tag, or `main` for a server built from `main`;
its `skill/` folder must hold `.antigravity-plugin/`. `<mcp>` is your
namespace's MCP address, found as in [the skill's
README](../skill/README.md#usage).

## Sign in

In `agy`, open `/mcp`, choose `lorebay` and then **Authenticate**. Confirm in
the browser and paste the code back into `agy`. To reconnect, choose **Sign
Out** there first, then **Authenticate**.

Then join a space as [the skill's README](../skill/README.md#usage) describes.

## Private certificate authority

Start `agy` with `SSL_CERT_FILE` set to a bundle of the system's certificate
authorities and yours, such as the `bundle.pem` that
[the skill's README](../skill/README.md#usage) builds. It covers both `agy`'s
connection and the plugin's hooks.

```bash
SSL_CERT_FILE=/path/to/bundle.pem agy
```

## What the plugin does

- A new conversation starts with its session start and its session ID.
- In `agy` and the desktop app, each Lorebay tool call carries the
  conversation's session and, when the call names none, its agent. A subagent's
  calls count as the main conversation's. In the IDE the plugin leaves calls
  unchanged, and the skill has the agent pass both.
- The plugin approves no tool call; Antigravity's own permission checks apply.
- Joining or working as an agent saves the agent and space for the Git
  repository, or for the folder outside one. Worktrees and subfolders use the
  repository's entry unless an entry for a folder covers them.
- While the agent uses tools, the tasks it holds are renewed at most once every
  5 minutes, without delaying a tool.
- A hook waits for Lorebay for less than 3 seconds. After a timeout it makes no
  call for 60 seconds, and the agent works on.

`agy` runs no session start when a conversation is resumed or compacted. If the
agent doesn't fetch it then, ask it to call `get_session_start`.

In Antigravity the plugin adds no arrivals to your prompt, holds no stop, has no
commands of its own and doesn't give the `lorebay` command line the agent's
sign-in. New answers and suggestions reach the agent only when it asks Lorebay
for them, as with `list_arrivals`.

## Which sign-in the hooks use

The hooks use the access token `agy` saved for the `lorebay` server's address
in `~/.gemini/antigravity-cli/mcp_oauth_tokens.json`. They never change that
file or use its refresh token. An expired access token stays the one they use
until `agy` renews it, at its next Lorebay call.

When that file holds no sign-in for the address, the hooks look in
`~/.gemini/antigravity/` and `~/.gemini/antigravity-ide/` and use the unexpired
one that lasts longest. A file they can't read or understand means no sign-in.

## Where files are kept

| File | Holds |
| --- | --- |
| `~/.gemini/config/mcp_config.json` | The `lorebay` server's address |
| `~/.gemini/antigravity-cli/plugin_data/lorebay/choices.json` | Each repository's or folder's agent and space; you can edit it |
| `sessions.json`, beside it | Each conversation's agent, space and tasks |
| `renewal.json`, beside it | A token that can only renew claims |
| `discovery.json` and `circuit.json`, beside it | The server's API address and any pause after a timeout |

## Update and remove

To update, run `agy plugin install` again with the new `<ref>`. It replaces the
installed plugin and keeps the saved choices.

To remove, first sign out under `/mcp`, then:

```bash
agy plugin uninstall lorebay && agy mcp remove lorebay
```

The files in `plugin_data/lorebay/` stay; delete that folder to remove them.
