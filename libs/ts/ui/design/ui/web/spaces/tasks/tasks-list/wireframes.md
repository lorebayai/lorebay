# Tasks list

The Tasks list screen's text wireframes, one state per heading. [Tasks screens](../overview.md) explains the marks they use.

## Tasks list

One raised white sheet, centered up to 1120 px on desktop (flat rows on a phone).
Each row sits on one line: an 18 px mark, the title (keeping at least 45% on
desktop and ending with `…`), optional facts toggled on in **Display** (dropped
from the end when narrow, never hiding the reason), the short reason and wait
age once over a day, and a 24 px agent square with its tool badge on desktop
(tooltip `"{agent}, {tool}"`; people use a circular face).

Always in these five groups, in order:

- **Waiting on you** (fixed 36 px `surface-sunken` band, orange count pill):
  reader's open questions, approvals and results.
- **Needs a look** (fixed 36 px `surface-sunken` band, no count): failed first
  (danger-red failure text), then blocked, quiet, returned, and tasks waiting
  on someone else.
- **Working** (fixed 36 px `surface-sunken` band, no count): green static mark,
  no state words.
- **Planned N** (closed disclosure row): unblocked planned tasks.
- **Done N** (closed disclosure row): shown when **Done and canceled** is on,
  when unopened results exist, when filtered or searched explicitly, or when the
  space has only finished tasks.

Desktop title row: `Tasks`, **Display** (280 px popover, `primary-subtle` when
changed), and quiet **New task** button (opens a 560 px copy sheet with no
agent picker; hidden for viewers and read-only spaces). Search and Filters sit
under the title only past 20 rows (`WEB__LISTS__SEARCH_AFTER`) or when
narrowed, and stay visible while clearing.

Phone: no heading under the space tabs; `⋯` (**List options**) in the space
top bar opens **New task**, **Board** (when released), and **Display** (bottom
sheet with Sort, **Also show** radio, **Done and canceled** switch, and Reset).
Rows are 56 px flat lines with no avatar and no buttons; an **Also show** fact
appears only in rows without a word.

Stories in Storybook

- Tasks list
- Every group
- One group
- One group on a phone
- Tasks list on a phone
- Large text on a phone
- Read-only space
- Worst case
- Worst case on a phone

## Finished, not opened

An unopened finished result stays visible under **Done**, past the days Done
otherwise keeps it, even when **Done and canceled** is off. Past the first
page, **More in the Inbox** leads to the rest.

Stories in Storybook

- Finished, not opened
- Finished, not opened on a phone

## Empty, no match, and load error

Centered 112 px seal, title, one line, and one button. No page title when the
space has no tasks or failed to load; the search and filter bar stay on no
match.

- Empty: **No tasks yet**, **Agents add tasks as they work.**, **New task**
  (or **Connect your AI**; none for viewers).
- No match: **Nothing found for “{query}”** / **Try another word.** /
  **Clear search** (or filter wording when filtered).
- Error: **Tasks didn’t load**, **Your tasks are safe.**, **Load again**.

Stories in Storybook

- Tasks list, empty
- Tasks list, empty on a phone
- Empty Connect
- Empty · Viewer
- No matching tasks
- No matching tasks on a phone
- Tasks didn’t load
- Tasks didn’t load on a phone
