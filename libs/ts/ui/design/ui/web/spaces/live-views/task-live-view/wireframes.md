# Task live view

The Task live view screen's states. [Live views screens](../overview.md) explains the marks they use.

## Task live view

Harbor writes the Help center page for Miles Carter in Crew launch.
Each checkpoint is a station labeled with its headline. Detail gives its
key events and populated lanes. Now shows the last change and Harbor's
reported steps. Latest files shows the draft and an update link. Pending
proposals sit on the shelf. Since you looked and Step through show where
`seen_state` is released, and quick cards, canvas pins and Comments where
`quick_cards` and `canvas` are. The separate Refunds batch example shows
the margin with its quick cards and pins.

Stories in Storybook

- Task live view
- Pin a task live view

```text
Tasks › T-41                             Copy link · Outline | Canvas · Pause live view · Comments 3
T-41  Refunds batch 3                                                      ▌ Working · 47 min
Harbor (Claude) for you · G-3 Vendor payments · started 9:58 AM
Now  4 "Refunding order #4821" · 6 min in · last change 2 min ago · Harbor's steps · 5 of 7 · (Dana)(Sam) here
So far  Tested ●●◐◐✕ · 2 of 5 checked · ◌ 1 change waiting
Since you looked 1 h ago  1 question · 1 answer · 1 change  [ Step through ]  Mark all seen
1 ─── 2 ─── 3 ─── ▌4 now      ▴ you were here      Zoom  Overview · Chapters · Detail
┌────────┬────────────┬────────────┬─────────────────────────┬──────────────────────────────┬─────────────────────┐
│ MARGIN │            │            │ [Dana: EU orders first] │ [By region, pinned by Sam]   ┊ LATEST FILES        │
├────────┼────────────┼────────────┼─────────────────────────┼──────────────────────────────┤                     │
│        │ 1 Pulled   │ 2 Matched  │ 3 Drafted 12 refunds    │ 4 Refunding #4821 · now      ┊ ┌─────┐ refunds.csv │
│        │            │ ▴ you      │ (Dana) suggested        │ (Sam) answered R-12          ┊ │thumb│ v3 · draft ┄│
├────────┼────────────┼────────────┼─────────────────────────┼──────────────────────────────┤ └─────┘ v1 v2 v3    │
│ ASKED &│ 1 decision │ 1 decision │ Batch by region         │ R-12 (Sam) "Refund in full?" ┊ ▤ PR #88 · open     │
│ DECIDED│ 1 dead end │ 1 dead end │   ⊣ by date: "mixes VAT"│  "Refund $500"·web·10:24 AM  ┊   at 10:31 AM       │
│        │            │            │                         │ Cap $500, answers R-12       ┊ + 3 supporting      │
├────────┼────────────┼────────────┼─────────────────────────┼──────────────────────────────┤                     │
│ CHECKED│ ●          │ ●◐         │ ✕ Order #4790 refunded  │ Found: EU VAT not covered    ┊ PROPOSED 1          │
│ & FOUND│            │            │                         │   no evidence linked         ┊ ◌ Knowledge change  │
│        │            │            │                         │ ◐ Batch total ok · new       ┊   Refunds › Caps    │
├────────┼────────────┼────────────┼─────────────────────────┼──────────────────────────────┤   all agents read it│
│ FILES &│ ▤ v1       │            │ ▤ csv v2   ▤ PR #88     │ ▤ csv v3 ┄ · new             ┊   Dana may decide   │
│ LINKS  │            │            │                         │                              ┊   [ Review ]        │
├────────┼────────────┼────────────┼─────────────────────────┼──────────────────────────────┤                     │
│ NOTES  │ 6          │ 9          │ 14                      │ 3 · 1 new                    ┊                     │
└────────┴────────────┴────────────┴─────────────────────────┴──────────────────────────────┴─────────────────────┘
Suggestions  Dana on "Order #4790 refunded": "check #4790 first" · Sent · Picked up · Addressed ›
```

## Task live view, waiting on you

Harbor asks Elena Ortiz whether to publish the Crew and Fleet answers
together. The bar opens the pause card in one press at each zoom. The
card holds the exact question, its reasons and the answer choices. The
chat hint sits under the recipient's actions when they have a chat for it.
Everyone else reads who answers and, where available, the private chat
option. Each question clears independently.

Stories in Storybook

- Waiting on you
- Open question
- Open question · phone

## Task live view on a phone

The phone form reads as an outline. In order:

1. Elena's requests, in one bar pinned within thumb reach, paged when more
   than one waits on her.
2. The compact task header with the faces of those looking. A tap on the
   faces opens their names in a sheet.
3. So far.
4. One open chapter, the latest at first, then Earlier chapters. Opening
   another closes the one before it.
5. Latest files.

The pause card opens as a sheet with its actions at the foot. Choosing
Publish together shows Undo for ten seconds. The answer records after the
hold even if the page closes. Targets are at least 44 px.

Each chapter (Now and each earlier checkpoint) and each object (record,
child task, file and proposal) carries a trailing More button (`⋯`, 44 × 44)
that opens a phone sheet listing every action the computer canvas offers on
it, each item at least 44 px tall.

```text
┌────────────────────────────────────┐
│ Now · Latest checkpoint       [⋯] │
│ Drafted FAQ and welcome email      │
│  • Decision record            [⋯] │
│  • Child task                 [⋯] │
├────────────────────────────────────┤
│ Earlier chapters      Newest first │
│ › Pulled refunds              [⋯] │
├────────────────────────────────────┤
│ Latest files                       │
│ [thumb] help-center.md · draft[⋯] │
│ ◌ Proposed Knowledge change   [⋯] │
└────────────────────────────────────┘
```

Stories in Storybook

- Task live view on a phone
- Open question on a phone
- Pin a task live view on a phone
- Task live view chapter menu on a phone
- Task live view object menu on a phone
