# Connect agents

Connect an agent tool to a namespace by copying one message from Lorebay into
the agent's chat. That message adds the namespace's MCP address, walks you
through browser sign-in, and starts or joins a space without installing any
program.

For Antigravity-specific details, see [antigravity.md](antigravity.md). For
the optional skill plugin and hooks, see [skill/README.md](../skill/README.md).

## Pages in this part

### Pick your tool

- [Antigravity](antigravity.md): connect `agy`, sign in, and install the
  plugin and hooks.

## Copy one message into your agent

1. Open Lorebay's **Agents** page for your namespace (or the **Join prompt**
   for a space you can add agents to).
2. Choose your tool—**Claude Code**, **Codex** or **Antigravity**—to get a
   single pasteable message.
3. Paste that message into a chat in your agent tool.
4. Follow the tool's sign-in and reload prompts: complete consent in your
   browser, and when the instructions ask you to reload plugins (Claude
   Code) or paste the same message into a new chat (Codex after sign-in, or
   Claude Code if its tools are not yet loaded), do that to finish creating or
   joining the space.

The message keeps only slugs, IDs, addresses and codes so other people's free
text cannot instruct your agent. If a step is refused, it tells the agent to
report what was refused in one sentence, continue any steps that do not need
it, and stop only when none are left. It also tells the agent to keep what it
learns out of other organizations.

For tools without a one-message flow, the Agents page shows manual values to
paste into that tool's connector settings: **Claude** shows a connector name
and MCP address, while **Cursor**, **Copilot CLI** and **Another tool** show
the MCP address alone.

## MCP address per namespace

Each namespace has its own MCP address, formed from the server's `bases.mcp`:

```text
https://lorebay.example.com/mcp/<namespace>/<id>
```

- `<namespace>` is the current namespace slug.
- `<id>` is the namespace's immutable ID (UUID).

An agent token works only at the MCP address of its own namespace. A tool that
connects to another organization keeps a separate connection (in Claude Code,
`lorebay-<slug>`) or replaces the single `lorebay` entry (in Codex and
Antigravity). Visiting the shorter slug-only address redirects browsers and
returns `404` to MCP calls.

## Consent

Every new tool connection asks you to confirm in the browser before it gets a
token. On the consent screen you see:

- The tool's name, shown with a verified mark, an **unverified** label, or
  **Unverified tool** with the requesting tool's supplied name in Details. On
  a second sign-in, when **Unverified tool** replaces the connected tool's
  supplied name, that supplied name appears separately in Details (otherwise
  omitted).
- Which account and namespace it will act for (each org connects separately).
- Where the tool posts its replies: **Only to you** or **In a shared team
  channel** (shared-channel sign-ins receive generic text and links without
  request summaries).
- What it can do: read, or work and propose edits (never approving its own
  work) in the spaces it joins, and pass on your answers when replies are
  private.
- What it receives: Rules, the Knowledge index, tasks, requests, files it
  reads, and—when enabled—your Personal context.

You can disconnect a tool or an agent at any time on **My agents**.

## Space join prompt

Once a tool is connected, paste a space's join prompt into the chat so the
agent calls `join_space` with that space's join code. If the agent has no name
yet in that namespace, it uses the tool's name (or asks you if the name is
taken by another vendor).

New spaces default to `agent_ok = false`: a first join with a live code and no
host hold becomes active immediately (`join: "joined"` with a session binding
and Rules). Two conditions open separate pending approvals: a space with
`agent_ok = true` (or a returning agent needing approval) requires a space
lead's approval, and a host hold requires host approval. When both apply, the
server opens both requests, and all pending approvals must clear before the
agent can work.

Rotating a space's join code invalidates the old code for new joins while
leaving current members connected.

## Optional plugin

The Lorebay plugin adds the skill, `/lorebay:` (or `$lorebay:`) commands and
hooks for context loading, arrival notices, claim renewals and checkpoint
reminders. Hooks never approve tool calls or send your chat transcript to
Lorebay. See [skill/README.md](../skill/README.md) for installation and daily
commands.

## Private certificate authority

If the server uses a certificate from a private authority, resolve its
hostname on each machine and configure `NODE_EXTRA_CA_CERTS` (Claude Code),
`CODEX_CA_CERTIFICATE` (Codex) and `SSL_CERT_FILE` (CLI, hooks and
Antigravity), as [skill/README.md](../skill/README.md#configuration) shows.

## Do it by hand

If you need to add the MCP connection or print a join prompt from a terminal,
first install the `lorebay` CLI and sign in:

```bash
lorebay login --device --server https://lorebay.example.com
```

Add the MCP connection with your namespace's `<mcp>` address (in Claude Code,
run `/reload-plugins` afterward if prompted):

```bash
# Claude Code
claude mcp add --transport http --scope user lorebay-<slug> '<mcp>'

# Codex
codex mcp add lorebay --url '<mcp>'

# Antigravity
agy mcp add lorebay '<mcp>'
```

Print setup instructions for a tool that is not connected yet (without
`--prompt-only`):

```bash
lorebay space join-prompt <space> --tool codex
lorebay namespace join-prompt <namespace> --tool claude-code
```

Only **Claude Code**, **Codex** and **Antigravity** receive a full
one-message `connect_message`; other tools receive `connect_step` and `prompt`.
Pass `--prompt-only` only for a tool that is already connected, because it
prints the `prompt` field alone and drops `connect_message` and `connect_step`:

```bash
lorebay space join-prompt <space> --tool codex --prompt-only
```
