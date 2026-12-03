# Relay copy email

The Relay copy email screen's text wireframes, one state per heading. [Core screens](../../../overview.md#reading-a-frame) explains how to read them.

The copy covers decisions recorded in the person's name, sent on the schedule
Core's Notifications doc sets. The subject and heading name the agents, count
and spaces. Each entry gives the decision first in bold, then the request or
entry with its key last, then the time and provenance in muted text. Reported
words appear below only if they differ beyond case. Not me is on the page the
link opens. The plain-text part gives the same words with the full URL after
each link label or the button label.

## The relay copy email

For several decisions each entry has its own Open in Lorebay link. R-12 links to `https://lorebay.example.com/r/7hq2xk4p` and R-16 to
`https://lorebay.example.com/r/6hk3vt9s`.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Juno recorded 2 answers in your name · Annual plans                       │
│                                                                                    │
│ Lorebay                                                                            │
│ Juno recorded 2 answers in your name · Annual plans                                │
│                                                                                    │
│ You answered "Refund $500"                                                         │
│ Harbor's question on T-41 Refunds batch 3 · R-12                                   │
│ 10:24 Berlin time · in chat, relayed by Juno (Claude)                              │
│ Open in Lorebay                                                                    │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ You answered "Skip it"                                                             │
│ Harbor's question on T-49 Refunds batch 4 · R-16                                   │
│ 10:26 Berlin time · in chat, relayed by Juno (Claude)                              │
│ Open in Lorebay                                                                    │
│                                                                                    │
│ Not you? Open it and choose Not me.                                                │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Lorebay always sends this copy.                                                    │
│ You're receiving this email because it's about your Lorebay account.               │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## The relay copy email for one decision

Open in Lorebay is the email's one navigation button. It opens
`https://lorebay.example.com/r/7hq2xk4p`.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Juno recorded 1 answer in your name · Annual plans                        │
│                                                                                    │
│ Lorebay                                                                            │
│ Juno recorded 1 answer in your name · Annual plans                                 │
│                                                                                    │
│ You answered "Refund $500"                                                         │
│ Harbor's question on T-41 Refunds batch 3 · R-12                                   │
│ 10:24 Berlin time · in chat, relayed by Juno (Claude)                              │
│                                                                                    │
│ [ Open in Lorebay ]                                                                │
│                                                                                    │
│ Not you? Open it and choose Not me.                                                │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Lorebay always sends this copy.                                                    │
│ You're receiving this email because it's about your Lorebay account.               │
└────────────────────────────────────────────────────────────────────────────────────┘
```
