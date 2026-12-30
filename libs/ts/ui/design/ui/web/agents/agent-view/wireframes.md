# Agent view

The Agent view screen's states, one state per heading. [Agents screens](../overview.md) explains the marks they use.

## The agent view

Story: The agent view.

One centered 640px column at `/agents/<id>` (or the same stacked parts inside
the 400px overlay side panel, without duplicating the panel title). Desktop
opens with `‹ My agents`, the 56px agent mark with 22px corner tool logo, 28px
Fraunces name, 7px dot and state, `"Copy prompt"` menu button (follow up,
retry, rename, stop), and `⋯` (`aria-label="Agent actions"`, holding
`Disconnect {name}…`).

Every copy prompt sheet is titled `"Paste this into {tool}"` (or `"Paste this
into your agent’s chat"` when unknown) with the `"Copy prompt"` button. Input
forms for rename or manual retry keep their form titles until a prompt is
ready to copy.

Below the header, blocked notices, waiting entries, or a waiting request card
appear when present, followed by the main card: `"Doing now"` with the linked
task and space name, or `"Failed"` with red dot, failure reason, linked task
title, and direct retry `"Copy prompt"`.

Under the main card, one raised card holds closed disclosure rows (`Spaces
{n}`, `Sign-ins {n}` with compact access rows, `Details` holding Joined,
Vendor + mark strength + info button, Sponsor, Decisions/`Recorded by {name}`,
Track record, Today/spend when released, and `agentViewLines`), and last
`"How to stop {name}"` as its own row with chevron (omitted when disconnected
or non-sponsor).

For the sponsor, a live Claude Code or Codex sign-in that hasn't run the
plugin says "Suggested: add the plugin" inside `Sign-ins`, which opens the
[same block as My agents](../my-agents/wireframes.md#my-agents-1).

Stories: Plugin suggested, Plugin suggested on a phone.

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

Full-page phone header `← [32px mark] {name} [⋯]`. The first screen shows the
main `"Doing now"` or `"Failed"` card, a quiet card holding `"How to stop
{name}"` (when working and sponsor) and `"Spaces, sign-ins, details"` (which
opens a bottom sheet with those three disclosures), and a full-width primary
`"Copy prompt"` (or `"Reconnect"` / `"Answer"` / `"Review"`) in the workspace
footer. Disconnect opens from `⋯`.
