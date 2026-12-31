# Review

The Review screen's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.


## Review view

One change at a time. On a computer, a column beside it lists the changes.
To review holds what waits on the reader, with how many they have seen. From
you, shown only when it has rows, holds every open change the reader or their
own agent proposed, a Rule change and a change written by hand too, for an
owner or admin as well, when it isn't waiting on them. One closed line, such as
"2 waiting on others", holds the changes the reader can also decide and counts
the rest.

The change opens under the entry's name in its folder's color: who wants to
change it and why, every changed paragraph in one band, what else the change
does, one line each with a warning when something breaks, then The whole
entry, closed, and Decline and Approve side by side. A decision opens the next
change. ⋯ in the head holds Edit first and Comments with their count. Decline
asks why in a dialog.

Opened by its
address, such a change shows whole to
anyone who can read the space, with no Approve, Decline or Take back: a Viewer
reads "Viewers can read this proposal.", and a Contributor on a Rule change
"An owner or admin decides this Rule change." Opening a row puts its change in
the pane; on a phone it takes the screen.

Stories in Storybook

- Review · Contributor
- Review · another’s Rule change
- Review · can also decide
- Review View

## Review, your own change

A reader who can't approve their change reads who can, and takes a change they
wrote back with Take back, which asks once. An agent's change is declined, never
taken back. An owner or admin decides their own change as any other, and may
take back one they wrote. A Viewer, and anyone in a held or archived space, is
offered no Take back, and no sentence asks for it.

| Change | The review says | Offers |
| --- | --- | --- |
| Written by hand | You proposed this, so an owner or admin approves it. | Take back |
| Your agent's | Your agent proposed this, so an owner or admin approves it. | Decline… |
| Out of date, written by hand | Needs redoing. The entry changed after you wrote this. Take it back and edit the entry again. | Take back |
| Out of date, your agent's | Needs redoing. The entry changed after this was written. Ask Quill to redo it, or decline it. | Decline… |
| Out of date, yours to decide | Needs redoing. The entry changed after this was written, so it can't be approved. | Decline… |
| A reversal that no longer fits | The entry changed since, so this can't be undone here. Edit the entry, or dismiss this. | Dismiss |

Decline… shows where the server offers it, and without it the sentence stops at
asking for a redo. An out-of-date change keeps its text readable. Someone else's
stands under You can also decide, never under Waiting on you, and its request
stays in the Inbox with the same line.

Taking a change back shows Withdrawn at once. In the Inbox it closes the record,
says "You took this change back." above the list and moves focus to the Inbox
heading. A refusal is said on the page, above the list in the Inbox, and focus
moves to the heading.

Stories in Storybook

- Review · your own change
- Review · your own change needs redoing
- Review · your agent’s change needs redoing
- Review · out of date
- Review · a reversal that no longer fits

## Review, nothing waiting

"Nothing waits on you" shows only when nothing waits on the reader. With no
open change, Review shows the seal, that title, one line and Back to
Knowledge, which spans the width on a phone. When other changes are still open,
their rows or count stay below, and on a phone Back to Knowledge moves above
the page title.

```text
┌ Review ──────────────────────────────────────────────────┐
│                         (seal)                           │
│                  Nothing waits on you                    │
│  Knowledge changes your agents propose show up here for  │
│  your review.                                            │
│               [ Back to Knowledge ]                      │
└──────────────────────────────────────────────────────────┘
```

Stories in Storybook

- Review · nothing waiting
- Review · nothing waiting on a phone

## Review, one task's batch

Elena Ortiz reviews Quill's proposed changes to Crew plan limits. Each change
of the batch has its own row and shows alone, as in the Review view. A new
entry reads as plain text and a change shows its changed paragraphs. A Rule
change, and one that changes more than 200 words, is shown whole. Where the
page offers Approve all, it stands under the column and unlocks when the applicable changes are viewed. A request opened by
its address steps through its changes with Previous change and Next change.
A Contributor's own party's changes offer Decline. A Rule change that can't
be approved says so beside Decline. A Rule approval shows the whole difference
of the revision at the step-up confirmation. Comments, in ⋯, opens the
proposal's [Comments](../../../shell/comments/wireframes.md#comments-on-a-proposal).

Stories in Storybook

- Review, one task's batch
- Review · own party
- Review · partly stale, one declined
- Rule change · confirmation
- Crew plan limits review
- Rule review
- Rule Confirm

## Phone, one proposal

Review shows one change at a time, with its place in a batch, such as
"2 of 3", on top. Under it come the band, what breaks and the two buttons,
Approve first. Why, the other effects and the whole entry sit behind one
closed line under the buttons. The last change opens the end of the batch.

Stories in Storybook

- Phone, one proposal
- Review Crew Phone
- Rule Confirm Phone

## Phone, the end of a batch

The screen after the last change, headed All seen once every change is viewed,
lists each change with its outcome and opens any of them. Where the page offers
Approve all, it also gives each change's viewed state, and Approve all unlocks
once every applicable change is viewed.

Stories in Storybook

- Phone, the end of a batch
- R-34 · 3 of 3 viewed
- End Of Batch Phone

## Decided proposal

A decided proposal keeps its thread on the decision record,
opened from ⋯ beside Review complete and its outcome. Space members read it, comment
and reply; a Viewer reads it with the composer's Viewer line. Deciding
with Comments open leaves the thread open.

Stories in Storybook

- Decided proposal ·
  Phone
- Declined with Comments open ·
  Phone
- Approved, Viewer ·
  Phone

## A batch with decisions made in chat

The opened change shows its own decision channel. For a reply relayed by
an agent, it shows the reply in full and offers **Not me** to the person the
agent spoke for. A reader of someone else's decision can read the reply.
On a phone these details sit in the opened change.

Stories in Storybook

- A batch with decisions made in chat
- A batch with decisions made in chat on a phone
- A batch read by someone else
- A batch read by someone else on a phone

## Erased proposal

An erased proposal keeps who proposed it and its decision
record, headed Change erased by the person who erased it and the date.
Its text, rationale and difference are gone, and so are its comments and
replies, with no Comments and no composer.

Stories in Storybook

- Erased proposal ·
  Phone

## Withdrawn batch with a recorded decline

The request keeps its withdrawal reason. Each change starts with its title and what happened to it. A recorded decline retains the reviewer’s name when supplied and the reason. A taken-back decision is marked as taken back.
