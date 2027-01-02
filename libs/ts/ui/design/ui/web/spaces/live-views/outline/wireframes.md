# Outline and History

The Outline and History screen's text wireframes, one state per heading. [Live views screens](../overview.md) explains the marks they use. What its agent reads is [What the orchestrator reads](../../../../core/spaces/outlines/what-agents-read/wireframes.md#what-the-orchestrator-reads).

## Task live view outline

Both task and goal Outline views share one component and open by default. Under
1000 px the view centers a single 640 px column; from 1000 px it shows a 740 px
main column, 64 px gap and a sticky 304 px side column holding the closed
sections (`1 of 3 checked`, `Files N`, `Proposal 1`).

Under the title sits the 24 px agent square with its 14 px corner tool mark and
`<agent> wrote <age>` (or `Quiet for <age>`). Then `Next: <step>` in gray, the
active step as an open raised sheet (22 px serif title, `<done> of <total>`,
6 px progress bar, newest file with `Open`), and done steps newest first as
one-line collapsible rows (green check or red X with `Failed`, muted age and
chevron). Decisions, checks and files appear only inside the step a person
opens.

On a phone, rows have no per-row More button (`⋯`). The top bar holds `←`, the
22 px title and `⋯` (`Files`, `Map`, `History`, `Pause/Resume`, `Copy link`).
The active step sits in a full-bleed band with an 8 px bar, followed by flat
56 px done rows. A quiet run centers a 44 px agent square with a 16 px corner
tool mark, `Quiet for <age>`, the last checkpoint quote and stacked 48 px
buttons (`Copy a prompt for <agent>` for the sponsor, `Ask <sponsor>` for
teammates, none for viewers) above `See the steps`.

Stories in Storybook

- Task live view outline
- Task live view outline on a phone
- Task live view chapter menu on a phone
- Task live view object menu on a phone

## Goal live view outline

Crew launch uses the same shared Outline component: urgent waiting requests
above the steps, `Next: <step>`, the live chapter sheet (opened automatically
when something waits or failed), and done chapters newest first with red X and
`Failed` whenever `has_failure` is true. Closed sections (`1 of 3 checked`,
`Plan N`, `Earlier periods N`, `Files N`) omit empty groups. `Open tasks` sits
in the header `⋯` menu on desktop and phone.

On a phone, there are no per-row `⋯` menus. Tapping a chapter expands its
records inline, and tapping a task or record row opens its detail sheet.

Stories in Storybook

- Goal live view outline
- Goal live view outline on a phone
- Goal live view chapter row opens inline on a phone
- Goal live view object opens details on a phone

## History

Crew launch's history uses the centered goal history column with a back link
to the goal. It lists chapters newest first as quiet one-line closed rows
(green check or red X with `Failed`, headline and date). Author, summary,
cover thumbnail and key events sit inside the expanded body. The Crew FAQ and
emails task's History lists its dated checkpoints with Copy link.

Stories in Storybook

- Goal history
- Goal history on a phone
- Task history
- Task history on a phone
