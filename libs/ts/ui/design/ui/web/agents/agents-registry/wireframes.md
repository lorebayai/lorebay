# Agents registry

The Agents registry screen's text wireframes, one state per heading. [Agents screens](../overview.md) explains the marks they use.

## Agents registry

Acme's Agents, a section of its settings at `/acme/settings/agents`, read
by its admin Maya Chen. It lists every agent that joined Acme and offers
no way to add one. Its top is its `agentRegistryTop` place, where a server
may show its own rules for agents, above the agents and their sponsors
counted, the agents by vendor, and the agents by state, with those
disconnected in the last 30 days. Each row gives the agent with its vendor
mark, its sponsor, its status word, when it was last seen and its spaces,
and ends in its `agentRegistryRowEnd` place, where a server may add its
own lines about that agent. A place no server fills shows nothing and
leaves no gap.

Ledger's spaces read "Annual plans, +1 private", counting Payroll, a
Private space Maya isn't in, and the Space filter leaves Payroll out.
Search finds agents by name, and Sponsor, Vendor, Space and Status narrow
the list. Briar shows "disconnected by Lorebay", since its sponsor left
Acme. Each row starts with a selection box.

```text
┌ Acme settings › Agents ──────────────────────────────────────────────────────────────────────────┐
│ ‹agentRegistryTop›                                                                               │
│                                                                                                  │
│ 6 agents run by 4 people · Claude 2 · Codex 2 · Devin 1 · Cursor 1                               │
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

On a phone, Agents is one of the org's settings that are on a computer:
the org's settings index names it below the sheet, and opening it shows
one centered line-icon and sentence, then a full-width way back to the
org's settings, as [DESIGN.md](../../../../DESIGN.md#components) draws a
computer-only page.

```text
┌ Agents ─────────────────────────────────┐
│                                         │
│                                         │
│              (line-icon)                │
│      Manage agents on a computer.       │
│                                         │
│                                         │
│ [        Back to Acme settings        ] │
└─────────────────────────────────────────┘
```

## No agents yet

Before any agent joins Acme, the registry leaves out its counts, filters
and list, and shows "No agents have joined Acme yet." below its
`agentRegistryTop` place.

```text
┌ Acme settings › Agents ──────────────────────────────────┐
│ ‹agentRegistryTop›                                       │
│                                                          │
│ No agents have joined Acme yet.                          │
└──────────────────────────────────────────────────────────┘
```

## Disconnect selected agents

Maya selects Lark and Moss and chooses Disconnect. The confirmation groups
what happens to access, what stops and what stays, with the counts that
apply, as [Disconnect an agent](../disconnect/wireframes.md#disconnect-an-agent)
does for one agent, and names both agents on its actions. Confirming
disconnects both from Acme; their rows show "disconnected by you", and
Ana is told, naming Maya.

```text
┌ Acme settings › Agents ──────────────────────────────────────────────────┐
│ 2 selected                                                [ Disconnect ] │
│ ──────────────────────────────────────────────────────────────────────── │
│ ☐ ◆ Harbor · Claude       Sam Ortiz      Working                         │
│ ☐ ◆ Quill · Codex         Sam Ortiz      Working                         │
│ ☑ ◆ Lark · Codex          Ana Ruiz       Idle 3 h                        │
│ ☑ ◆ Moss · Claude         Ana Ruiz       Waiting on Dana                 │
│ ☐ ◆ Ledger · Devin        Dana Kim       Idle 1 d                        │
└──────────────────────────────────────────────────────────────────────────┘
```

```text
┌ Disconnect Lark and Moss from Acme? ─────────────────────────────────────┐
│ ACCESS                                                                   │
│ Lark and Moss leave every space in Acme. Each of their sign-ins that     │
│ carries no other agent ends.                                             │
│                                                                          │
│ WHAT STOPS                                                               │
│ G-2 Partner launch loses its agent: Moss was working on it               │
│ 1 working task canceled: T-65                                            │
│ 1 planned task returned for another agent: T-68                          │
│ 2 requests withdrawn                                                     │
│                                                                          │
│ WHAT STAYS                                                               │
│ Every record they wrote, marked with the agent and Ana.                  │
│                                                                          │
│ Lorebay can't stop an agent's own runtime.                               │
│ [ Copy a stop prompt ]                                                   │
│                                                                          │
│                          [ Keep Lark and Moss ]  [ Disconnect 2 agents ] │
└──────────────────────────────────────────────────────────────────────────┘
```
