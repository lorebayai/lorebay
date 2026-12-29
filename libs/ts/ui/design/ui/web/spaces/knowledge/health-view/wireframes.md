# Health view

The Health view screen's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.

## Health view

Centered at the 880px list width. The flagged entries list comes first, ranked
by agents' reads, with the counts directly above it as a single filter control
(`All`, `Changes waiting`, `Broken links`, `Review date passed`, plus non-zero
drift flags behind `More` for Owners, Admins and Contributors). Viewers see
neither drift flags nor `More` nor any hint anything is hidden.

Each row shows the entry title and its most severe flag reason in words. Extra
permitted flags sit behind a `+{n}` disclosure that opens in place by click,
touch or keyboard. Agent reads stand at the row's end on a computer and are
omitted on a phone. Phone rows are one title line plus the reason, with no
action button in a row, and one filter button opening a sheet.

`By folder` and `Changes waiting` wait ages sit below the list in closed
sections (`FoldRow`) on both computer and phone, each carrying its one key
number in the title. Picking a folder narrows the list.

Bulk `Mark up to date` works under `Review date passed` and `Changed since
marked up to date` only on rows with `can_mark`, showing the action bar only
once something is selected. On a phone, selection starts from the page's `⋯`
menu. When nothing is flagged and no proposals wait, the page centers a seal,
title, one line and `Back to Knowledge`. When a filter matches nothing, it says
so and offers `Show all`.

Stories in Storybook

- Health view
- Health view on a phone
- Health · review date passed
- Health · viewer
- Health · no flags
- Health · no flags on a phone
- Health · filtered empty
- Health · waits only
