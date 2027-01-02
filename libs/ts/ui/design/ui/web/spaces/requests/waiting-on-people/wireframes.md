# Waiting on people

The Waiting on people screen's text wireframes, one state per heading. [Requests screens](../overview.md) explains the marks they use.

## Waiting on people, a space's full list

See all on the Overview's Waiting on people widget opens the
space's full list in a 400 px overlay side panel. The reader appears first,
then other people by name. Each row shows the request count and how many hold
up work. Names stay on one line with ellipsis. Opening a person shows their
requests and closes the previous person's list. Display beside Close offers
grouping, order, filters, and an age summary. On a phone, Display is in the
header menu. Viewers can read requests they cannot act on.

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
