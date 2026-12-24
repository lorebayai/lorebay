# Review

The Review screen's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.


## Review view

The space's open changes grouped by batch or folder. Waiting on you
comes first, then You can also decide and From your agents, which holds
what the reader or their own agent proposed, for an owner or admin too.
Other open changes appear as a count. Ages are in words, with a count bar on a
phone. Opening a row puts its review in the pane.

Stories in Storybook

- Review · by folder
- Review · Contributor
- Review · can also decide
- Review View

## Review, nothing waiting

With no open change, Review shows the seal, "Nothing waits on you", one
line and, on a computer, Back to Knowledge. A phone has Back to Knowledge
above the title instead.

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

Elena Ortiz reviews Quill's proposed changes to Crew plan limits.
The header says where the changes go, who proposed them and when. Each
change shows what deciding it needs: why, what approving does besides
changing the text, and the text. A new entry reads as plain text, a change
folds its unchanged parts and a Rule change is shown whole. Details, closed
at first, holds the key and path, the version the change was written for,
similar entries, the full placement and the preview as approved. Where the
page offers Approve all, it unlocks when the applicable changes are viewed.
A Contributor's own party's changes offer Decline. A Rule change that can't
be approved says so beside Decline. A Rule approval shows the whole
difference of the revision at the step-up confirmation. Comments, below a
single change or a batch's rationale, opens the proposal's
[Comments](../../../shell/comments/wireframes.md#comments-on-a-proposal).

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
"1 of 3". The foot keeps the available decisions and the next change in
reach. The last change opens the end of the batch.

Stories in Storybook

- Phone, one proposal
- Review Crew Phone
- Rule Confirm Phone

## Phone, the end of a batch

The screen after the last change lists each change with its outcome and
opens any of them. Where the page offers Approve all, it also gives each
change's viewed state, and Approve all unlocks once every applicable change
is viewed.

Stories in Storybook

- Phone, the end of a batch
- R-34 · 3 of 3 viewed
- End Of Batch Phone

## Decided proposal

A decided proposal keeps its thread on the decision record,
beside Review complete and its outcome. Space members read it, comment
and reply; a Viewer reads it with the composer's Viewer line. Deciding
with Comments open leaves the thread open.

Stories in Storybook

- Decided proposal ·
  Phone
- Declined with Comments open ·
  Phone
- Approved, Viewer ·
  Phone

## Erased proposal

An erased proposal keeps who proposed it and its decision
record, headed Change erased by the person who erased it and the date.
Its text, rationale and difference are gone, and so are its comments and
replies, with no Comments and no composer.

Stories in Storybook

- Erased proposal ·
  Phone
