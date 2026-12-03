# Widgets

The Widgets screen's text wireframes, one state per heading. [Tasks screens](../overview.md) explains the marks they use.

## At work now

The Overview widget at size M: the agents working in the space, grouped by
whose move it is, each with its latest headline in its own words.

Stories: At work now, and on a phone.

## At work now, after a first join

The same widget in a new space. For 24 hours after it joins, an agent with
no task yet leads as "Harbor joined · no task yet"; with no agent joined,
the widget is one line.

Stories: First join,
first join on a phone,
no agents joined,
no agents joined on a phone,
idle after 24 hours
and idle after 24 hours on a phone.

## Returned and failed, your agents

The widget on My agents at size M: each of the reader's agents' last 30
days as a bar beside its own 30 days before, with the counts printed, A–Z
and never ranked.

```text
┌ Returned and failed · 30 days, beside the 30 before ─────────────────┐
│ ◆ Juno   now     0                                                   │
│          before  –                                                   │
│ ◆ Pixel  now     ▮▮▮▮ 4   2 returned · 1 declined · 1 failed         │
│          before  ▮ 1                                                 │
│ ◆ Quill  now     ▮▮▮ 3    2 returned · 1 canceled                    │
│          before  ▮▮▮▮ 4                                              │
│ Each agent beside its own 30 days before, A–Z                        │
└─────────────────────────────────────────────────────────── See all › ┘
```

## Returned and failed, a space

The widget on a space's Overview at size M: per goal, its failed checks,
returned and declined results and failed tasks of the last 30 days as one
bar beside the bar of the 30 days before, with the counts printed.

Stories: Returned and failed, a space, and on a phone.
