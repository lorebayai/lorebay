# Tokens

The Tokens screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Settings, Tokens

Tokens sits under Developer, last in Settings. "What a token can read and
write ›" opens the reference. A stopped or held list row shows its reason
in the server's words, such as "stopped: you left Ops" or "stopped: your
sign-in was reset". Every opened token shows Last used in its facts
alongside its state. The command line's sign-ins follow the tokens, one
per device, named for it; `lorebay login` adds one when it signs in to the
server, and Sign out ends it. Webhooks follows Tokens under Developer.

Story: Settings, Tokens.

## Tokens on a phone

The list shows every token and terminal sign-in, with New token at the top.
Where a fresh sign-in is needed, New token opens a full-screen sign-in first,
then the New token form full screen with Back. After creation, the token is
shown once in a sheet with Copy first at its foot and Done below it. Opening a
token shows its facts full screen, and Revoke… opens a full-screen
confirmation.

Stories: Settings, Tokens on a phone · New token on a phone · Fresh sign-in
before a new token on a phone · Shown once on a phone · Token details on a
phone · Revoke on a phone.


## Nothing yet

A person with no token and no command-line sign-in sees one empty page: the
title, the reference link, both headings, their lines and New token are
centered. With either one listed, the page keeps its normal layout.

Stories: Nothing yet · Nothing yet on a phone.

## New token

Expiry choices longer than the server allows are left out, and Read and write is
left out where the person only reads. The selected organization and space (or
explicit "All your spaces") stay visible in a live summary line above the
disclosure, and "Organization and spaces" folds only the pickers. Changing
organization resets the space to all spaces and updates the visible summary
immediately. A Read and write token also does the work and the decisions its
person may; each write shows as "<person> via token <name>". No token changes
members, settings, agents, tokens or webhooks, or starts or saves an export.
Create token first asks for a fresh sign-in when the last one isn't fresh by
the server's rule. After creation, the token is shown once, with Copy as the
primary action.

Story: New token.
