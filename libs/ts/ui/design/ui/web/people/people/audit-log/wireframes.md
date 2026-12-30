# Audit log

The Audit log screen's states, one per heading. [People screens](../overview.md) explains the marks they use.

## Audit log

Rowanfield's audit log, a section of its settings at `/rowanfield/settings/audit-log`,
read by its admin Jordan Ellis while audit is on. Events come newest first as
one-sentence rows grouped under reader-local calendar day headings (`Today`,
`Yesterday`, then the formatted date). Each 50px desktop row leads with a 32px
actor mark (avatar, pale avatar for former members, square tile with a 16px
corner tool logo for agents, or landmark icon for system actions), the sentence
with the actor in medium weight, an AM/PM `tabular-nums` time, and a chevron.
Personal tokens appear inside the sentence (`Dana Brooks, by token weekly-report,
created a task`). Opening a row expands a sunken detail band holding Target
(with key and allowed link), Space, Sponsor (when an agent acted or was
targeted with a sponsor), and exact time last. Events in private spaces Jordan
cannot open appear only as the last line with a lock icon. `Filter` and `Export`
sit at the end of the title line; more events load through `Load more events`.

Storybook: Audit log · Long names and targets.

## The audit log narrowed

`Filter` opens a popover with Who, Actor (`People and agents`, `People`,
`Agents`), What, When (date range picker), and Reset. Changes apply
immediately and stay in the page's address. While any filter is active, the
`Filter` button uses the `primary-subtle` fill and displays a concise summary
of the active choices.

Storybook: The audit log narrowed.

## Export CSV

`Export` downloads the filtered log as CSV, matching `lorebay audit list --csv`,
and refreshes the log so the export appears as its own sentence row at the top.

Storybook: Export CSV.

## The audit log on a phone

On a phone the header holds `←`, `Audit log`, and `⋯`. The `⋯` sheet holds
`Filter` and `Export` (hidden while loading or failed). Each row is a flat
56px single line with hairlines between rows: actor mark, one-line sentence
truncated with `…`, and AM/PM time. No chevron and no inline expansion. The
private-space count stands last with a lock icon, and `Load more events` sits
above it when more events remain.

Storybook: Audit log on a phone · The audit log narrowed on a phone · No events
yet on a phone · The audit log can’t load on a phone · Long names and targets
on a phone · Export CSV on a phone · Back to settings from the audit log on a phone.

## One entry on a phone

Tapping any phone row opens an in-place `One entry` screen with `← One entry`
returning to the list and restoring focus to that row. It shows the complete
sentence above a raised stacked settings card holding Target (with key and
allowed link), Space (linked when allowed), Sponsor (when present), and When
last.

Storybook: One entry on a phone.

## Audit log filters on a phone

`Filter` in the `⋯` sheet opens a bottom sheet titled `Filter` with `Done`,
rows for Who, Actor, What, and When, and `Reset`. Changes apply immediately.

Storybook: Audit log filters on a phone.

## A log with nothing to show

An empty log shows a centered 112px seal with "Nothing happened yet." Filters
that match nothing show "Nothing found" with "Clear filter". When only private
events match, the count with its lock icon stands alone. The header and `Filter`
stay available while the log loads or fails.

Storybook: No events yet · No events for these filters · Only private
events for these filters · The audit log loading · The audit log can’t load
· The audit log offline · Load more events.

## An export and its answer

`Export` shows progress while working and cannot start twice. A failure says
so beside the button (and outside the closed `⋯` menu on a phone) with Try
again; a refusal gives the server's words.

Storybook: An export on its way · An export that failed · An export refused.
