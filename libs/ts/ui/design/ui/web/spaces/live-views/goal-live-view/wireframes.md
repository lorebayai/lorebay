# Goal live view

The Goal live view screen's text wireframes, one state per heading. [Live views screens](../overview.md) explains the marks they use.

## Goal live view

Elena Ortiz follows Crew launch. Waiting on you opens Tide's print
payment, Harbor's send-date question and the Crew FAQ and emails
review. The road passes through the chapters to Now, Next and the finish.
Pursuit and plan gives Harbor's sponsor, the owner, the update due date
and the plan revision. Since you looked shows where `seen_state` is
released, and the margin's quick cards and canvas pins, and Comments, where
`quick_cards` and `canvas` are.

Stories in Storybook

- Goal live view
- Send-date question with chat hint
- Send-date question with chat hint · phone
- Pin a goal live view

## Overview zoom

The whole road for Crew launch, from the start to the pier. Chapters
show their headline and tally. An Earlier chapters count opens Outline
when the oldest stations run out of room.

Stories in Storybook

- Overview zoom
- Overview zoom on a phone

## A task opened from the goal

Help center page opens beside Crew launch at its live chapter.
Previous and Next move through its neighboring tasks. Open task follows
its address. Closing the task returns to the goal at the same place.

Stories in Storybook

- Task opened from the goal
- Task opened from the goal on a phone

## Plan region at 200 tasks

Crew launch's Plan groups 200 tasks by milestone. Proportion bars
show their states and counts open the filtered Tasks list. Live and
exception rows open their own records.

Stories in Storybook

- Plan at 200 tasks
- Plan at 200 tasks on a phone

## Standing goal live view

G-5 keeps refunds under 48 hours. Rhythm runs under the header. Each station
names its week and shows its task tally and reported spend. Now gives the
current week's work, spend and budget. The road runs to the end of the
current period and continues into the next week.

- Standing goal live view

## Standing goal with fourteen periods

The road keeps the latest eight periods. History opens the six earlier
periods.

- Standing goal with fourteen periods

## Standing goal History

History opens beside the road or in a sheet on a phone. Each row shows the
update's headline, the week and its reported spend. A row opens that period.

- Standing goal History

## Dropped standing goal

The last period closes and the road ends. The header says the goal was
dropped and gives the date.

- Dropped standing goal

## Reopened standing goal

The road continues from the closed period into a new chapter. The header
shows the goal's health and when its new chapter began.

- Reopened standing goal

## Standing goal Outline

The upright road passes through the previous period and Now to the current
period's boundary. Earlier chapters follow.

- Standing goal Outline

## Standing goal Outline on a phone

At enlarged text the header puts the status reason on its own row and
the More periods button wraps.

- Standing goal Outline on a phone

## Standing goal catch-up after 13 days

Since you looked gives the updates, plan revision, results and the missed
week. Step through opens the changes and the exception. Since you looked
shows where `seen_state` is released.

- Standing goal catch-up after 13 days

## Standing goal catch-up with missing update open

Week 10 opens in its period panel. It shows that the update and reported
spend are missing and that no report ran.

- Standing goal catch-up with missing update open

## Standing goal period grid

G-5 ↻ as a grid of periods against its checks and the tasks it runs each
period, with identical held weeks folded, under the same header and Rhythm
line as its road.

```text
Goals › G-5 › Live view                 Copy link · Outline | Canvas · Pause live view · Comments 0
G-5 ↻ Keep refunds under 48 h        ✓ On track · ◐●○ · week 12 of weekly · Spend $41 of $60 this week  ›
Harbor (Claude) for Sam · working on G-5 since Sep 1 · Owned by Dana · ▸ More
Rhythm  held 9 of 11 periods · wk 8 failed · wk 10 update missing, no report run · spend 90% of this week's pace
Since you looked 13 d ago  2 updates · 1 plan revision · 14 results · wk 10 missed  [ Step through ]  Mark all seen
Periods  ■■■■■■■╳■░■ ▌12 now · 2 h ago · update due Nov 23     ▴ you were here     Zoom  Overview · Chapters · Detail     (Sam) here
┌──────────────┬────────────┬─────────────┬─────────┬─────────┬─────────┬──────────────────────────────┐
│              │ wk 1–7     │ wk 8        │ wk 9    │ wk 10   │ wk 11   │ 12 now · since Nov 17        │
│ SPINE        │ held ×7    │ failed      │ held    │ update  │ held    │ "Drafting the weekly report" │
│              │ $38–55/wk  │ $71 over    │ $52     │ missing │ $57     │ $41 so far                   │
├──────────────┼────────────┼─────────────┼─────────┼─────────┼─────────┼──────────────────────────────┤
│ C-1 Median   │ ● ×7       │ ✕ 61 h      │ ● 40 h  │ ● 44 h  │ ● 41 h  │ ◐ 39 h so far · Harbor       │
│   under 48 h │            │             │         │         │         │                              │
│ C-2 Over-cap │ ● ×7       │ ●           │ ●       │ ●       │ ●       │ ● Dana checked this · Nov 18 │
│   approved   │            │             │         │         │         │                              │
│ C-3 Report   │ ● ×7       │ ●           │ ●       │ ○       │ ●       │ ○ due Nov 23                 │
│   sent       │            │             │         │         │         │                              │
├──────────────┼────────────┼─────────────┼─────────┼─────────┼─────────┼──────────────────────────────┤
│ Daily batch  │ 35 runs    │ 5 · 2 failed│ 5       │ 5       │ 5       │ ▮▮ ▌T-311 ▭▭▭                │
│ Weekly report│ 7          │ 1           │ 1       │ 0 runs  │ 1       │ ▌T-315 Report wk 12          │
│ One-off      │ 4          │ 1           │         │         │         │ ▭ T-318 Fix the CSV export   │
├──────────────┼────────────┼─────────────┼─────────┼─────────┼─────────┼──────────────────────────────┤
│ ASKED &      │ 4 decisions│ 2 decisions │ 1       │         │ 1       │ R-30 (Dana) Ask before:      │
│ DECIDED      │ 2 dead ends│ 1 dead end  │         │         │         │   a $720 refund · 1 h        │
│              │            │ Pull Friday │         │         │         │ Skip Sunday batches          │
│              │            │ batches     │         │         │         │   ⊣ hourly: "no new orders"  │
└──────────────┴────────────┴─────────────┴─────────┴─────────┴─────────┴──────────────────────────────┘
```

## Catch-up briefs

Since you looked stays under the existing header. Step through opens
the reader’s requests, changed chapters and exceptions in that order,
one at a time. If no goal update arrived since the reader looked, the
brief gives the counts since. Catch-up briefs show where `seen_state` is
released.

- Since you looked
- Waiting on you
- Changed chapter
- Exception
- No update since
- All seen

## Goal live view on a phone

Elena Ortiz sees the Waiting on you bar, the Crew launch header and
the upright road. The pier ends the road and Earlier chapters follow as
their own list. Decisions open in focused views.

Stories in Storybook

- Goal live view on a phone
- Pin a goal live view on a phone

## Live section on a goal's page

Crew launch's full live view, reached from Working or Open live view on the
goal's page. Each chapter marker shows its headline and dates on hover or
focus and opens the chapter’s existing records.

- Current chapter
- An older chapter opened
- An older chapter opened on a phone
