# Members

The Members screen's text wireframes, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Members

Crew launch’s Members page sits in a centered column, up to 880px wide.
At 1240px of available page width, the column widens to 1120px.

```
Members                                     [Display] [+ Add people] ⋯

┌───────────────────────────────────────────────────────────────────────┐
│ [Q] Quill asks, holds up work                                         │
│     Should the launch email include the Crew FAQ?           [Answer]  │
└───────────────────────────────────────────────────────────────────────┘
                         3 more waiting on you ›

[People 4 | Agents 5]
┌───────────────────────────────────────────────────────────────────────┐
│ (AN) Alex Novak                                         Contributor > │
│ (EO) Elena Ortiz You                                          Owner > │
│ (MC) Miles Carter                                             Owner > │
│ (PN) Priya Nair                                               Admin > │
└───────────────────────────────────────────────────────────────────────┘
```

- The old header count line, role counts and Open/Private badge are gone. Role counts sit in the Role filter menu once the tab exceeds the search threshold (`WEB__LISTS__SEARCH_AFTER`, default 20) or a filter is active.
- The segmented switch (`People N | Agents N`, current members only — excluding pending agent joins) replaces the audience filter. People and agents are flat lists, never nested.
- The Inbox’s question card appears above both tabs while an open request waits for the reader in this space. It shows the asker and question, flags work that is held up, and offers Answer. Answer opens that request, including pending joins. The link below counts the other requests and opens the space’s Inbox. If the read is incomplete, the Inbox link and retry notice remain available.
- **People rows** show face, name ("You" beside the reader in sort order), role and arrow. On computers the rows are 52px, with inset dividers. Clicking opens the 400px overlay panel with role picker, cap reason, joined-through-reach, joined date, owned goals, passed requests, agents and removal action.
- **Agent rows** stay quiet by default: agent square with tool logo, name, state only when something waits, failed, is quiet or is blocked in this space, and arrow. "Working" and "Idle" (plus the agent's current task title in this space) appear only when **Work** is switched on in Display. States the reader may not read show nothing in their place. Clicking an agent opens the 400px overlay panel; the agent's name in the panel header links to its page when the reader may open it (sponsor or `manage_agents`).
- While a new agent waits for a lead’s OK, its row reads **Waiting on you** (orange dot) for a reader who may give the OK, or **Waiting on {name}** / **Waiting for an OK** (gray dot) for others. Pressing a reader-waiting agent row opens that join request in the Inbox.
- **Former members** are mixed into the same flat list in gray ("Left in {month}", with year when not the current year) when switched on in Display.
- **Display** holds Sort (Name, Role) and Show (Work on both tabs on computers; Former members outside personal spaces). Choices apply at once and are remembered per person and list in the browser. Opening a link with `sort` or `former` overrides the saved choice for that view without overwriting storage; changing that choice in Display saves it locally and clears its link override.

Stories in Storybook

- Members
- Not a lead
- Make a Viewer
- Agents
- Waiting on you
- Display open
- Display changed
- Work on
- Former
- Over 20 rows
- No agents
- Worst case
- Agent details with link
- Agent details plain name
- Agents without readable states

## Role picker

A lead opens a person’s record to choose among the roles they may set. The
picker gives each role's one-line description. Choosing Viewer opens the
confirmation. An agent's record has the same menu, with Contributor and Viewer.

Stories in Storybook

- Member details
- Member details · phone

## Add people

A lead can search Rowanfield’s members and pick the role before adding
someone to Crew launch. Where the space lets Contributors add people, a
Contributor gets the same form, offering Contributor and Viewer.

Stories in Storybook

- Add people
- Add people · phone
- Delegated Add

## Add people, someone read-only

Where a server limits a person's role, the form offers nothing above the
limit and says why under the role. A single role left reads as plain text.

Stories in Storybook

- Add people, someone read-only
- Add people, someone read-only on a phone

## Add people, someone not in the org

When the name typed matches nobody in Rowanfield, the form adds no one and
gives Core's line, "Lee Park is not in Rowanfield." A server may fill
`addPeopleOutside` with its own way to bring the person in: the fill takes
that line's place, the field is labeled "Name or email address", and the
fill's button sits where Add does. A server's own rows below a space's
members sit in `spaceMembersEnd`.

Stories in Storybook

- Not In Org
- Not In Org Phone

## Add people, a member found

When `‹addPeopleOutside›` finds a member by address, the form shows the
member's name and role controls. The server's one-sentence note sits above
the actions. The fill leaves and gives Add back to the form. Changing the
text clears the selection and the note. Someone already in the space gets
the existing notice and cannot be added again.

Stories in Storybook

- Add people, a member found
- Add people, a member found on a phone

## Leaving as the only owner

The box asks the reader to give the space a new owner before leaving. Close
returns to Members. Choose an owner opens the People list so the reader can
select a person. On a phone the question appears in a bottom sheet.

## Members on a phone

```
Crew launch                                         ⋯
Overview       Goals       Tasks       Members

[Q] Quill asks, holds up work
    Should the launch email include the Crew FAQ?
[                     Answer                     ]

[People 4 | Agents 5]
(AN) Alex Novak                         Contributor >
(EO) Elena Ortiz You                          Owner >
(MC) Miles Carter                             Owner >
(PN) Priya Nair                               Admin >

[              + Add people / Add an agent          ]
```

- Rows are flat (no card) with hairlines, 56px tall at the default text size, with a long name ending in `…`. At large text sizes or very narrow widths the role wraps below the name so both remain readable.
- The `⋯` menu holds **Display** first (opens the bottom sheet with **Done** at the title's end, Sort and Former members — no Work switch on phones), then What roles can do, Copy the join prompt when available, and Leave.
- The main button sits above the bottom bar (**Add people** on People, **Add an agent** on Agents).
- Work is reached by opening the person or agent screen.
- When search and filters show, role filter changes apply immediately and Clear stays available.

Stories in Storybook

- Members on a phone
- Lead · phone
- Display sheet on a phone
- Agents on a phone

## Members in a personal namespace

```
Members                                     [Display] [Just you here.]

[People 1 | Agents 2]
(EO) Elena Ortiz You                                            Owner >
```

- The roster shows the namespace's user and their agents. Former members and
  new-agent approval are absent.
- On a computer, Display holds Sort only on the People tab, and Sort and Work on the Agents tab; "Just you here." stands with its `personalSpaceLineEnd` slot.
- On a phone, the `⋯` menu stays available for Display (Sort only).

Stories in Storybook

- Members in a personal namespace
- Members in a personal namespace · phone
- Agent details in a personal namespace
- Agent details in a personal namespace · phone
- Members of a personal namespace’s first space
- Members of a personal namespace’s first space · phone
