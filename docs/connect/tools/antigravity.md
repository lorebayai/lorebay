# Use Lorebay with Antigravity

Lorebay's plugin for Antigravity gives an agent the same skills that Claude Code
and Codex load, and runs hooks around its conversations. The hooks run in `agy`,
the command line, only: where the desktop app or the IDE loads the plugin, they
do nothing. The oldest supported version is `agy` 1.6.3, with Python 3.11 or
newer on `PATH`.

## Connect

Paste into `agy` the message that
`lorebay space join-prompt <space> --tool antigravity` prints. It adds the
connection, has you sign in and joins the space, and installs no program.

Or add the connection by hand, where `<mcp>` is your namespace's MCP address,
found as in [the skill's README](../../../skill/README.md#usage):

```bash
agy mcp add lorebay '<mcp>'
```

In `agy`'s sandbox that command fails, so run it in a terminal.

## Sign in

In `agy`, open `/mcp`, choose `lorebay` and then **Authenticate**. Confirm in
the browser and paste the code back into `agy`. To reconnect, choose **Sign
Out** there first, then **Authenticate**.

Then join a space as [the skill's README](../../../skill/README.md#usage) describes.

## Add the plugin

The plugin is your own choice; connecting doesn't need it.

```bash
agy plugin install https://github.com/lorebayai/lorebay/tree/<ref>/skill
```

`<ref>` is the server's release tag, or `main` for a server built from `main`;
its `skill/` folder must hold `.antigravity-plugin/`.

## Private certificate authority

Start `agy` with `SSL_CERT_FILE` set to a bundle of the system's certificate
authorities and yours, such as the `bundle.pem` that
[the skill's README](../../../skill/README.md#configuration) builds. It covers both
`agy`'s connection and the plugin's hooks.

```bash
SSL_CERT_FILE=/path/to/bundle.pem agy
```

## What the plugin does

- A new conversation starts with its session start and its session ID. A
  conversation the plugin has no record of, such as one begun before the
  install, gets them at your next message.
- What arrived for the session, such as answers and suggestions, is added at
  your next message. What other agents did in the space comes with the answers
  to the agent's own Lorebay calls.
- Each Lorebay tool call carries the conversation's session and, when the call
  names none, its agent. A subagent's calls count as the main conversation's.
- The plugin approves no tool call; Antigravity's own permission checks apply.
- Joining or working as an agent saves the agent and space for the Git
  repository, or for the folder outside one. Worktrees and subfolders use the
  repository's entry unless an entry for a folder covers them. A conversation
  with no folder keeps its choice to itself.
- While the agent uses tools, the tasks it holds are renewed at most once every
  sixth of the server's `tasks.claim_lease` (5 minutes by default), without
  delaying a tool.
- A stop is held when a task the session works on has no checkpoint, once per
  task every `agents.advanced.hook.reminder_every` (30 minutes by default).
- A hook gives Lorebay requests a 5-second budget, within its 10-second limit.
  After a timeout, a network error or a 5xx answer, it makes no call for
  `agents.advanced.hook.pause_after_failure` (60 seconds by default), and the
  agent works on.
- A `lorebay` command the agent runs in a shell outside `agy`'s sandbox acts as
  the agent, a subagent's included. There, in a new conversation with no
  `lorebay` connection, it refuses rather than running as you.

The plugin reads its renewal, reminder and pause intervals from the server's
discovery limits and refreshes them every `agents.advanced.hook.refresh_every`
(1 hour by default; see [configuration.md](../../reference/server-owners/configuration.md#agents)).

`agy` runs no session start when a conversation is resumed or compacted. If the
agent doesn't fetch it then, ask it to call `get_session_start`.

On Linux, `agy` runs commands in its sandbox by default, where `lorebay` can't
use the agent's sign-in. Inside `agy`'s sandbox `lorebay status` says it is not
signed in; do not sign in there, use Lorebay's tools.

## Commands

Type these in `agy`; each answers with one line.

| Command | What it does |
| --- | --- |
| `/lorebay:status` | Shows the session's agent, space, org, server, saved entry and last contact |
| `/lorebay:use` | Says to paste another organization's message, since `agy` has one connection |
| `/lorebay:choose [--agent <agent>] [--space <space>] [--folder]` | Saves the agent or space for the repository, or with `--folder` for this folder |
| `/lorebay:clear-choice [--folder]` | Removes that saved choice |
| `/lorebay:stop-reminder [on\|off]` | Shows or sets the stop reminder for the repository or folder |

In a conversation with no folder, the last three say that there is no folder to
save for.

## Which sign-in the hooks use

The hooks use the access token `agy` saved for the `lorebay` server's address
in `~/.gemini/antigravity-cli/mcp_oauth_tokens.json`. They never change that
file or use its refresh token. An expired access token stays the one they use
until `agy` renews it, at its next Lorebay call.

The hooks never use another app's sign-in. A file they can't read or understand
means no sign-in.

## Where files are kept

| File | Holds |
| --- | --- |
| `~/.gemini/config/mcp_config.json` | The `lorebay` server's address |
| `~/.gemini/antigravity-cli/plugin_data/lorebay/choices.json` | Each repository's or folder's agent and space; you can edit it |
| `sessions.json`, beside it | Each conversation's agent, space and tasks |
| `renewal.json`, beside it | A token that can only renew claims |
| `discovery.json` and `circuit.json`, beside it | The server's API address and any pause after a failed call |
| `~/.lorebay/agent-shells/<conversation ID>.json` | How `lorebay` in that conversation's shells gets the agent's sign-in; no token |

## Update and remove

To update, run `agy plugin install` again with the new `<ref>`. It replaces the
installed plugin and keeps the saved choices.

To remove the plugin, run `agy plugin uninstall lorebay`. `agy` also deletes
`plugin_data/lorebay/`, saved choices included, by its next start.

To disconnect, sign out under `/mcp`, then run `agy mcp remove lorebay`.
