# Entry page

The Entry page screen's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.

## Entry page

Under the summary, the Byline shows the approver, or the writer of a version written directly. Details holds aggregate agent reads when returned, the review date (with set/clear for Owners and Admins), who wrote the version and for whom, who approved it and how, who marked it up to date (including `relayed by` and `Not me` for the recorded person), and the owner/admin explanation for an own-party Contributor. A way of approving that isn't known is left out.

Returned flags appear on one line under the Byline with the most severe reason in words and additional flags behind `+N more` (a waiting change combines its count with the waiting line and review link so it is announced once). Overdue review dates draw neutral gray and show `Mark up to date` only while the flag asks for it and `can_mark` is true; otherwise `Mark up to date` sits in `⋯`. An own-party Contributor sees why they may not mark it up to date in Details and on an overdue line without a dead button. A relayed mark offers a quiet one-line notice with `Not me` for the recorded person.

Stories in Storybook

- Entry page
- Entry page on a phone
- Entry provenance
- Entry with two flags
- Entry with two flags on a phone
- Overdue review date · own-party Contributor
- Review date in Details
- Relayed mark · Not me
- Attached file
- Pin a Knowledge entry
- Pin a Knowledge entry on a phone
- A file in an open proposal
- A file in an open proposal on a phone

## A change waiting on the entry

The line above the entry says a change is waiting for review. Someone who may
approve one gets Review, which opens the entry with the request, or Review when
several wait. Whoever sent it, or whose agent did, gets See your change. Anyone
else, a Viewer always, gets the line alone.

Stories in Storybook

- Rule change · Sender

## Entry history

History shows versions newest first, with their difference and provenance. An approved version reads "Approved on the web", "Approved on the CLI", "Approved in chat, relayed by Juno (Claude)" or, when the way isn't known, "Approved", then who wrote it and for whom. A version written directly shows "Written by" and the writer's name in its row. A removal row shows "Removed by" and the remover's name. A relayed approval offers Not me to the person it was recorded for. A removed entry keeps History at its address and names who removed it.

Stories in Storybook

- Entry history
- Entry history · phone
- Relayed approval
- Removed entry
- Restore Taken

## Erase an entry for good

An Owner enters the entry’s exact name after reading what goes. History also offers erasure for a single version, and a decided proposal’s decision record stays after erasure.

Stories in Storybook

- Erase an entry for good
- Erase an entry for good · phone
- Erase a version
- Erase Proposal
