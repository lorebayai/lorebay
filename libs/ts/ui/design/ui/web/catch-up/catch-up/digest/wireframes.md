# Digest

The Digest screen's text wireframes, one state per heading. [Catch-up screens](../overview.md) explains the marks they use.

In HTML, Lorebay's linked lockup sits above the content, drawn below as
`[Lorebay]`, and the preheader is hidden. Every digest opens with the
organization's name (or `For you` in a Personal namespace) and its full date
or range (`Friday, December 4`, `Your goals, November 30 to December 6`), one
large line (`72px` serif numeral with `32px` words, or `36px` serif heading),
and one 52px filled teal button right below so it sits above the fold on a
phone. Rows have no top rule above the first row, no `Blocking` chip, no wait
aside, no keys or version numbers, and no bracketed count in section headings.

The plain-text part gives the same content in the same order, with each full
URL after its row or button label, as [Email](../../../../../DESIGN.md#email)
sets. Digest emails end with a single schedule line (`Every morning at ...`
before noon, `Every day at ...` otherwise, or `Every Monday at ...`, dropping
`, if something is new.` when quiet days are sent) above `Email settings` and
`Unsubscribe`.

## The digest

A daily email when requests wait. Shows up to 3 waiting requests (configurable
via `emails.advanced.daily_requests`), with underlined title on the left and
muted asker on the right (top-aligned, at most a third of the width), a rule
between rows, a rule above `<M> more in your Inbox` when more wait, a rule,
and one line of unbroken linked counts separated by 16px space (no dots),
omitting any part that is `0`.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme: 6 waiting on you: "Publish the release notes?"                        │
│                                                                                    │
│ [Lorebay]                                                                          │
│ Acme                                                                               │
│ Friday, December 4                                                                 │
│                                                                                    │
│ 6 waiting on you                                                                   │
│ [ Answer now ]                                                                     │
│                                                                                    │
│ "Publish the release notes?"                                                Harbor │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Approve October vendor payment                                              Ledger │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ "Merge the two refund guides?"                                               Quill │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ 3 more in your Inbox                                                               │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ 4 results to see   1 task failed   2 goals changed                                 │
│                                                                                    │
│ Every morning at 8:00 AM Berlin time, if something is new.                         │
│ Email settings   Unsubscribe                                                       │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## The digest at its caps

When more than 3 requests wait, the first 3 are shown and the rest are linked
to the Inbox. Non-zero news counts share one line below the rule.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme: 8 waiting on you: "Publish the release notes?"                        │
│                                                                                    │
│ [Lorebay]                                                                          │
│ Acme                                                                               │
│ Friday, December 4                                                                 │
│                                                                                    │
│ 8 waiting on you                                                                   │
│ [ Answer now ]                                                                     │
│                                                                                    │
│ "Publish the release notes?"                                                Harbor │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Approve October vendor payment                                              Ledger │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ "Merge the two refund guides?"                                               Quill │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ 5 more in your Inbox                                                               │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ 4 results to see   1 task failed   2 goals changed                                 │
│                                                                                    │
│ Every morning at 8:00 AM Berlin time, if something is new.                         │
│ Email settings   Unsubscribe                                                       │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## The digest when nothing waits

When nothing waits and news exists, the large line leads with the first
non-zero count (results, failed tasks, changed goals, or other updates), the
button opens the Inbox All view (`See it` for one, `See them` for two or
more), result rows list title left and maker right (cut at a word boundary
around 80 characters with `…`), and `Nothing is waiting on you.` sits at the
foot of the card.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme: 4 new results, nothing waiting on you · Saturday, December 5        │
│                                                                                    │
│ [Lorebay]                                                                          │
│ Acme                                                                               │
│ Saturday, December 5                                                               │
│                                                                                    │
│ 4 new results                                                                      │
│ [ See them ]                                                                       │
│                                                                                    │
│ Release notes draft                                                         Harbor │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Refund policy cleanup                                                        Quill │
│                                                                                    │
│ Nothing is waiting on you.                                                         │
│                                                                                    │
│ Every morning at 8:00 AM Berlin time, if something is new.                         │
│ Email settings   Unsubscribe                                                       │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## A quiet digest

Sent when Skip quiet days is off. A quiet weekly digest says "Nothing new
since last Monday".

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme: nothing new · Friday, December 4                                    │
│                                                                                    │
│ [Lorebay]                                                                          │
│ Acme                                                                               │
│ Friday, December 4                                                                 │
│                                                                                    │
│ Nothing new since yesterday                                                        │
│                                                                                    │
│ [ Open Acme ]                                                                      │
│                                                                                    │
│ Every morning at 8:00 AM Berlin time.                                              │
│ Email settings   Unsubscribe                                                       │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## The weekly digest

One email per organization starting with changed goals off-track first, with
no goal keys. The date line reads `Your goals, November 30 to December 6`
(ending the day before the email is sent, or one day when the window starts
and ends on the same day). The large line states what the listed goals show
(`1 goal off track`, `1 goal at risk`, `3 goals on track`, or `3 goals changed`
— never `all` or `no goals off track`), and the button reads `See what's wrong`
or `See your goals`. Off-track goals open with bold red `Off track.`; other
states use muted ink. Overflow rows (`<N> more goals in <Space>`) sit directly
below the goals above `Waiting on you`. Below sit `Waiting on you`, Inbox-only
news counts (no dots), and unheaded outside-goal rows per space. With zero
changed goals, the weekly email falls back to the daily hero.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme: 1 goal is off track, 2 are on track                                 │
│                                                                                    │
│ [Lorebay]                                                                          │
│ Acme                                                                               │
│ Your goals, November 30 to December 6                                              │
│                                                                                    │
│ 1 goal off track                                                                   │
│ [ See what's wrong ]                                                               │
│                                                                                    │
│ Vendor payments                                                      1 of 4 checks │
│ ████████░░░░░░░░░░░░░░░░░░░░░░░░                                                   │
│ Off track. No goal update yet.                                                     │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Month-end close                                                      3 of 3 checks │
│ ████████████████████████████████                                                   │
│ On track. "Close complete", Harbor.                                                │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Waiting on you                                                                     │
│ Approve October vendor payment                                              Ledger │
│                                                                                    │
│ Every Monday at 8:00 AM Berlin time, if something is new.                          │
│ Email settings   Unsubscribe                                                       │
└────────────────────────────────────────────────────────────────────────────────────┘
```
