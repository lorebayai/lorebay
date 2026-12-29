# Export

The Export screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use. An organization's settings show the same row with its own description under an Export section for people who may export.

## Export · ready to start

Shows the Export row in a single centered 640 px settings card without a tray
header bar, with a short description of what the ZIP contains and an `Export…`
button that opens the confirmation dialog. Starting asks for a fresh sign-in
when needed, and the held start continues once after returning.

Stories in Storybook

- Export · ready to start
- Export · ready to start on a phone

## Export · running

Shows progress (or an indeterminate spinner while preparing), when the reader
started it, and no start button. The page polls until it finishes.

Stories in Storybook

- Export · running
- Export · running on a phone

## Export · already running

When starting returns that another export is already running and the reader has
no export of their own to show, the row displays the server's message naming who
started it and when, and keeps `Export…` available to try again once it
finishes.

Stories in Storybook

- Export · already running
- Export · already running on a phone

## Export · ready to download

Shows the archive's size and lapse time, `Download`, and `Export…` beside it so
the reader can start a fresh export. On a phone or narrow pane, `Download` sits
first above `Export…`.

Stories in Storybook

- Export · ready to download
- Export · ready to download on a phone
