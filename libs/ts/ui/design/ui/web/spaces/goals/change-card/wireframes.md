# Change card

The Change card screen's text wireframes, one state per heading. [Goals screens](../overview.md) explains the marks they use.

## A change waiting for the owner

Review opens the change card from Waiting on you. The single attribution line
sits above the serif question (`Change “<goal>”?`), followed by large serif
dates, a two-line word-level redline for the changed check wording, the bare
quoted rationale, a hairline-framed effect line, and `See the goal ⌄` to
preview the resulting status and check pips. No internal keys or version
numbers appear. A reworded check takes approval on the web. An open card
flags a revision. The footer shows two equal actions (`Decline` first,
`Approve` last) with no redundant `Cancel` in read mode, and `Edit, then
approve` sits inside the header `⋯` menu. On a phone, the card opens as a bottom
sheet with `Decline` and `Approve` stacked main-first; choosing `Edit, then
approve` from `⋯` opens the deadline and wording in place, with `Approve with
your edits` and `Cancel` stacked at the foot.

Stories in Storybook

- A change waiting for the owner
- Revised change
- A change waiting for the owner, on a phone
- A change in its edit, on a phone

## A stale change

A change made against a version that another change replaced first
leaves Waiting on you. Its stale card has no approval.

Stories in Storybook

- A stale change
- A stale change on a phone
