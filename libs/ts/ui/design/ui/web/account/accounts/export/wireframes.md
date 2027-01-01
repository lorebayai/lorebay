# Export

The Export screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use. Space Settings keeps the compact row with `Export…` beside the other settings rows; the standalone Export page renders a centered 460 px sheet.

## Export · ready to start

Shows a centered 460 px sheet with a named or personal-spaces title (`Get a copy of …` or `Get a copy of your personal spaces`), a short description of what the ZIP contains, and a full-width primary `Start` button that opens the confirmation dialog. Starting asks for a fresh sign-in when needed, and the held start continues once after returning.

Stories in Storybook

- Export · ready to start
- Export · ready to start on a phone

## Export · running

Shows the centered 460 px sheet with `Getting your copy of … ready`, progress across the full sheet width (or an indeterminate spinner while preparing), when the reader started it, and no start button. The page polls until it finishes.

Stories in Storybook

- Export · running
- Export · running on a phone

## Export · already running

When starting returns that another export is already running and the reader has no export of their own to show, the sheet displays the server's message naming who started it and when, and keeps `Start` available to try again once it finishes.

Stories in Storybook

- Export · already running
- Export · already running on a phone

## Export · ready to download

Shows `Your copy of … is ready`, the archive's size and lapse time, `Make a new copy` (or `Try again` while retrying an unanswered start), and `Download`. On desktop the two buttons share the sheet width side by side; on a phone or narrow pane, `Download` sits first above `Make a new copy` at touch height.

Stories in Storybook

- Export · ready to download
- Export · ready to download on a phone
