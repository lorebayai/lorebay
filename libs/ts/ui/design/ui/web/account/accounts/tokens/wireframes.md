# Tokens

The Tokens screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Settings, Tokens

Tokens sits under Developer, last in Settings. "What a token can read and
write ›" opens the reference. A stopped or held list row shows its reason
in the server's words, such as "stopped: you left Ops" or "stopped: your
sign-in was reset". Every opened token shows Last used in its facts
alongside its state. The command line's sign-ins follow the tokens, one
per device, named for it; `lorebay login` adds one when it signs in to the
server, and Sign out ends it. Webhooks follows Tokens under Developer. On
a phone the entry is "Open Tokens in Settings on a computer."

Story: Settings, Tokens.


## New token

Expiry choices longer than the server allows are left out, and Read and write is
left out where the person only reads. Space offers all the person's spaces in
the chosen org, the default, or one of them. A Read and write token also does
the work and the decisions its person may; each write shows as "<person> via
token <name>". No token changes members, settings, agents, tokens or webhooks,
or starts or saves an export. Create token first asks for a fresh sign-in when
the last one isn't fresh by the server's rule. After creation, the token is
shown once, with Copy as the primary action.

Story: New token.
