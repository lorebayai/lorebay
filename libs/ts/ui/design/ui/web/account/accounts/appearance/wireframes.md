# Appearance

The Appearance screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Settings, Appearance

The Theme cards show the same Inbox in Light and Dark, with
both in Match my device, filling the 640 px column evenly. Below them, one
card holds Motion, Text size, Always underline links and (when released)
Single-key shortcuts with their controls aligned at the end of each row.
Larger uses 125% text.

Story: Settings, Appearance.

## Settings, Appearance with Language and Theme

When more than one language is offered, Language sits inside the same card
below reading and motion. A labeled select lists Automatic and each language
in its own name, submitting on change with a `<noscript>` Save fallback and
a Save button after a retryable failure.

## Settings, Appearance with Language

Language stands in its own card when Theme and Reading and motion are off.
Single-key shortcuts follows its own release gate.
