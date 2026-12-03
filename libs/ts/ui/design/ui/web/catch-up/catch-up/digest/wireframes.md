# Digest

The Digest screen's text wireframes, one state per heading. [Catch-up screens](../overview.md) explains the marks they use.

In HTML, Lorebay's linked lockup sits above the content, and the
preheader is hidden. Each request row gives its target key and title as
the link, its wait in muted text, and the asker's verb and quoted words
on the next line in body ink. Blocking is the only request chip. A goal
row links its key and title, with health as its only chip, the author's
words in body ink, and spend, time and counts in muted words. Rules
separate Waiting on you, Also for you and each space.

The plain-text part gives the same title and rows, with each full short
link after its row. The action and footer links give their labels and
URLs, as [Email](../../../../../DESIGN.md#email) sets. The reason and
links below use the email layout's category footer with Digest as the
category name.

## The digest

A full day. The action opens the Inbox on Waiting on you.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme · 3 waiting on you · 2 spaces changed · Nov 19                       │
│ Preheader: Harbor: "Order #4821 is $640, over the $500 cap. Refund in full?"       │
│                                                                                    │
│ Lorebay                                                                            │
│ Your Acme digest for Nov 19                                                        │
│                                                                                    │
│ Waiting on you (3)                                                                 │
│ [Blocking] T-41 Refunds batch 3 · 25 min                                           │
│ Harbor asks: "Order #4821 is $640, over the $500 cap. Refund in full?"             │
│ [Blocking] G-3 Vendor payments · 3 h                                               │
│ Ledger asks to pay $1,240.00 to Acme: "The Acme invoice matches the purchase       │
│   order."                                                                          │
│ T-5 Refund policy cleanup · 1 d                                                    │
│ Harbor delivered result v2: "The FAQ and both refund emails match the policy."     │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Also for you (2)                                                                   │
│ Dana accepted Harbor’s result on T-30 Refund email                                 │
│ G-4 Partner onboarding: C-1 failed Nov 19                                          │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Annual plans                                                                       │
│ [At risk] G-3 Vendor payments                                                      │
│ Ledger, on track: "October paid but one"                                           │
│ 78% of budget spent, 60% of time gone · 2 results · 1 answer                       │
│ G-7 Clear the refund backlog                                                       │
│ No goal update since Nov 12; 3 results since                                       │
│ 1 Knowledge change outside any goal                                                │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Ops                                                                                │
│ [On track] G-13 Month-end close                                                    │
│ Harbor: "Speakers confirmed; dispatcher demo ready" · 4 results                    │
│                                                                                    │
│ [ Answer what waits on you ]                                                       │
│                                                                                    │
│ Sent daily at 8:00 Berlin time.                                                    │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ You're receiving this email because Digest email is on for your Lorebay account.   │
│ Unsubscribe from Digest email · Manage email notifications                         │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## The digest at its caps

The three count links follow the fifth request, unread update and goal in their sections.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme · 7 waiting on you · 1 space changed · Nov 19                        │
│ Preheader: Harbor: "Order #4821 is $640, over the $500 cap. Refund in full?"       │
│                                                                                    │
│ Lorebay                                                                            │
│ Your Acme digest for Nov 19                                                        │
│                                                                                    │
│ Waiting on you (7)                                                                 │
│ [Blocking] T-41 Refunds batch 3 · 25 min                                           │
│ Harbor asks: "Order #4821 is $640, over the $500 cap. Refund in full?"             │
│ [Blocking] G-3 Vendor payments · 3 h                                               │
│ Ledger asks to pay $1,240.00 to Acme: "The Acme invoice matches the purchase       │
│   order."                                                                          │
│ T-38 Acme invoice · 2 h                                                            │
│ Ledger asks to approve: "Pay Acme for October?"                                    │
│ Refund policy · 3 h                                                                │
│ Quill proposes: "Merge the two refund guides into one"                             │
│ T-5 Refund policy cleanup · 1 d                                                    │
│ Harbor delivered result v2: "The FAQ and both refund emails match the policy."     │
│ +2 more waiting on you                                                             │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Also for you (17)                                                                  │
│ Dana accepted Harbor’s result on T-30 Refund email                                 │
│ G-4 Partner onboarding: C-1 failed Nov 19                                          │
│ Quill proposed 2 changes to Refund policy                                          │
│ Lark delivered T-51 Launch week summary                                            │
│ Harbor updated Refund policy                                                       │
│ +12 more in your Inbox                                                             │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Annual plans                                                                       │
│ [On track] G-20 Update the annual forecast                                         │
│ Ledger: "The November close is in" · 3 results                                     │
│ [On track] G-21 Q4 procurement                                                     │
│ Tide: "Renewal prices confirmed" · 2 results                                       │
│ [Off track] G-22 Partner onboarding                                                │
│ Quill: "Two contracts still need review" · 1 result · 2 answers                    │
│ G-23 Year-end support coverage                                                     │
│ No goal update since Nov 12; 1 result since                                        │
│ [On track] G-24 Review annual supplier terms                                       │
│ Ledger: "Freight terms are signed" · 1 Knowledge change                            │
│ +3 more in Annual plans                                                            │
│                                                                                    │
│ [ Answer what waits on you ]                                                       │
│                                                                                    │
│ Sent daily at 8:00 Berlin time.                                                    │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ You're receiving this email because Digest email is on for your Lorebay account.   │
│ Unsubscribe from Digest email · Manage email notifications                         │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## The digest when nothing waits

The digest starts with unread updates and changed spaces. Its action is Open Home.

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme · 0 waiting on you · 2 spaces changed · Nov 19                       │
│ Preheader: Dana accepted Harbor’s result on T-30 Refund email                      │
│                                                                                    │
│ Lorebay                                                                            │
│ Your Acme digest for Nov 19                                                        │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Also for you (2)                                                                   │
│ Dana accepted Harbor’s result on T-30 Refund email                                 │
│ G-4 Partner onboarding: C-1 failed Nov 19                                          │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Annual plans                                                                       │
│ [At risk] G-3 Vendor payments                                                      │
│ Ledger, on track: "October paid but one"                                           │
│ 78% of budget spent, 60% of time gone · 2 results · 1 answer                       │
│ G-7 Clear the refund backlog                                                       │
│ No goal update since Nov 12; 3 results since                                       │
│ 1 Knowledge change outside any goal                                                │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ Ops                                                                                │
│ [On track] G-13 Month-end close                                                    │
│ Harbor: "Speakers confirmed; dispatcher demo ready" · 4 results                    │
│                                                                                    │
│ [ Open Home ]                                                                      │
│                                                                                    │
│ Sent daily at 8:00 Berlin time.                                                    │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ You're receiving this email because Digest email is on for your Lorebay account.   │
│ Unsubscribe from Digest email · Manage email notifications                         │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## A quiet digest

This digest goes out when Skip days with nothing new is off. A quiet weekly digest says "Nothing new since last Monday".

```text
┌─ Email ────────────────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                                      │
│ Subject: Acme · 0 waiting on you · 0 spaces changed · Nov 19                       │
│ Preheader: Nothing new since yesterday                                             │
│                                                                                    │
│ Lorebay                                                                            │
│ Your Acme digest for Nov 19                                                        │
│                                                                                    │
│ Nothing new since yesterday                                                        │
│                                                                                    │
│ [ Open Home ]                                                                      │
│                                                                                    │
│ Sent daily at 8:00 Berlin time.                                                    │
│                                                                                    │
│ ────────────────────────────────────────────────────────────────────────────────   │
│ You're receiving this email because Digest email is on for your Lorebay account.   │
│ Unsubscribe from Digest email · Manage email notifications                         │
└────────────────────────────────────────────────────────────────────────────────────┘
```

For example, the first request in the full day's plain-text part reads:

```text
[Blocking] T-41 Refunds batch 3 · 25 min
Harbor asks: "Order #4821 is $640, over the $500 cap. Refund in full?"
https://lorebay.example.com/r/7hq2xk4p
```
