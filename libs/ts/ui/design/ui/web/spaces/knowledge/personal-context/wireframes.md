# Personal context

The Personal context panel's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.

On a computer the panel is a drawer at the page's trailing side, over the
page. On a phone it fills the screen, texts stack, and actions stack at full
width with the main one first. Its own actions end the panel: on a computer
the other action comes first and the submitting one last.

## The closed launcher

Personal context is the first item of More for Knowledge on the landing
page, with or without entries. It reads the same whether text is saved or
a suggestion waits.

Stories in Storybook, under Landing page

- Knowledge landing page
- Phone, the Knowledge tab
- Knowledge with no entries
- Read-only space

## No saved text

One muted sentence, and Add Personal context to write the first text.

Stories in Storybook

- No saved text

## Saved text

The writer and time lead, with the approver when a person approved an
agent's words. The text shows in full, with `Propose to Knowledge` and `Edit`
as two equal footer actions (stacked main-first on a phone) and `Delete` inside
the header `⋯` menu. A save that removed a secret says so above the text.

Stories in Storybook

- Saved text
- Saved from an approved suggestion
- Saved with a secret removed
- Worst case

## Editing

The count of characters used and allowed always shows. The sentence about
who receives the text sits above Cancel and Save.

Stories in Storybook

- Editing
- Text over the limit
- Closing drops unsent edits

## Changed while editing

The latest saved text appears above the person's unsent edits. Save then
replaces the text they can see.

Stories in Storybook

- Changed while editing

## Deleting

A dialog over the panel says what the deletion takes and what stays.

Stories in Storybook

- Deleting

## Suggestion waiting

The saved and proposed texts both show in full, each under its own label.
A changed line has a tint and a bar at its start in both. Words taken out are
struck through in the current text, and words added are underlined in the
proposed one. `Approve` and `Decline` sit as two equal footer actions (stacked
main-first inline after the proposed text on a phone), while `Edit`, `Propose
to Knowledge` and `Delete` sit in the header `⋯` menu. Approve replaces
the saved text.

Stories in Storybook

- Suggestion waiting
- Suggestion with no saved text
- Worst case suggestion

## Choosing lines

The saved text becomes numbered lines. One press sets the first line and the
next press the last, with a pointer, a finger or the keyboard. The person
names the new entry's path and gives its one-line summary. On a phone every
line shows, the last included.

Stories in Storybook

- Choosing lines
- Choosing the last lines
- Path already taken
- Changed while choosing lines

## Review before sending

The preview shows the exact copy and who can read it. Cancel returns to the
lines with the choices kept.

Stories in Storybook

- Review before sending
- Review with a secret removed from the summary
- Worst case review before sending

## After sending

The saved text is unchanged. Removing the lines is a separate save, or a
deletion when nothing would be left.

Stories in Storybook

- After sending
- Removing every line

## Viewer

The text is readable. The sentence about the Viewer role takes the place of
every action.

Stories in Storybook

- Viewer
- Viewer with no saved text

## Read-only space

People who could write see `Delete` alone in the footer beside saved text, and
`Decline` alone in the footer beside a suggestion (with `Delete` in `⋯` when
saved text exists).

Stories in Storybook

- Read-only space
- Viewer in a read-only space
- Suggestion in a read-only space
- Suggestion with no saved text in a read-only space

## Loading and failure

The panel opens at once and reads the text. A failed read offers Try again.

Stories in Storybook

- Loading
- Couldn’t load
