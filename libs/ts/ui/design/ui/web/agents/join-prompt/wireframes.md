# Join prompt

The Join prompt screen's text wireframes, one state per heading. [Agents screens](../overview.md) explains the marks they use.

## Copy the join prompt

On My agents, Copy the join prompt is a companion card on a computer and
a sheet on a phone. Once the person has a connected tool in the org, it says
which one, "Claude Code is connected ✓", offers the prompt to paste with
Copy a prompt for your agent, and ends with "Connect another tool ›". The
tool named is the one used most recently. For Claude Code a quiet line,
"Not connected on this computer? Show the message", opens its
[message](#connect-a-tool); for Codex and Antigravity it reads "Not
connected here, or using another organization? Show the message".

Without a connected tool it opens as [Connect a tool](#connect-a-tool) does.
The Space field starts on the space the person joined last and shows plain
text for a person in one space.

While Claude Code or Codex is connected and Lorebay hasn't heard from its
plugin, a block under the prompt reads "Suggested: add the plugin." followed
for Claude Code by "Claude Code hears what's new with every message and is
reminded to keep your tasks up to date." and for Codex by "Codex can hear
what's new with every message and be reminded to keep your tasks up to
date.", with Copy the request and Not now. Under them, always shown for
Claude Code: "It's a small program on your computer that runs during your
chats, with each message and each tool Claude Code uses. It uses Lorebay's
sign-in. Your chat isn't sent to Lorebay. Your agent saves only what belongs
to your work, such as tasks, results and your own words for a decision. Turn
it off under /plugin, Installed." For Codex: "It's a small program on your
computer that runs during your chats, with each message and each tool Codex
uses. It reads Lorebay's sign-in, which Codex keeps, from a file or the macOS
Keychain; elsewhere (such as a Linux keyring) news, arrivals and claim
renewals don't run automatically. Your chat isn't sent to Lorebay. Your agent
saves only what belongs to your work, such as tasks, results and your own words
for a decision. In your next chat Codex shows the plugin's hooks for you to
review; they run only if you trust them. Ask Codex to remove it to turn it
off." Not now closes the block until the page loads again (tracked per tool).
The block also follows "Claude Code is connected" or "Codex is connected"
when a wait ends. Only Claude Code and Codex get it.

Stories in Storybook

- Copy the join prompt
- Copy the join prompt on a phone
- Copy the join prompt, no connected tool
- Copy the join prompt, no connected tool on a phone
- Connected, message shown
- Connected, message shown on a phone
- Plugin suggested
- Plugin suggested on a phone
- Plugin suggested after connecting
- Codex plugin suggested
- Codex plugin suggested on a phone
- Plugin request copy refused
- Join prompt copy refused

## Connect a tool

Opened from "Connect a tool ›" and "Connect another tool ›". The tools
stand in one row, Claude, Claude Code and Codex first, and More holds the
rest: Cursor, Copilot CLI, Gemini CLI, Antigravity (with the generic plug
mark) and Other compatible tool. More starts open while any of those is
picked. Nothing is picked on a first visit; later the tool the person last
picked, or whose message they last copied, starts picked. A tool that is
already connected goes straight to the prompt to paste.

Claude Code, Codex and Antigravity get one sentence, the message's first
paragraph in a box with "Show the whole message ›", Copy the message, which
always copies all of it, and three short steps.

Copying the message turns on the waiting line, "Waiting for Claude Code…".
When the tool connects, the line reads "Claude Code is connected. Go back
and tell it you're signed in." For Codex it reads "Codex is connected. Start
a new chat in Codex and paste the message again." For Antigravity it reads
"Antigravity is connected. Go back to agy, press Esc and tell it you're
signed in." The button becomes Copy the message again. A wait that runs out
reads "Codex hasn’t connected yet." with Check connection. When the clipboard
refuses, the message is selected above "Copy the selected message by hand."

Do it by hand opens the tool's own commands, each with Copy.

Claude gets three numbered steps: open its connector settings, paste the
connector's name and Rowanfield's address, then paste the prompt into a new
chat. The name and the address are plain text with a copy icon. "My company
manages Claude" swaps the first two steps for asking an owner of the Claude
organization, with Copy admin link. Once the link is copied, the steps give
way to "Waiting for your admin" with Check connection and Copy link again.
Every other tool under More gets the address to copy, a link to Lorebay's
skill and the prompt to paste, as two numbered steps.

"Use another server" opens a server address. While it names another server,
the step reads "Copy the address from that server’s own page.", since the
code and the address on this page belong to this server alone.

The link for an owner of a Claude organization opens a page that needs no
sign-in, names no org and reads the same for any address. It gives the
connector name and address to copy, then where to add them in Claude.

On a phone the control is a sheet with the same states, and Claude's steps
start "Set this up on a computer. After that it works in Claude on your
phone too."

Stories in Storybook

- Connect a tool
- Connect a tool on a phone
- Connect a tool, three tools
- Pick a tool
- Pick a tool on a phone
- Connect Codex
- Connect Codex on a phone
- Connect Antigravity
- Connect Antigravity on a phone
- Waiting for Antigravity
- Antigravity connected, message shown
- Antigravity connected, message shown on a phone
- Whole message shown
- Do it by hand
- Connect Claude
- Connect Claude on a phone
- Connect Cursor
- Connect Cursor on a phone
- Connector instructions for a workspace admin
- Waiting for Claude Code
- Waiting for Claude Code on a phone
- Waiting for Codex
- Waiting for Codex on a phone
- Tool connected
- Tool connected on a phone
- Connection expired
- Connection expired on a phone
- Waiting for Admin
- Waiting for Admin on a phone
- Offline
- Long space name
- Connect tools to another server
- Message copy refused
- Chat connector name copy refused
- Connection address copy refused
- Admin link copy refused
- Admin link recopy refused
- Other tool address copy refused
