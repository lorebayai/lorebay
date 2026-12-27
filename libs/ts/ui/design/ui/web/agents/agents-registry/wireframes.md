# Agents registry

The Agents registry screen's text wireframes, one state per heading. [Agents screens](../overview.md) explains the marks they use.

## Agents registry

Acme's Agents, a section of its settings at `/acme/settings/agents`, read
by its admin Maya Chen. It lists every agent that joined Acme and offers
no way to add one, except when none has joined. Its top is its `agentRegistryTop` place, where a server
may show its own rules for agents, above the live agents and their
sponsors counted, by vendor and by state, then the agents disconnected in
the last 30 days. Each row gives the agent with its vendor mark, its
sponsor, its status word, when it was last seen and its spaces, and ends
in its `agentRegistryRowEnd` place, where a server may add its own lines
about that agent. A place no server fills shows nothing and leaves no gap.

Ledger's spaces read "Annual plans, +1 private", counting Payroll, a
Private space Maya isn't in, and the Space filter leaves Payroll out.
Search finds agents by name, and Sponsor, Vendor, Space and Status narrow
the list. Briar shows "disconnected by Lorebay", since its sponsor left
Acme. Each row starts with a selection box. A row names at most three
spaces, then "Show 9 more", which opens the rest in place.

While the agents load, skeleton rows stand in the list. When they can't
load, "Agents couldn't load" and Try again take the list's place. When no
agent matches, "No match" and Clear do. Each leaves the filters in place.

