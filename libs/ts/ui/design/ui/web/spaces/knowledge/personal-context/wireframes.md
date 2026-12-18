# Personal context

The Personal context panel's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.

On a computer the panel is a drawer at the page's trailing side, over the
page. On a phone it fills the screen, texts stack, and actions stack at full
width with the main one first. Its own actions end the panel: on a computer
the other action comes first and the submitting one last.

## The closed launcher

On a computer, Personal context sits after New entry in the header of
Knowledge's landing page, with or without entries. On a phone it is the
first item of More for Knowledge. It reads the same whether text is saved or
a suggestion waits.

Stories in Storybook, under Landing page

- Knowledge landing page
- Phone, the Knowledge tab
- Knowledge with no entries
- Read-only space

## No saved text

One muted sentence, and Edit to write the first text.

Stories in Storybook

- No saved text

## Saved text

The writer and time lead, with the approver when a person approved an
agent's words. The text shows in full, with its own actions under it. A
save that removed a secret says so above the text.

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
proposed one. Approve and Decline look alike, and neither is chosen for the
person. On a phone they follow the proposed text instead of staying at the
foot of the screen. Approve replaces the saved text.

```text
┌ Personal context ────────────────────────────────────────────────────────┐
│ Current text                                                             │
│ ◉ Elena Ortiz  2 h ago                                                   │
│ ▌ Keep replies to three bullets, then the numbers.                       │
│   Quote prices in euros, without cents.                                  │
│ [ Edit ]  [ Propose to Knowledge ]  Delete                               │
│                                                                          │
│ Proposed text                                                            │
│ ◆ Quill · Codex  12 min ago                                              │
│ ▌ Keep replies to three bullets, numbers first.                          │
│   Quote prices in euros, without cents.                                  │
│                                                                          │
│ Tools that post only to you in this space receive this text              │
│ automatically, including tools already connected. Review or disconnect   │
│ them in My agents. Each tool's own data terms apply. Anyone with         │
│ database access can read the stored text.                                │
├──────────────────────────────────────────────────────────────────────────┤
│                                                 [ Decline ]  [ Approve ] │
└──────────────────────────────────────────────────────────────────────────┘
```

## Choosing lines

The saved text becomes numbered lines. One press sets the first line and the
next press the last, with a pointer, a finger or the keyboard. The person
names the new entry's path and gives its one-line summary.

```text
┌ Personal context ────────────────────────────────────────────────────────┐
│ Propose to Knowledge                                                     │
│ Lines 2 to 3 selected.                                                   │
│    1  Keep replies to three bullets, then the numbers.                   │
│ ▌  2  Quote prices in euros, without cents.                            ✓ │
│ ▌  3  Call the field app “Crew”, never “the scheduler”.                ✓ │
│    4                                                                     │
│    5  I review anything about partner pricing before it goes out.        │
│                                                                          │
│ Path                                                                     │
│ [ brand/prices-and-names                                             ]   │
│ Summary                                                                  │
│ [ How we write prices and name the field app.                        ]   │
├──────────────────────────────────────────────────────────────────────────┤
│                                                  [ Cancel ]  [ Preview ] │
└──────────────────────────────────────────────────────────────────────────┘
```

## Review before sending

The preview shows the exact copy and who can read it. Cancel returns to the
lines with the choices kept.

```text
┌ Personal context ────────────────────────────────────────────────────────┐
│ Review before sending                                                    │
│ Name      prices-and-names                                               │
│ Path      brand/prices-and-names                                         │
│ Summary   How we write prices and name the field app.                    │
│                                                                          │
│   Quote prices in euros, without cents.                                  │
│   Call the field app “Crew”, never “the scheduler”.                      │
│                                                                          │
│ ⓘ Your party and people who can decide the change can review it when you │
│   send it. Everyone in Crew launch can read it after approval.           │
├──────────────────────────────────────────────────────────────────────────┤
│                                          [ Cancel ]  [ Send for review ] │
└──────────────────────────────────────────────────────────────────────────┘
```

## After sending

The saved text is unchanged. Removing the lines is a separate save, or a
deletion when nothing would be left.

```text
┌ Personal context ────────────────────────────────────────────────────────┐
│ Sent for review                                                          │
│ Remove these lines from Personal context?                                │
│                                                                          │
│   Quote prices in euros, without cents.                                  │
│   Call the field app “Crew”, never “the scheduler”.                      │
│                                                                          │
│ Tools that post only to you in this space receive this text              │
│ automatically, including tools already connected. Review or disconnect   │
│ them in My agents. Each tool's own data terms apply. Anyone with         │
│ database access can read the stored text.                                │
├──────────────────────────────────────────────────────────────────────────┤
│                                         [ Keep lines ]  [ Remove lines ] │
└──────────────────────────────────────────────────────────────────────────┘
```

## Viewer

The text is readable. The sentence about the Viewer role takes the place of
every action.

Stories in Storybook

- Viewer
- Viewer with no saved text

## Read-only space

People who could write keep Delete beside saved text, and Decline beside a
suggestion even when no text is saved.

Stories in Storybook

- Read-only space
- Viewer in a read-only space

## Loading and failure

The panel opens at once and reads the text. A failed read offers Try again.

Stories in Storybook

- Loading
- Couldn’t load
