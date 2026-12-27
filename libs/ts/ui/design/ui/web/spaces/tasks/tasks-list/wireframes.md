# Tasks list

The Tasks list screen's text wireframes, one state per heading. [Tasks screens](../overview.md) explains the marks they use.

## Tasks list

Crew launch’s tasks are grouped by whose move it is. Each row gives the task title, agent, one reason and state with its age. Open it for its key, sponsor, goal, deliverable and reported steps.

While every group fits one page, the list has no search, filters or counts
beside the group headings, unless the address holds one, and a Canceled line
with its count ends it. While every task waiting on people waits on the
reader, the group reads Waiting on you.

The For filter searches the space's people by name, and two people with one
name also show their usernames.

On a phone, the Tasks title takes its own row. When view choices are
available, they fill the next row in equal segments. The selected choice is
raised. Each openable row shows its title, one line naming the agent and
reason, and state with its age, with no leading agent tile. Folded result
rows drop the tile and checked count; both are on the task page.

Stories in Storybook

- Tasks list
- Every group
- Tasks list on a phone
- Large text on a phone
- Read-only space
- Worst case
- Worst case on a phone
- Live now Tasks panel
- Live now Tasks panel on a phone

## Finished, not opened

A finished task whose result the reader hasn't opened stays in view under
Done, past the days Done otherwise keeps it, and folds in once opened. While
one of them is older than those days, Done shows no count and the rest fold
under More done. Past twenty, More in the Inbox leads to the rest.

Stories in Storybook

- Finished, not opened
- Finished, not opened on a phone

## Sub-tasks

A task planned under another task of the list sits under its parent, behind a
line such as “3 sub-tasks”, closed until opened. One waiting on a person, to
review, failed or quiet, or returned stays in its own group, as does a finished
one the reader hasn't opened, and no row moves into a group folded further than
its own.

Stories in Storybook

- Sub-tasks
- Sub-tasks on a phone

## Tasks list, empty

Agents add tasks as they work. Readers who may start one get a prompt or the connect step for their tool.

Stories in Storybook

- Tasks list, empty
- Tasks list, empty · phone
- Empty Connect
- Empty · Viewer

## To review and Returned

When a space has tasks in `To review` and `Returned`, each group keeps its server order and server count.

- The `To review` heading pairs the group count with the oldest loaded request age (`· oldest 5 days`). When more reviews remain on the server and the first loaded row is not proven by ID to be waiting on someone else, the heading qualifies the age (`· oldest 5 days or more`). When no loaded review has a valid request timestamp, only the count appears.
- The first two review rows stay visible directly. Any remaining reviews stay collapsed behind a disclosure row reading `+ <N> more` when reviewers differ or might differ on later pages, or `+ <N> more, oldest first` when every loaded review shares one queue (or when a non-reader request is proven first by ID). Expanding reveals the remaining rows; `Show fewer` collapses them back to two and returns focus cleanly.
- Each `To review` row shows the review status line (`review_words`, falling back to `state_reason`), state `To review`, and the request's wait age. Each `Returned` row shows `Returned` and `review_reason` (falling back to `state_reason`), wrapping the reason in the row (and keeping it in full on the record) without inventing a reviewer name or return time when absent on summaries.
- Selecting any row opens its detail panel (`Back` closes it on a phone). On a 375 px phone, rows and disclosure actions stack cleanly with touch-sized targets and no horizontal scroll.

Stories in Storybook

- To review and Returned
- To review and Returned on a phone
- To review, single queue
- To review, single queue on a phone
- Long returned reason
- Long returned reason on a phone

## More than twenty reviews

Once a group takes more than one page, search and a count strip head the
list. The strip opens with the preset menu, Active by default with Done and
Canceled, followed by each other group's full count; a count shows only its
group.

When `To review` holds more than twenty tasks (either expanded from the normal list or opened from the `To review` group filter):

- Before expansion, the disclosure row reflects the full server count (`+ <total - 2> more` or `+ <total - 2> more, oldest first`).
- Expanding renders page 1 (the first 20 rows, including the two preview rows) above a group pager (`Previous`, status range such as `1–20 of 41`, and `Next`).
- Clicking `Next` loads the next slice while keeping the current page visible until the new rows arrive. Once all reviews are loaded, the heading wait age drops `or more`. Advancing to a short final page (1 or 2 rows) shows only that page's rows; `Previous` returns cleanly, `Show fewer` collapses back to page 1's first two rows, and changing the query resets to page 1.
- If loading the next page fails, an inline alert (`Couldn’t load more tasks.`) with `Try again` lets the reader retry without losing their current page.
- On a 375 px phone, the pager buttons use touch sizing and wrap without horizontal overflow.

Stories in Storybook

- More than twenty reviews
- More than twenty reviews on a phone
