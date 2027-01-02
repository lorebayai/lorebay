# Waiting on people

The Waiting on people screen's text wireframes, one state per heading. [Requests screens](../overview.md) explains the marks they use.

## Waiting on people, a space's full list

See all on the Overview's Waiting on people widget opens the
space's full list in a 400 px overlay side panel. The reader's own requests
come first, then other people by name (never ranked by count or age). Names
stay on one line with ellipsis. The rest group by kind and sort by age, or
group by person in name order. Viewers see the list without actions.

Stories in Storybook

- Waiting on people
- Waiting on people on a phone

## Nothing waiting on people

When nothing in the space waits on anyone, the list leaves out its
summary and filters. The seal, "No requests waiting" and one line sit under
the panel's title, with no button. Asked by you reads the same with
"Nothing you asked is waiting".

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
