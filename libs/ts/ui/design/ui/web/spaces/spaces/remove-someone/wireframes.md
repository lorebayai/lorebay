# Remove someone

The Remove someone screen's text wireframes, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Remove someone from a space

Removing Miles Carter from Crew launch opens the question sheet: title
"Remove Miles Carter?", one sentence about losing access to Crew launch, up to
three fact rows (agent leaving this space, canceled tasks, passing work) and
the closed "See what changes" disclosure holding the per-agent, goal and
request details. Buttons are Cancel and Remove.

Stories in Storybook

- Remove with work, to the removing lead
- Remove with nothing

## Remove someone, picking who takes the work

When leaving a space, recipient pickers sit inside "See what changes" and the
visible handoff row updates to reflect the chosen recipient. The removing lead
holds a goal until the person picked accepts its Ownership request.

Stories in Storybook

- Remove with work
- Remove Work Phone
- Ownership Recipient

## Make someone a Viewer

A lead chooses Viewer in the person's record, then confirms in the question
sheet ("Make ‹name› a Viewer?", Cancel and Make Viewer). Access and assignments
change on confirmation. Demoting an agent directly opens the local sheet with
a warning that active work may end, because preview counts are unavailable.

Stories in Storybook

- Member details
- Members

## Remove someone, on a phone

Removal, leaving and Viewer confirmations open as bottom sheets with a short
summary of losses and handoffs in the sentence, stacked 48px actions (main on
top), and "See what changes" under the buttons opening a "What changes" view
with Back. Recipient pickers open as phone sheets.

Stories in Storybook

- Remove on a phone
- Remove Work Phone
- Phone Remove Phone
- Accept ownership on a phone
- Pick who takes the work on a phone
