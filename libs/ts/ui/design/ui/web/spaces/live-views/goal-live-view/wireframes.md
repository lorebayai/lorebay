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

G-5 Keep refunds under 48 h as a grid of periods against its spine, its
checks, the tasks it runs each period and what was asked and decided, under
the same header and Rhythm line as its road. Grid is the third choice in the
header's switch, on a phone too. Quiet held weeks fold, as wk 1–7 does; week
8's failed check, failed batches and spend over budget and week 10's missing
report break out. The Periods line shows each period above the grid, and its
words alone when the periods don't fit. On a phone the periods list newest
first. The desktop grid and Show as table on the phone list provide the
period range and details for the Periods line.

On a phone, More sits beside the title. Canvas, Outline, and Grid share
the full row below it in equal segments. Show N earlier weeks follows
the newest weeks. It reveals the earlier weeks above the same control,
which then reads Show fewer.

Show as table opens the desktop period table below the phone list.
An overflowing table opens at its trailing end, with the current
period in view. Row labels stay pinned while they fit within half
the available width.

Stories in Storybook

- Standing goal period grid
- Standing goal period grid on a phone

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

Each chapter (previous, Now and each earlier chapter), each object inside a
chapter (task, decision, dead end, check and result) and each Next step
carries a trailing More button (`⋯`, 44 × 44) that opens a phone sheet with
every action the computer canvas offers on it, each item at least 44 px tall.

```text
┌────────────────────────────────────┐
│ › Previous chapter            [⋯] │
│ ● Now · Crew launch           [⋯] │
│   • Help center page          [⋯] │
│ Next                               │
│   ○ Check plan limits again   [⋯] │
│ [Finish pier]                      │
├────────────────────────────────────┤
│ Earlier chapters                   │
│ › Kickoff                     [⋯] │
└────────────────────────────────────┘
```

Stories in Storybook

- Goal live view on a phone
- Pin a goal live view on a phone
- Goal live view chapter menu on a phone
- Goal live view object menu on a phone

## Live section on a goal's page

Crew launch's full live view, reached from Working or Open live view on the
goal's page. Each chapter marker shows its headline and dates on hover or
focus and opens the chapter’s existing records.

- Current chapter
- An older chapter opened
- An older chapter opened on a phone
