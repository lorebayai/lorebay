# Personal namespace

The personal namespace screen's text wireframes while `personal_spaces` is not
released. [Catch-up screens](../overview.md) explains the marks they use.

## Inbox updates

Inside the app shell at `/<username>`, when `namespace_page` and `inbox` are
released and `personal_spaces` is not, the owner of the personal namespace sees
their Inbox updates in place of spaces. Rows use the Inbox's All tab row form:
unread dot gutter, actor and kind mark, sentence or title, context line (actor
note and state when present) and timestamp, grouped under sticky day headings.

Because Inbox actions are out of scope on this page, rows carry no mark-as-read
button, filter bar, tabs or decision pane. When the Inbox route is visible,
each row links to the Inbox's All tab, and when more than one page exists, the
list ends with a link to see all updates in the Inbox.

```text
┌──────────┬────────────────────────────────────────────────┐
│ Elena ▾  │ Elena Ortiz's org                              │
│          ├────────────────────────────────────────────────┤
│ Home     │ Inbox updates                                  │
│ Inbox 2  │                                                │
│ Feed     │ Today                                          │
│ Spaces • │ • [mark] New sign-in to your Lorebay    10:42  │
│ Agents   │          account                               │
│          │   [mark] Rowanfield removed you          9:15  │
│          │                                                │
│ (E) Elena│ See all in Inbox                               │
└──────────┴────────────────────────────────────────────────┘
```

Stories in Storybook:

- Inbox updates

## Inbox updates on a phone

The single-column app shell header sits above "Inbox updates" and the day
groups. Each row wraps its sentence to at most two lines with the dot and mark
aligned to the top and the timestamp at inline-end.

```text
┌───────────────────────────────┐
│ Elena Ortiz's org             │
├───────────────────────────────┤
│ Inbox updates                 │
│                               │
│ Today                         │
│ • [mark] New sign-in to your  │
│          Lorebay account 10:42│
│   [mark] Rowanfield removed   │
│          you             9:15 │
└───────────────────────────────┘
```

Stories in Storybook:

- Inbox updates on a phone

## No updates yet

When the owner has no Inbox updates, the page keeps its heading and renders an
empty state under "Inbox updates" ("No Inbox updates yet.").

Stories in Storybook:

- No updates yet
- No updates yet on a phone

## Another reader

Anyone other than the personal namespace's owner gets the generic unavailable
page drawn in [No access](../../../shell/not-found/wireframes.md#no-access-reads-the-same),
with no Inbox read. Where `namespace_page` or `inbox` is not released, the
page renders the link notice with no Inbox read.
