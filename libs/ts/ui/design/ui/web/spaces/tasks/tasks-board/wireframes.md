# Board and map

The Board and map screen's text wireframes, one state per heading. [Tasks screens](../overview.md) explains the marks they use.

## Tasks board

Kanban groups the tasks by Status, Agent or Goal. Shelves shows what waits on people, what is to review, each agent’s current work and the week’s settled work. The Tasks sheet keeps its form until the sheet width crosses 52.5rem. Crew launch’s tasks keep their state, owner and age across both forms.

Stories in Storybook

- Tasks board
- Board · 40 tasks
- Board Agent
- Board · Grouped by goal
- Board Drag Done
- Board Drag Returned

## A goal's map

Tasks scoped to one goal, drawn in three fixed levels: the goal, its pursuing
agent, then one node per agent working their planned tasks. Edges run only
to the people they wait on.

```text
┌ Annual plans › Tasks ────────────────────────────────────────────────────────────────────────────┐
│ Tasks · G-1 Launch plan                                                       Board | List | Map │
│                                                                                                  │
│                    ┌──────────────────────────────────────────────────────┐                      │
│                    │ G-1 Launch plan  ! At risk: spend ahead of pace  ●◐○ │                      │
│                    └───────────────────────────┬──────────────────────────┘                      │
│                                                │                                                 │
│                    ┌ ◆ Quill · Codex · working on G-1 ────────────────────┐                      │
│                    │ "Planning week 2" · 11 planned · 1 working           │                      │
│                    └──────────────────────────────┬───────────────────────┘                      │
│                     ┌─────────────────────────────┼───────────────────────┐                      │
│ ┌ ◆ Pixel · Cursor ─┴───┐  ┌ ◆ Scout · Gemini CLI ┴┐  ┌ ◆ Ledger · Devin ─┴───┐                  │
│ │ "Rebuilt slides 4–7"  │  │ "Drafting the EU FAQ" │  │ ↑ waiting on Dana     │                  │
│ │ 1 working · 2 planned │  │ 1 working · 1 planned │  │ 1 working · 1 planned │  ──▶ (Dana) 1 d  │
│ └───────────────────────┘  │ T-48 blocked by T-47  │  └───────────────────────┘                  │
│                            └───────────────────────┘                                             │
│                                                                                                  │
│ Not linked to Quill's plan  T-85 Partner FAQ · ◆ Pixel · Cursor for (A) Ana · working            │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

## Phone, the Tasks board

Shelves shows the group counts, questions with answers within reach, To review and its age counts, agents and the week’s settled work. Verdicts open from buttons.

Stories in Storybook

- Phone Board Phone
- Board Waiting Panel Phone