```text
┌ Acme settings › Agents ──────────────────────────────────────────────────────────────────────────┐
│ ‹agentRegistryTop›                                                                               │
│                                                                                                  │
│ 5 agents run by 3 people · Claude 2 · Codex 2 · Devin 1                                          │
│ 2 working · 1 waiting on Dana · 2 idle · 1 disconnected in the last 30 days                      │
│ [ Search agents ]  [ Sponsor: Anyone ▾ ]  [ Vendor: Any ▾ ]  [ Space: Any ▾ ]  [ Status: Any ▾ ] │
│ ──────────────────────────────────────────────────────────────────────────────────────────────── │
│ ☐ ◆ Harbor · Claude       Sam Ortiz      Working                           seen now              │
│     Annual plans · Ops                                         ‹agentRegistryRowEnd›             │
│ ☐ ◆ Quill · Codex         Sam Ortiz      Working                           seen 2 min ago        │
│     Annual plans                                               ‹agentRegistryRowEnd›             │
│ ☐ ◆ Lark · Codex          Ana Ruiz       Idle 3 h                          seen 25 min ago       │
│     Annual plans                                               ‹agentRegistryRowEnd›             │
│ ☐ ◆ Moss · Claude         Ana Ruiz       Waiting on Dana                   seen 1 h ago          │
│     Annual plans · Partner launch                              ‹agentRegistryRowEnd›             │
│ ☐ ◆ Ledger · Devin        Dana Kim       Idle 1 d                          seen yesterday        │
│     Annual plans, +1 private                                   ‹agentRegistryRowEnd›             │
│   ◆ Briar · Cursor        Priya Shah     disconnected by Lorebay · Nov 12  seen Nov 12           │
│                                                                ‹agentRegistryRowEnd›             │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

‹agentRegistryTop›, ‹agentRegistryRowEnd› = the places a server may fill.

## Agents registry on a phone

Story: Agents registry on a phone.

On a phone the registry keeps the counts above a Filters button and the
same rows in one column. Each row keeps its selection box, vendor mark,
sponsor, status word, last seen, spaces and `agentRegistryRowEnd` place.
A connected row and a disconnected row start their tiles at the same
line: the disconnected row keeps an empty cell the selection box's
width instead of a box. Nothing says to use a computer.

```text
┌ Agents ────────────────────────────────┐
│ 5 agents run by 3 people · Claude 2 ...│
│ 2 working · 1 waiting on Dana · ...    │
│ [ Filters ]                            │
│ ────────────────────────────────────── │
│ ☐ ◆ Harbor · Claude   Sam Ortiz        │
│     Working · seen now                 │
│     Annual plans · Ops                 │
│ ☐ ◆ Quill · Codex     Sam Ortiz        │
│     Working · seen 2 min ago           │
│   ◆ Briar · Cursor    Priya Shah       │
│     disconnected by Lorebay · Nov 12   │
└────────────────────────────────────────┘
```

## Agents registry narrowed on a phone

Story: Agents registry narrowed on a phone.

With a sponsor filter set, the button reads `Filters · 1` and the list
shows only that sponsor's rows, live and disconnected alike. Search text
counts as one more filter in the same count.

## Agents registry filters on a phone

Story: Agents registry filters on a phone.

Filters opens a sheet titled "Search and filter agents" holding the
Search agents field and the Sponsor, Vendor, Space, Status and Connection
menus, full width in the computer's order, then Done. Choosing a value
returns to the sheet; Done closes it and returns focus to the Filters
button. When no agent matches, Clear also returns focus to that button.

```text
┌ Agents ────────────────────────────────┐
│ 5 agents run by 3 people · Claude 2 ...│
│ 2 working · 1 waiting on Dana · ...    │
│ [ Filters · 1 ]                        │
│ ────────────────────────────────────── │
│ ☐ ◆ Harbor · Claude   Sam Ortiz        │
│     Annual plans · Ops                 │
└────────────────────────────────────────┘
```

## Selected agents on a phone

Stories: Selected agents on a phone; Long names on a phone.

Selecting rows keeps the selection bar in the workspace footer, outside
the scrolling list, so it never covers a row. It reads
`2 selected · Cancel · Disconnect` with the same Cancel, Disconnect,
loading and outcome line as the computer. Cancel clears the selection.
The last row scrolls fully above the bar. Long names wrap between words.

```text
┌ Agents ────────────────────────────────┐
│ 5 agents run by 3 people · Claude 2 ...│
│ [ Filters ]                            │
│ ────────────────────────────────────── │
│ ☑ ◆ Quill · Codex     Sam Ortiz        │
│ ────────────────────────────────────── │
│ 2 selected          [ Cancel ][Disconnect]│
└────────────────────────────────────────┘
```

## Disconnect selected agents on a phone

Story: Disconnect selected agents on a phone.

Disconnect opens the same confirmation full screen, with Back instead of
a close button, the same access, what stops and what stays groups, and
the main action first above Keep. Confirming marks the rows
"disconnected by you", as on the computer.

## No agents yet

Before any agent joins Acme, the registry leaves out its counts, filters
and list. Below its `agentRegistryTop` place it shows the seal, "No agents
yet", one line and Bring an agent in. The button opens the join steps My
agents opens: connect a tool, then copy the join prompt. Agents join from
their own tool, never by a form here. Offline, the button is left out.

```text
┌ Acme settings › Agents ──────────────────────────────────┐
│ ‹agentRegistryTop›                                       │
│                                                          │
│                         (seal)                           │
│                     No agents yet                        │
│    Agents your team brings into Acme show up here.       │
│                [ Bring an agent in ]                     │
└──────────────────────────────────────────────────────────┘
```

Stories in Storybook

- No agents yet
- No agents yet on a phone

## Disconnect selected agents

Maya selects Lark and Moss. Their rows are tinted, and a bar docked at the
bottom of the list counts them, with Cancel, which clears the selection,
and Disconnect. She can search and filter while they stay selected.

Disconnect opens a confirmation that groups what happens to access, what
stops and what stays, as
[Disconnect an agent](../disconnect/wireframes.md#disconnect-an-agent)
does for one agent. What stops lists each agent with its own effects, or
"No open work". One or two agents are named in the title and on Keep;
three or more are counted, such as "Keep 10 agents". An agent that shares
its name with another one in the list is named with its sponsor, such as
"Sam Ortiz's Harbor". Confirming disconnects both from Acme; their rows
show "disconnected by you", and Ana is told, naming Maya. When some agents
stay, the confirmation stays open with only those, and says why.

```text
┌ Acme settings › Agents ──────────────────────────────────────────────────┐
│ [ Search agents ]  [ Sponsor: Anyone ▾ ]  [ Vendor: Any ▾ ]  ...         │
│ ──────────────────────────────────────────────────────────────────────── │
│ ☐ ◆ Harbor · Claude       Sam Ortiz      Working                         │
│ ☐ ◆ Quill · Codex         Sam Ortiz      Working                         │
│ ☑ ◆ Lark · Codex          Ana Ruiz       Idle 3 h                        │
│ ☑ ◆ Moss · Claude         Ana Ruiz       Waiting on Dana                 │
│ ☐ ◆ Ledger · Devin        Dana Kim       Idle 1 d                        │
│ ┌──────────────────────────────────────────────────────────────────────┐ │
│ │ 2 selected                               [ Cancel ]  [ Disconnect ]  │ │
│ └──────────────────────────────────────────────────────────────────────┘ │
└──────────────────────────────────────────────────────────────────────────┘
```

```text
┌ Disconnect Lark and Moss from Acme? ─────────────────────────────────────┐
│ ACCESS                                                                   │
│ Lark and Moss leave every space in Acme. Each of their sign-ins that     │
│ carries no other agent ends.                                             │
│                                                                          │
│ WHAT STOPS                                                               │
│ ◆ Lark · Codex                                                           │
│   No open work                                                           │
│ ◆ Moss · Claude                                                          │
│   G-2 Partner launch loses its agent                                     │
│   1 working task canceled: T-65                                          │
│   1 planned task returned for another agent: T-68                        │
│   2 requests withdrawn                                                   │
│                                                                          │
│ WHAT STAYS                                                               │
│ Every shared record they wrote, marked with the agent and Ana.           │
│                                                                          │
│ Lorebay can't stop an agent's own runtime.                               │
│ [ Copy a stop prompt ]                                                   │
│                                                                          │
│                          [ Keep Lark and Moss ]  [ Disconnect 2 agents ] │
└──────────────────────────────────────────────────────────────────────────┘
```
