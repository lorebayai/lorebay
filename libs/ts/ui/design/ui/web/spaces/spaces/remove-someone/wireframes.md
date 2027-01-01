# Remove someone

The Remove someone screen's text wireframes, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Remove someone from a space

Removing Miles Carter from Crew launch opens the question sheet: title
"Remove Miles Carter?", one sentence about losing access to Crew launch, up to
three fact rows (agent leaving this space, canceled tasks, passing work) and
the closed "See what changes" disclosure. Opening it replaces the fact rows
with Passes on, Stops, and Stays. Fixed handoffs are grouped by recipient,
with their face and name at the left and up to three items at the right.
Extra items expand in place. A single agent has its mark and name beside its
work counts. Several agents span the width above the shared counts.
Empty groups are omitted. Buttons are Cancel and Remove.

Stories in Storybook

- Remove with work, to the removing lead
- Remove with nothing
- Closed
- Opened
- Small
- Large

## Remove someone, picking who takes the work

When leaving a space, Passes on shows each selectable item and icon on the
left and an equal-width recipient picker on the right. The picker's face and
name show who's selected. The preview refreshes with the chosen recipients
before Leave can confirm. Goal transfers apply immediately when Leave succeeds.

Stories in Storybook

- Remove with work
- Remove Work Phone
- Ownership Recipient
- Leave Opened
- Preview Pending
- Preview Error
- Last Owner

## Make someone a Viewer

A lead chooses Viewer in the person's record, then confirms in the question
sheet ("Make ‹name› a Viewer?", Cancel and Make Viewer). Choosing Viewer for a
person or an agent previews the real work counts with `confirm: false` before
confirmation; access and assignments change on confirmation.
An agent that only loses write access appears in the closed read-only fact.
An agent with affected work also appears under Stops.

Stories in Storybook

- Member details
- Viewer Opened
- Members

## Remove someone, on a phone

Removal, leaving and Viewer confirmations open as bottom sheets with a short
summary of losses and handoffs in the sentence, stacked 48px actions (main on
top), and "See what changes" above the buttons opening a "What changes" view
with Back. The list stacks each item above its full-width picker. Recipient
pickers open as phone sheets.

Stories in Storybook

- Remove on a phone
- Remove Work Phone
- Phone Remove Phone
- Accept ownership on a phone
- Pick who takes the work on a phone
- Large Phone
