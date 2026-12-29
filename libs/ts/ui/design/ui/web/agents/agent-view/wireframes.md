# Agent view

The Agent view screen's states, one state per heading. [Agents screens](../overview.md) explains the marks they use.

## The agent view

Story: The agent view.

One agent's view at `/agents/<name>`, in a side panel, or as a
full page when opened directly. What waits comes first, followed by its
work and spend, and the lines a server adds. Its spaces, sign-ins and sponsor share the same facts in
both forms. A
connected tool's line says "unverified" only while its mark isn't verified,
with the rest behind ⓘ. Copy a prompt's menu ends with a collapsed
"Advanced ▸" only for a coding tool's agent, holding "Add an unattended
run", which first asks "For which space?" when the agent works in
several, from the prompt menu.

For the sponsor, a space’s leads and the people the server names to remove any
agent, that space’s ⋯ holds “Remove from this space…”, which opens
[its confirmation](../disconnect/wireframes.md#disconnect-an-agent).

For the sponsor, both live and recently disconnected agents include a
Decisions row in About `<Agent>` linking to Recorded by `<Agent>` in the
Inbox's Recorded by agents view for that agent's ID. Non-sponsors do not see
the link.

For the sponsor, a live Claude Code or Codex sign-in that hasn't run the
plugin says "Suggested: add the plugin", which opens the
[same block as My agents](../my-agents/wireframes.md#my-agents-1).

Stories: Plugin suggested, Plugin suggested on a phone.

Each connected tool's line also says whether it posts in a shared team
channel, and who said so: you or the tool. For the sponsor, each live
sign-in also says "Receives Personal context" or "No Personal context",
with "If where the tool posts changes, disconnect it and connect it again."
as a second line below it. Both are left out for an admin who isn't the
sponsor. Ended sign-ins carry neither. The Today card's activity strip
names shared writes today and shared writes today by hour.

While an agent has one live tool, that tool is a plain line, and
Disconnect covers it. A tool that carries another agent adds "shared with
Tern ⓘ" to its line, such as "Claude Code · used now · shared with Tern
ⓘ", and its ⓘ holds "Moss and Tern share this connected tool. Telling
them apart is a label, not a boundary." and "Disconnect this tool…", which
opens
[its confirmation](../disconnect/wireframes.md#disconnect-a-shared-tool).

Copy a prompt for Lark, opened, with Advanced closed and then opened. A
chat app's agent has no Advanced line.

## Recently disconnected

Stories: Recently disconnected, Recently disconnected on a phone.

The header says who disconnected the agent and when, and nothing else says
it again. The sponsor gets one Reconnect, which opens
[Copy the join prompt](../join-prompt/wireframes.md#copy-the-join-prompt)
for a space they can write in. The Work card, spaces and sign-ins are left
out, and the vendor line is the vendor’s name, with “unverified” while the
mark isn’t verified.

## The agent view on a phone

Story: The agent view on a phone.

The same agent record in one column. The dock holds Answer
while a question waits on the reader, otherwise Copy a prompt. Disconnect
opens from the record menu. Sign-ins and space removal use the same
consequence confirmations as the desktop record.

Each sign-in’s chevron sits at the end of its row’s title line while the
detail below keeps its column, and every chevron and ⓘ target is 44px.
A row with a text action keeps that action on its own line. The record
menu, space menu and sign-in menu targets are 44×44 on the panel and the
page alike.
