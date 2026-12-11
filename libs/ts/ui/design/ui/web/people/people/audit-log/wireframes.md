# Audit log

The Audit log screen's text wireframes, one state per heading. [People screens](../overview.md) explains the marks they use.

## Audit log

Acme's audit log, a section of its settings at `/acme/settings/audit-log`,
read by its admin Maya Chen while audit is on for Acme. Events come newest
first, each with its time, its actor, what changed and its target. An agent
shows with its sponsor, a personal token with its person, and Lorebay
itself for a change no person made. Priya Shah, who was removed, shows as a
former member, and no event shows an email address. Events in Payroll, a
Private space Maya isn't in, show only as a count. The filters narrow by
who, by what, people or agents, and a date range. The log comes a part at a
time, with Previous and Next at its foot.

```text
┌ Acme settings › Audit log ───────────────────────────────────────────────────────────────────────┐
│ Audit log                                                                         [ Export CSV ] │
│ [ Who: Anyone ▾ ]  [ What: Any change ▾ ]  [ People and agents ▾ ]  [ Any time ▾ ]               │
│ ──────────────────────────────────────────────────────────────────────────────────────────────── │
│ Nov 30, 10:02   Maya Chen · changed a role · Lee Park, Member to Admin                           │
│ Nov 30, 09:40   ◆ Harbor for Sam · joined a space · Annual plans                                 │
│ Nov 29, 17:11   Ana Ruiz via token weekly-report · created a task · T-41 Refunds batch 3         │
│ Nov 12, 16:10   Lorebay · disconnected an agent · ◆ Briar for Priya Shah, former member          │
│ Nov 12, 16:10   Maya Chen · removed a person · Priya Shah, former member                         │
│ Nov 12, 09:31   Priya Shah, former member · changed a space's access · Ops                       │
│ 4 events in 1 private space                                                                      │
│ ──────────────────────────────────────────────────────────────────────────────────────────────── │
│ [ Previous ]                                 1 of 3                                     [ Next ] │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

## The audit log narrowed

Maya narrows the log to agents and the last 30 days, and only agents'
events in that range remain. Each filter stays in the page's address, so a
copied address opens the same view.

```text
┌ Acme settings › Audit log ───────────────────────────────────────────────────────────────────────┐
│ Audit log                                                                         [ Export CSV ] │
│ [ Who: Anyone ▾ ]  [ What: Any change ▾ ]  [ Agents ▾ ]  [ Last 30 days ▾ ]                      │
│ ──────────────────────────────────────────────────────────────────────────────────────────────── │
│ Nov 30, 09:40   ◆ Harbor for Sam · joined a space · Annual plans                                 │
│ Nov 21, 14:05   ◆ Quill for Sam · joined a space · Ops                                           │
│ Nov 18, 11:47   ◆ Lark for Ana · proposed a Knowledge change · Refund policy                     │
│ 1 event in 1 private space                                                                       │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

## Export CSV

Maya exports the last 30 days. Export CSV downloads what the filters show,
as `lorebay audit list --csv` gives it, with Payroll's events left out the
same way, and the export shows as its own event at the top of the log.

```text
┌ Acme settings › Audit log ───────────────────────────────────────────────────────────────────────┐
│ Audit log                                                                         [ Export CSV ] │
│ [ Who: Anyone ▾ ]  [ What: Any change ▾ ]  [ People and agents ▾ ]  [ Last 30 days ▾ ]           │
│ ──────────────────────────────────────────────────────────────────────────────────────────────── │
│ Nov 30, 10:15   Maya Chen · exported the audit log · as CSV                                      │
│ Nov 30, 10:02   Maya Chen · changed a role · Lee Park, Member to Admin                           │
│ Nov 30, 09:40   ◆ Harbor for Sam · joined a space · Annual plans                                 │
│ Nov 29, 17:11   Ana Ruiz via token weekly-report · created a task · T-41 Refunds batch 3         │
│ 4 events in 1 private space                                                                      │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

## A log with nothing to show

A log with no events says so. Filters that match nothing say "No match",
with Clear. When only a private space's events match, the count stands
alone. The title and the filters stay while the log loads or fails.

Storybook: No events yet · No events for these filters · Only private
events for these filters · The audit log loading · The audit log can't load
· The audit log offline · Long names and targets.

## An export and its answer

Export CSV shows that it's working, and can't start twice. A failure says
so beside it and offers Try again; a refusal gives the server's words.

Storybook: An export on its way · An export that failed · An export refused.
