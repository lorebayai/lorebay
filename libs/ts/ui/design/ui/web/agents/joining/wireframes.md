# Joining

The Joining screen's text wireframes, one state per heading. [Agents screens](../overview.md) explains the marks they use. What the agent says as it joins is [Joining from chat](../../../core/agents/joining-from-chat/wireframes.md#joining-from-chat-1).

## The consent page

Lorebay's own page, opened by the tool's sign-in. Three rows lead: where
the tool works, what it may do, and what it receives, under the vendor's
data terms:

```text
[!] Only continue if you just started this yourself.

Sign-in returns to this computer.

Works only in Rowanfield.
mcp.lorebay.example.com/rowanfield
Can work in the spaces it joins and pass on your answers.
Codex gets what it reads there and your Personal context, under Codex's terms ›

Only you read its replies. Do others read them? Change this.

What exactly ›
Disconnect it any time on My agents.
( Connect Codex )  ( Cancel )
```

A page opened from a link always shows the warning. The page the tool opens
shows it unless the tool's mark is verified and its sign-in returns to a web
address. A tool whose mark is unverified
also carries "unverified" after its name beside the marks. For a person who
may only read in the org's spaces, the second row reads "Can only read in
the Rowanfield spaces it joins." followed by "Can pass on your answers." or
the shared channel's sentence. Where Lorebay doesn't know the tool's data
terms, the third row ends "Lorebay doesn't know this tool's data terms."
What exactly › gives the same permissions in detail.

Under any warning, one line says where the sign-in goes: "Sign-in returns to
claude.ai.", or "Sign-in returns to this computer." for a loopback address.
A later connection's page opens from a link, perhaps on a phone, so it reads
"Its sign-in went to claude.ai." or "Its sign-in went to a program on a
computer." The domain is never cut, an international one is in its ASCII
form, and a sign-in with no stored address has no line.

For a tool that can post in shared channels, "Only to you" is the answer
already given, so Connect works at once, and one line under the rows says
so. "Change this" opens "Where does this tool post? ( ) Only to you ( ) In
a shared team channel" in the line's place. On "In a shared team channel",
picked or declared by the tool, the second row reads "Can work in the
spaces it joins. This chat gets links. Open Lorebay to answer.", and the
third row reads "gets what it reads there, but no Personal context". A tool
that declares it posts in shared channels shows the question with that
answer, which can't be changed. A tool that declares it posts privately
isn't asked about.

Connecting Claude Code to Harbor, already on Claude, asks "Continue as
Harbor?" over the line "It keeps Harbor's tasks and spaces in Rowanfield.",
with "Continue as Harbor" and Cancel. Adding Tide as a second agent uses Add
and Cancel. Both keep the rows, and their last line reads "Disconnect the
agent, or this tool alone, any time on My agents." Where the server doesn't
offer My agents, every page ends "Ask your agent to disconnect it any time."

A browser signed in to an account that isn't in the org sees neither the
rows nor the org's name, and an org that doesn't exist looks the same. The
one action signs in again and comes back to the same request:

```text
You're signed in as sam@example.com. This account can't use this connection.

( Use another account )
```

For an app that describes itself in a document, "App details come from
claude.ai." stands above that line. When Lorebay can't accept the app's
details, the page shows "This app can't connect", one
sentence saying why and what to do, then "Nothing was connected."

Stories in Storybook

- Consent
- Consent on a phone
- Viewer
- Unverified tool
- Add a tool
- Add a tool that returns to a website
- Add a tool with a long domain
- Add an agent
- Choose where the tool posts
- Shared channel declared by the tool
- Verified personal tool
- Signed in to another account
- App from a document
- App from a document on a phone
- App from a document on this computer
- Refused app
- Refused app on a phone

## Choose the org

A tool whose sign-in names no org opens the consent page with one
question above its rows: which namespace the tool works in, the person's
own or an org they're in. The picker gives each choice's name and MCP
address without its scheme, so two orgs with the same name can be told apart.
The person picks one before Connect. The heading and "Works only in Acme."
then name the one picked, with its address below the permissions line.
A person who may act in one namespace alone gets no question and still
sees the address under its name.
Without script, the page asks with a select and Review permissions, then
shows the reviewed organization and where the tool posts. Change organization
returns to the picker. Connect is available after reviewing a choice.

Stories in Storybook

- Choose the org
- Choose the org on a phone
- Choose the namespace without script
- Choose the namespace without script on a phone
- Review permissions without script
- Review permissions without script on a phone
