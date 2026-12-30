# Entry page

The Entry page screen's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.

## Entry page

Under the summary, the Byline shows the approver, or the writer of a version written directly. Provenance names who wrote the version and for whom, and who approved it and how, and says when someone approved their own proposal or their own agent's work. A way of approving that isn't known is left out.

Stories in Storybook

- Entry page
- Entry page on a phone
- Entry provenance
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

## Remove dialog closes when entry changes

A new version closes the confirmation and leaves a warning by the entry with its name and new version. The notice says if the entry is gone, access to remove it changed, or the reply to a submitted removal could not be confirmed.

## Remove dialog closes when entry changes on a phone

The confirmation sheet closes and the same warning appears on the entry view.
