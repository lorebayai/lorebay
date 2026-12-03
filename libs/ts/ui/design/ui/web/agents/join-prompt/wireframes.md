# Join prompt

The Join prompt screen's text wireframes, one state per heading. [Agents screens](../overview.md) explains the marks they use.

## Copy the join prompt

On My agents, Copy the join prompt is a companion card on a computer and
a sheet on a phone. Until the person has a connected tool in the org, it
leads with connecting one. When the person picks Claude app, its step is
two numbered pictures of the app’s settings. The connector’s name and
Rowanfield’s address each have Copy. Lorebay's skill is the connected
state's last step. A coding tool's step is one command, as
[Connect a tool](#connect-a-tool) shows. Nothing is picked on a first
visit; later, the person's last pick is.

The picker also holds ChatGPT, Cursor, Copilot CLI, Gemini CLI and Other
compatible tool, and "Open in Claude ›" sits beside Copy. The Space field starts on the space the person
joined last and shows plain text for a person in one space.

"Can't add connectors? ›" reads "Your workspace admin adds connectors in
Claude. Send them this link." with Copy link. Once the person copies
it, the picker stays. The waiting line replaces the steps until the
Claude app connects or the person picks another tool.

The link opens this page, which needs no sign-in, names no org and reads
the same for any address. It gives the connector name and address to
copy, then the two steps to add them in Claude.

Once the person has a connected tool in the org, the control names the
tool of their most recently used one. When the picked tool connects while
the control is open, it turns to this state within 3 seconds.

The last step opens a picture of where the skill goes, with "Get Lorebay's
skill ›", which downloads its one file, and [ Done ], and stays until the
person chooses Done or ✕. A coding tool's plugin carries the skill, so
"Claude Code is connected ✓" has no last step. When the person's agent
joins Annual plans while the control is open, the first line turns to
"Harbor joined Annual plans ✓ · Open My agents ›" within 3 seconds.

On a phone the control opens as a sheet, in the same two states.
The tools stay grouped and their marks appear beside their names.
The pictures turn one at a time.

Stories in Storybook

- Copy the join prompt
- Copy the join prompt on a phone
- Pick a tool
- Tool connected
- Connector instructions for a workspace admin

## Connect a tool

Opened from "Connect a tool ›" and "Connect another tool ›", with the
picked tool selected. Its command or steps appear below the picker and
carry Rowanfield’s address for agents.

Selecting a chat app shows its two pictures, with the connector's name and
Rowanfield’s address to copy, and, where the app's connection doesn't carry the
skill, ends with the quiet link "Lorebay's skill ›", which opens the app's skill
picture. A coding tool’s instructions end with "Plugin commands ›", which lists
the plugin's own controls. Other compatible tool shows its server address with
Copy, "Lorebay's skill ›", "How it signs in ›" and "Not connected yet",
together.

The last line, "Advanced ▸ Use another server", opens a server address,
the server giving the page unless the person names another server, which
then applies to every command, connector step and skill on the page.

Stories in Storybook

- Connect a tool
- Connect a tool on a phone
- Connect a tool, three tools
