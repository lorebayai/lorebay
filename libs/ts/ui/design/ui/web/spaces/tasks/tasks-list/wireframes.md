# Tasks list

The Tasks list screen's text wireframes, one state per heading. [Tasks screens](../overview.md) explains the marks they use.

## Tasks list

Crew launch’s tasks are grouped by whose move it is. Each row gives the task title, agent, one reason and state with its age. Open it for its key, sponsor, goal, deliverable and reported steps.

On a phone, the Tasks title takes its own row. When view choices are
available, they fill the next row in equal segments. The selected choice is
raised.

Stories in Storybook

- Tasks list
- Every group
- Tasks list on a phone
- Read-only space
- Worst case
- Live now Tasks panel
- Live now Tasks panel on a phone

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

When `To review` holds more than twenty tasks (either expanded from the normal list or opened from the `To review` group filter):

- Before expansion, the disclosure row reflects the full server count (`+ <total - 2> more` or `+ <total - 2> more, oldest first`).
- Expanding renders page 1 (the first 20 rows, including the two preview rows) above a group pager (`Previous`, status range such as `1–20 of 41`, and `Next`).
- Clicking `Next` loads the next slice while keeping the current page visible until the new rows arrive. Once all reviews are loaded, the heading wait age drops `or more`. Advancing to a short final page (1 or 2 rows) shows only that page's rows; `Previous` returns cleanly, `Show fewer` collapses back to page 1's first two rows, and changing the query resets to page 1.
- If loading the next page fails, an inline alert (`Couldn’t load more tasks.`) with `Try again` lets the reader retry without losing their current page.
- On a 375 px phone, the pager buttons use touch sizing and wrap without horizontal overflow.

Stories in Storybook

- More than twenty reviews
- More than twenty reviews on a phone
