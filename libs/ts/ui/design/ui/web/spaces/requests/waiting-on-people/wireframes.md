# Waiting on people

The Waiting on people screen's text wireframes, one state per heading. [Requests screens](../overview.md) explains the marks they use.

## Waiting on people, a space's full list

See all on the Overview's Waiting on people widget opens the
space's list in a 400 px overlay side panel. It opens as one row per person,
closed: "You" first, then names in order, never by count or age. A row gives
the count, and how many of them hold up work. Opening a row shows that
person's requests in place, longest wait first, with the wait at the end once
over a day. Names and questions stay on one line with an ellipsis. Viewers see
the list without actions.

Display, beside the close cross, holds grouping (person, kind or goal), order,
age and filters. Grouped by kind or goal, every request shows under its
heading. With age on, the list starts with the oldest wait in words.

On a phone the people come first, and opening one shows only their requests,
with Back to people. Display sits behind ⋯.

```text
┌ Waiting on people ─────────────────────────────── ⚙  × ┐
│ (EO) You                           4, 2 hold up work ˅ │
│ (MC) Miles Carter                  3, 1 holds up work ˄ │
│   [H] Should the Fleet email name the support…  1 day  │
│       Harbor, holds up work                            │
│   [S] Which photo leads the Fleet page?                │
│       Scout                                            │
│ (PN) Priya Nair                                    2 ˅ │
└────────────────────────────────────────────────────────┘
```

Stories in Storybook

- Waiting on people
- Waiting on people, one person open
- Waiting on people on a phone

## Nothing waiting on people

When nothing in the space waits on anyone, the list leaves out Display. The
seal, "No requests waiting" and one line sit under the panel's title, with no
button. Asked by you reads the same with "Nothing you asked is waiting".

```text
┌ Waiting on people ───────────────────────────────────────┐
│                         (seal)                           │
│                  No requests waiting                     │
│ Requests agents send to people in this space show up here│
└──────────────────────────────────────────────────────────┘
```

Stories in Storybook

- Nothing waiting on people
- Nothing waiting on people on a phone
- Nothing asked by you
- Nothing asked by you · phone
