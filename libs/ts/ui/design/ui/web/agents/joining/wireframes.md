# Joining

The Joining screen's text wireframes, one state per heading. [Agents screens](../overview.md) explains the marks they use. What the agent says as it joins is [Joining from chat](../../../core/agents/joining-from-chat/wireframes.md#joining-from-chat-1).

## The consent page

Lorebay's own page, opened by the tool's sign-in. Three rows lead: where
the tool works, what it may do, and what it receives, under the vendor's
data terms:

```text
            [✦]  ↔  [R]
          Codex · verified
   Let Codex act for you in Rowanfield?
Sam Ortiz · mcp.lorebay.example.com/rowanfield

[!] Only continue if you just started this yourself.
    Sign-in returns to this computer.

Works only in Rowanfield.                Change
Can work in the spaces it joins and pass on your answers.
Codex gets what it reads there and your Personal context, under Codex's terms ›
Only you read its replies.               Change

What exactly ⌄
Disconnect it any time on My agents.
( Cancel )  ( Connect Codex )
```

A page opened from a link always shows the warning. The page the tool opens
shows it unless the tool's mark is verified and its sign-in returns to a web
address. The tool's name and verification status stand centered directly under
the 56px marks (`{tool} · verified` or `{tool} · unverified`, keeping the
spoofed-name guard for reported names). The person's name and organization
address stand directly under the title (two lines on a phone). For a person who
may only read in the org's spaces, the second row reads "Can only read in
the Rowanfield spaces it joins." followed by "Can pass on your answers." or
the shared channel's sentence. Where Lorebay doesn't know the tool's data
terms, the third row ends "Lorebay doesn't know this tool's data terms."
What exactly ⌄ gives the same permissions in detail, including the tool's
verification strength and "Acts for" (above the buttons on a computer, below
them on a phone opening a sheet with Back).

When the warning band shows, "App details come from {host}." (when it applies)
and where sign-in goes sit inside the band: "Sign-in returns to claude.ai.",
or "Sign-in returns to this computer." for a loopback address. When no warning
band shows, those lines stand as the first row of the permission list at the
same text size as the others. A later connection's page opens from a link,
perhaps on a phone, so it reads "Its sign-in went to claude.ai." or "Its
sign-in went to a program on a computer." The domain is never cut, an
international one is in its ASCII form, and a sign-in with no stored address
has no line.

For a tool that can post in shared channels, "Only to you" is the answer
already given, so Connect works at once, and one row says "Only you read its
replies." with "Change" at its end (`aria-label="Change who reads its
replies"`). On a computer "Change" opens "Where does this tool post? ( ) Only
to you ( ) In a shared team channel" inline; on a phone it opens a sheet with
Done. On "In a shared team channel", picked or declared by the tool, the second
row reads "Can work in the spaces it joins. This chat gets links. Open Lorebay
to answer.", and the third row reads "gets what it reads there, but no Personal
context". A tool that declares it posts in shared channels shows the read-only
question with that answer and no "Change". A tool that declares it posts
privately isn't asked about.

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

A tool whose sign-in names no org opens on step 1 with a single centered 56px
tool mark, "Let {tool} act for you?", the person's name, the warning band or
return-address row (including "App details come from {host}." when it applies),
and "Where should this tool work?" with radio rows naming each organization and
its MCP address without scheme, nothing pre-selected. Cancel and Continue sit
at the bottom (stacked Continue-first on phones). Nothing connects before
Connect. Step 2 shows the chosen organization's permissions with "Change"
(`aria-label="Change organization"`) at the end of "Works only in {org}." to
return to step 1 while keeping the choice. A person who may act in one
namespace alone gets no question and still sees the address under the title.
Without script, step 1 submits `intent=review_namespace` via Continue (with a
hidden first submit button so Enter submits Continue, not Cancel), and step 2
links Change back to the picker.

Stories in Storybook

- Choose the org
- Choose the org on a phone
- Choose the namespace without script
- Choose the namespace without script on a phone
- Review permissions without script
- Review permissions without script on a phone
