# Goals list

The Goals list screen's text wireframes, one state per heading. [Goals screens](../overview.md) explains the marks they use.

## Goals list

Crew launch’s Goals list sits inside one centered 1120px raised sheet with no
state groups, no side panel and no goal keys. The title row holds Goals,
Display and New goal. Rows run by urgency: waiting on the reader, late, off
track or blocked, at risk, then by deadline (undated and repeating last).
Finished goals stay hidden until Achieved and stopped is switched on in
Display. When every goal is finished, a centered seal and Show them offer
the same switch.

Each 56px row shows the title, optional switched-on facts (Owner, Last change),
status words when something waits or is wrong ("Waiting on you" with an orange
dot beside "Off track" in red; "Blocked", "At risk", "Proposed" and "Waiting on
`<name>`" with a gray dot), a 200px segmented check bar (or the last 8 periods
for repeating goals), and the deadline (replaced by red "3 days late" when
overdue, or cadence such as "Weekly" for repeating goals). Clicking a row opens
its goal page. Search and filters appear once a space has more than 20 goals,
or while a query or filter is already active.
The Owner filter offers search when there are more than ten owners.

Display holds View (List, Timeline), Sort (Most urgent, Nearest deadline), Show
(Owner, Last change, Achieved and stopped) and Reset when changed.

Stories in Storybook

- Goals list
- Display open
- Owner and Last change
- Achieved and stopped
- Only finished
- Read-only space
- Loading
- Offline
- Not found
- No access
- Worst case
- Owner search in a large space

## Goals list on a phone

Flat two-line rows with no sheet chrome and no bottom dock button. The top line
shows the title and one word ("Waiting on you" wins over "Off track" while the
bar's red part still shows the failure). The bottom line shows the full-width
check bar and the date (or red days late, or cadence). New goal, Timeline or
List, and Display sit in the header ⋯ menu. Display holds Sort, Also show
(Nothing, Owner, Last change) and the Achieved and stopped switch.

Stories in Storybook

- Goals list on a phone
- Display open on a phone
- Owner and Last change on a phone
- Achieved and stopped on a phone
- Only finished on a phone
- Read-only space on a phone
- Loading on a phone
- Offline on a phone
- Not found on a phone
- No access on a phone
- Worst case on a phone
- Owner search in a large space on a phone
- Large text on a phone

## Goals, empty

A centered 112px seal, "No goals yet", one line and "New goal" for writers (no
button for viewers). No page title and no Display button.

Stories in Storybook

- Goals, empty
- Goals, empty on a phone
- Empty for a Viewer
- Empty for a Viewer on a phone

## Goals timeline

One raised sheet with a month header and a vertical Today line. Each row shows
the goal name once at the start with a small check bar beside it (empty for
repeating goals), no keys, and one plain time bar in the track (red when off
track or late, dashed extension to Today when late, period squares for
repeating goals, empty track for undated goals). Every goal the list shows is
on the timeline. The date and status words sit at the end of the bar (flipping
before it when space runs out). Clicking a row opens its goal page.

Stories in Storybook

- Goals timeline

## Goals timeline on a phone

A full-width List / Timeline segmented control stands above date-first flat
rows with no axis. Late goals come first, then by deadline, undated, and
repeating goals last with a repeat icon. Each row stacks day over month at the
start, the title and one word on top, and the full-width check bar below.

Stories in Storybook

- Goals timeline on a phone

## Goals, no match

Keeps the Goals title row and the search field with the current word. Below sits
a centered 112px seal, "Nothing found for “`<word>`”", "Try another word." and
"Clear search" (or the filter variant with "Clear filters").

Stories in Storybook

- No matching goals
- No matching goals on a phone

## Goals, can't load

A centered 112px seal, "Goals didn’t load", "Your goals are safe." and
"Load again". No page title and no Display button.

Stories in Storybook

- Goals, can't load
- Goals, can't load on a phone
