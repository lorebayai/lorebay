# Digest

The Digest screen's text wireframes, one state per heading. [Catch-up screens](../overview.md) explains the marks they use.

In HTML, Lorebay's linked lockup sits above the content, drawn below as
`[Lorebay]`, and the preheader is hidden. Every digest opens with the
organization's name (or `For you` in a Personal namespace) and its date or
date range, one large line (`72px` serif numeral with `32px` words, or `36px`
serif heading), and one 52px filled teal button right below so it sits above
the fold on a phone. Rows have no `Blocking` chip, no wait aside, and no
bracketed count in section headings.

The plain-text part gives the same content in the same order, with each full
URL after its row or button label, as [Email](../../../../../DESIGN.md#email)
sets. Category footer links (`Email settings`, `Unsubscribe`) remain at the
foot of every digest email.

## The digest

A daily email when requests wait. Shows up to 3 waiting requests (configurable
via `emails.advanced.daily_requests`), then `<M> more in your Inbox` when more
wait, a hairline, and one line of linked counts omitting any part that is `0`.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme: 6 waiting on you: "Publish the release notes?"                        │
│                                                                                    │
│ [Lorebay]                                                                          │
│ Acme                                                                               │
│ Dec 4                                                                              │
│                                                                                    │
│ 6 waiting on you                                                                   │
│ [ Answer now ]                                                                     │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ "Publish the release notes?"                                                       │
│ Harbor                                                                             │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Approve October vendor payment                                                     │
│ Ledger                                                                             │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ "Merge the two refund guides?"                                                     │
│ Quill                                                                              │
│                                                                                    │
│ 3 more in your Inbox                                                               │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ 4 results to see · 1 task failed · 2 goals changed                                 │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Sent daily at 8:00 AM Berlin time when something is new.                           │
│ You're receiving this email because Summary email is on for your Lorebay account.  │
│ Email settings · Unsubscribe                                                       │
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
│ Dec 4                                                                              │
│                                                                                    │
│ 8 waiting on you                                                                   │
│ [ Answer now ]                                                                     │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ "Publish the release notes?"                                                       │
│ Harbor                                                                             │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Approve October vendor payment                                                     │
│ Ledger                                                                             │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ "Merge the two refund guides?"                                                     │
│ Quill                                                                              │
│                                                                                    │
│ 5 more in your Inbox                                                               │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ 4 results to see · 1 task failed · 2 goals changed                                 │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Sent daily at 8:00 AM Berlin time when something is new.                           │
│ You're receiving this email because Summary email is on for your Lorebay account.  │
│ Email settings · Unsubscribe                                                       │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## The digest when nothing waits

When nothing waits and news exists, the large line leads with the first
non-zero count (results, failed tasks, changed goals, or other updates), the
button opens the Inbox All view, result rows list name and maker, and a note
says nothing is waiting on you.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme: 4 new results, nothing waiting on you · Dec 4                       │
│                                                                                    │
│ [Lorebay]                                                                          │
│ Acme                                                                               │
│ Dec 4                                                                              │
│                                                                                    │
│ 4 new results                                                                      │
│ [ See them ]                                                                       │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Release notes draft                                                                │
│ Harbor                                                                             │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Refund policy cleanup                                                              │
│ Quill                                                                              │
│                                                                                    │
│ Nothing is waiting on you.                                                         │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Sent daily at 8:00 AM Berlin time when something is new.                           │
│ You're receiving this email because Summary email is on for your Lorebay account.  │
│ Email settings · Unsubscribe                                                       │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## A quiet digest

Sent when Skip quiet days is off. A quiet weekly digest says "Nothing new
since last Monday".

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme: nothing new · Dec 4                                                 │
│                                                                                    │
│ [Lorebay]                                                                          │
│ Acme                                                                               │
│ Dec 4                                                                              │
│                                                                                    │
│ Nothing new since yesterday                                                        │
│                                                                                    │
│ [ Open Acme ]                                                                      │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Sent daily at 8:00 AM Berlin time.                                                 │
│ You're receiving this email because Summary email is on for your Lorebay account.  │
│ Email settings · Unsubscribe                                                       │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## The weekly digest

One email per organization starting with changed goals off-track first. When no
changed goal is off track, the large line says `All changed goals on track`
(when every changed goal is on track) or `No changed goals off track` (when any
changed goal is at risk, blocked, missing an update, or proposed), and the
button reads `See your goals`. With zero changed goals, the weekly email falls
back to the daily waiting or clear hero.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme: 1 goal off track, 2 on track · Dec 11                               │
│                                                                                    │
│ [Lorebay]                                                                          │
│ Acme                                                                               │
│ Changed goals · Dec 4–Dec 11                                                       │
│                                                                                    │
│ 1 goal off track                                                                   │
│ [ See what's wrong ]                                                               │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ G-3 Vendor payments                                                  1 of 4 checks │
│ ████████░░░░░░░░░░░░░░░░░░░░░░░░                                                   │
│ No goal update yet. The rules say this goal is Off track.                          │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ G-13 Month-end close                                                 3 of 3 checks │
│ ████████████████████████████████                                                   │
│ "Close complete" — Harbor, On track.                                               │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Waiting on you                                                                     │
│ Approve October vendor payment                                                     │
│ Ledger                                                                             │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Sent each Monday at 8:00 AM Berlin time when something is new.                     │
│ You're receiving this email because Summary email is on for your Lorebay account.  │
│ Email settings · Unsubscribe                                                       │
└────────────────────────────────────────────────────────────────────────────────────┘
```
