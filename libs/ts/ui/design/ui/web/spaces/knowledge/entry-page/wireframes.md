# Entry page

The Entry page screen's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.

## Entry page

The Byline names the approver, the writer of a version written directly,
or who restored it. While a change waits, a band in the folder's tint sits
above the Byline. Below the Byline, at most one line asks the reader to act:
broken links first (`Edit the links`), otherwise an overdue review date
(`Is this still right?` with `Edit` and `Still right` when allowed). Contents
opens above the body on a narrow pane. Links, Versions and Details follow the
body. At a pane width of 1000px or more, these controls move beside the text,
with Contents and Links already open. Details holds label-and-value rows for
the summary, review date (set or change for Owners and Admins), available
aggregate read counts (omitted at zero), provenance including who marked the
entry up to date (with `Not me` for a relayed mark), an own-party Contributor
note, and version/key metadata. On a phone the entry's back button returns to
its folder.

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

A band in the folder's tint above the Byline says a change is waiting for
review. Someone who may approve one gets Review at its end, which opens the
entry with the request, or Review when several wait. Anyone else, the sender
included, gets the words alone.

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
