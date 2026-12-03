# Goals list

The Goals list screen's text wireframes, one state per heading. [Goals screens](../overview.md) explains the marks they use.

## Goals list

Crew launch’s Goals list shows owner, title, health, one reason and the checks passed. The opened record holds the goal key, spend and budget, pursuing agent and update age. Choosing a goal opens its side panel, with Open the goal leading to its page.

Waiting on people keeps the reader's own proposed goals in view.
Other people's proposed goals share a collapsed line with their count and
check pips. Opening the line shows their goal rows.

Stories in Storybook

- Goals list
- Waiting on people
- Worst first
- Read-only space
- Worst case

## Goals list on a phone

The same rows fit three lines. The opened record holds its actions, with New goal at the foot of the list when the reader may create one.

Stories in Storybook

- Goals list on a phone
- Waiting on people · phone
- Worst first · phone

## Goals, empty

A new space tells the reader who brings goals here and offers New goal when the reader may create one.

Stories in Storybook

- Goals, empty
- Goals, empty · phone
- Empty for a Viewer

## Goals timeline

Finite goals as bars from start to deadline, with a current-day line through
all of them; standing goals sit in the Ongoing lane with their period
strips (■ held, ╳ failed). The view says which goals it leaves out.

```text
┌ Goals · Annual plans ─────────────────────────────────────────────────────────── List | Timeline ┐
│                           Nov 3        today ┊             Dec 15                                │
│ ! G-1 Launch plan         ▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬┊▬▬▬▬▬▬▬▬▬ Dec 5                                    │
│ ‖ G-2 Partner launch                ▬▬▬▬▬▬▬▬▬┊▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬ Dec 15                       │
│ ✕ G-4 Partner onboarding  ▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬   ┊ 3 d past deadline                                 │
│ ? G-3 Vendor payments     ▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬┊▬▬▬▬▬▬ Dec 1                                       │
│ ! G-6 Help center refresh           ▬▬▬▬▬▬▬▬▬┊▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬ Dec 12                           │
│ ✓ G-8 Partner FAQ               ▬▬▬▬▬▬▬▬▬▬▬▬▬┊▬▬▬▬ Nov 29                                        │
│ ONGOING                                                                                          │
│ ✓ G-5 ↻ Keep refunds under 48 h   ■■■■■■╳■ weekly                                                │
│ Not shown: 1 proposed goal · 2 finished goals                                                    │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```
