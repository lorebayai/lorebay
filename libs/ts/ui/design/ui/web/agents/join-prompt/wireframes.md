# Join prompt

The Join prompt screen's text wireframes, one state per heading. [Agents screens](../overview.md) explains the marks they use.

## Connect an agent page

Every entry point to adding an agent opens the full-page connect flow inside
the app shell (`/agents?connect=<spaceId>&tool=<code>`, or `?connect=1` before
the first space; never `space=<id>`, which filters the roster). A centered
640px raised sheet (flat full-width on a phone) sits beneath `"‹ My agents"`.

The title is a sentence with inline underlined pickers for tool and space
(`"Connect Codex to Crew launch"`, or `"Connect Codex to your first space"`
with `"Codex sets it up."` when no space exists yet). Three numbered steps
follow (`Steps`): only the current step is large, finished steps are quiet,
and later steps are muted.

- **Message tools (Claude Code, Codex, Antigravity):** Step 1 `"Copy the
  message"` holds primary `"Copy"` and `"Read the message"`. Copying collapses
  Step 1 to quiet `"Message copied"` with teal `"Copy again"` and advances
  Step 2 to `"Paste it in {tool}"` with polite live `"Waiting for {tool}"`.
  Polling detects both connection and agent join (including org-only joins
  before the first space) and advances automatically. For Codex, connecting
  shows `"Codex is connected"`, explains why to paste in a new chat, and lists
  three steps to paste again. Claude Code and Antigravity keep their own
  return-to-tool instructions.
- **Claude:** Step 1 `"Open Claude’s connectors"` (with desktop hint on a
  phone) holds `"Open Claude"`. Step 2 shows `Name` and `Address` rows with
  teal `"Copy"`. Step 3 shows `"In a new chat, press +, turn on Lorebay, then
  paste the message"` with teal `"Copy the message"`. `"My company manages
  Claude"` toggles the admin-link flow when `admin_links` is released.
- **Done:** Agent mark with corner tool logo beside `"{agent} is in {space}"`
  (or `"{organization}"` before the first space), `"Ask {agent}"`,
  `"“What should I work on next?”"` with primary `"Copy"`, optional plugin
  offer (stating it runs a program on your computer, omitting `"in every chat"`
  for Codex, and noting hook trust in `"What it does"`), and full-width
  `"Done"` opening the joined agent's page.

"Other ways to connect" holds Antigravity instructions, `"Do it by hand"`, and
`"Use another server"`.

## Copy the join prompt

Add an agent opens as a centered 560px overlay dialog on a computer (with
a close button) and a bottom sheet with a handle and "Done" on a phone.
Two rows sit at the top: **Tool** (a select popover on a computer, a sheet
on a phone) and **Space** (a select, or plain text when there is one space).
Long names truncate with an ellipsis in the row and wrap in the prompt.

For a connected message tool (Claude Code, Codex, Antigravity), the sheet
shows the prompt in a quiet filled box, "Paste it into a new {tool} chat.",
a full-width "Copy prompt" button (changing to "Copied"), and a quiet row
"{tool} isn't connected on this computer?" that opens the setup message.
On a phone the prompt text waits behind "Read the prompt".

For a tool not yet connected, the sheet shows one sentence, the setup
message folded behind "Read the message", a full-width "Copy message"
button, "Waiting for {tool}…", and the "Do it by hand" commands disclosure.
When copy is refused, the text expands and selects above "Press Ctrl+C to
copy" (or "Press ⌘C to copy" on macOS).

While Claude Code or Codex is connected and Lorebay hasn't heard from its
plugin, a compact single-line offer reads "{tool} plugin" with a qualified
summary ("Brings news to every chat." for Claude Code; "News during chats
when supported." for Codex), "Copy plugin request", and a close button
labeled "Not now". Behind "What it does", label/value rows state Runs (on
your computer, during chats, on each message and tool use), Uses (your
Lorebay sign-in), Saves (tasks, results and decisions), Never sends (your
chat), Starts (after you trust it, Codex only), On some Linux computers
(news only when you ask, Codex only), To remove it (Ask your agent, or
Under /plugin, Installed for Claude Code), and "Added it already? Start a
new chat."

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

The Tool select lists each tool with its icon, name and a check on the
current choice, with a second line only where it helps to choose: Claude
("App and web"), Antigravity ("Replaces Gemini CLI", using Google's
one-color mark), and Another tool ("With an address to copy"). Retired
Google CLI entries stay recognized for connected agents and saved choices
but are omitted from pickers. Nothing is picked on a first visit; later
the tool the person last picked, or whose message they last copied, starts
picked. A tool that is already connected goes straight to the prompt.

Claude Code, Codex and Antigravity get the setup message folded behind
"Read the message", Copy message (which always copies all of it), and the
waiting state.

Copying the message turns on the waiting line, "Waiting for Claude Code…".
When the tool connects, the line reads "Claude Code is connected. Go back
and tell it you're signed in." For Codex it reads "Codex is connected. Start
a new chat in Codex and paste the message again." For Antigravity it reads
"Antigravity is connected. Go back to agy, press Esc and tell it you're
signed in." The button becomes Copy message. A wait that runs out reads
"Codex hasn’t connected yet." with Check connection. When the clipboard
refuses, the message expands and is selected above "Press Ctrl+C to copy"
(or "Press ⌘C to copy" on macOS).

Do it by hand opens the tool's own commands, each with Copy.

Claude gets three numbered steps: open its connector settings, paste the
connector's name and Rowanfield's address, then paste the prompt into a new
chat. The name and the address are plain text with a copy icon. "My company
manages Claude" swaps the first two steps for asking an owner of the Claude
organization, with Copy admin link. Once the link is copied, the steps give
way to "Waiting for your admin" with Check connection and Copy link again.
Another tool gets the address to copy, a link to Lorebay's skill and the
prompt to paste.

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
