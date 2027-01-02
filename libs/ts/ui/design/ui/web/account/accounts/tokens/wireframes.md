# Tokens

The Tokens screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Settings, Tokens

Tokens sits under Developer in Settings with subtitle "Keys for your own scripts"
and a primary "New token" button (no icon, no count). Personal token rows sit in
one flat raised tray with four aligned columns (name, access, last use, expiry
or state) and a trailing overflow menu (`Details`, `Revoke`). Ended tokens
(`Stopped`, `Revoked`, `Expired`) omit `Revoke`. Tokens expiring within a week
use warning color (`Ends in 2 days`). Waiting, held, and stopped tokens show
their server reason in full on a quiet wrapped line below.

Below sits "Terminals signed in" with one row per CLI sign-in (device name,
namespace, last use) and a secondary `Sign out` button. At the foot sit "What a
token can read and write" (an inline fold trigger) on the left and "Agents need
no token." with a "My agents" link (only where `my_agents` is released) on the
right.

Stories: Settings, Tokens · Settings, Tokens on a phone · One token · Many
tokens · Never used · Long name · Long name on a phone · Waiting token · Waiting
token on a phone · Held token · Held token on a phone · Stopped token · Stopped
token on a phone · Token details · Token details on a phone · Revoke · Revoke on
a phone · Sign out a terminal · Sign out a terminal on a phone · Loading ·
Offline · Not found · No access · Worst case · Phone.

## Nothing yet

A person with no token and no terminal signed in sees the centered seal empty
state ("No tokens yet", one line, "New token") while the page keeps its
Settings heading. With a terminal signed in and no tokens, the tokens tray shows
a quiet "No tokens yet." line.

Stories: None yet · None yet on a phone · Nothing yet · Nothing yet on a phone.

## New token

A centered 460 px dialog (bottom sheet with handle on a phone, no close button)
with `Name`, two stacked card choices (`Read`, `Read and write`), a four-way
`Ends in` segmented control (`7 days`, `30 days`, `90 days`, `1 year`), and a
collapsed scope selector (`All your spaces in <org>`). Read-only orgs or spaces
omit `Read and write` and place the reason under `Read`. Equal-width footer
buttons show `Cancel` and `Create token` on desktop, and `Create token` above
`Cancel` on a phone.

Stories: New token · New token on a phone · Read-only organization · Viewer in a
space · Creation refused · Creating token.

## Password step

When the server asks for a fresh sign-in, the same sheet switches to
`Create <name>?`, one summary sentence, `Your password` with `Forgot it?` and
optional `Use Google instead`, and `Back` / `Create token`.

Stories: Password step · Password step on a phone · Password step error.

## Shown once

After creation, the same sheet shows `Copy your token now`, `You see it only
this once.`, a large monospace sunken box, the summary line with the token name
in bold, and `Done` / `Copy token` (`Copy token` above `Done` on a phone). The
secret is kept only in memory until dismissed.

Stories: Shown once · Shown once on a phone · One-time token copy refused.
