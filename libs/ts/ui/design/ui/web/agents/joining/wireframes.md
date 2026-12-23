# Joining

The Joining screen's text wireframes, one state per heading. [Agents screens](../overview.md) explains the marks they use. What the agent says as it joins is [Joining from chat](../../../core/agents/joining-from-chat/wireframes.md#joining-from-chat-1).

## The consent page

Lorebay's own page, opened by the tool's sign-in. Three rows lead; the
second holds the relay grant for a tool that posts only to the person. For
a person who may only read in the org's spaces, the second row describes
read-only access in the Rowanfield spaces the tool joins. What exactly ›
gives the same permissions in detail. The name warning appears while the tool's mark is unverified.
Adding Claude Code to Harbor, already on Claude app, and adding Tide as a
second agent keep the permissions, terms and disconnect line in view.
Both use Cancel and Add.

For a tool that can post in shared channels, the page also asks
"Where does this tool post? ( ) Only to you ( ) In a shared team channel"
above its last line. While the person picks the answer, "Only to you"
carries the warning "Choose this only if nobody else reads this tool's
replies; choosing it for a shared channel can expose your Personal
context." Once the person picks a choice, a line after the choice reads
"This tool gets your Personal context automatically in each space its
agent joins." for "Only to you", or "This connection gets no Personal
context." for "In a shared team channel". It stays hidden until a choice
is made. On "In a shared team channel", picked or declared by the tool,
the second row reads "This chat gets links. Open Lorebay to answer." A
tool's declared answer can't be changed. Every other tool, Codex here,
posts only to the person, as What exactly › says. There the Receives line
names your Personal context when the tool posts only to you and leaves it
out when it posts in a shared team channel.

For an app that describes itself in a document, a line under the name
warning reads "App details come from claude.ai." and "Sign-in returns to
claude.ai.", or "Sign-in returns to this computer." When Lorebay can't
accept the app's details, the page shows "This app can't connect", one
sentence saying why and what to do, then "Nothing was connected."

Stories in Storybook

- Consent
- Consent on a phone
- Viewer
- Unverified tool
- Add a tool
- Add an agent
- Choose where the tool posts
- Shared channel declared by the tool
- Verified personal tool
- App from a document
- App from a document on a phone
- App from a document on this computer
- Refused app
- Refused app on a phone

## Choose the org

A tool whose sign-in names no org opens the consent page with one
question above its rows: which namespace the tool works in, the person's
own or an org they're in, as the CLI code page asks. The person picks one
before Connect. The heading and "Works only in Acme." then name the one
picked. A person who may act in one namespace alone gets no question.
Without script, the page asks with a select and Review permissions, then
names the one picked and asks where the tool posts.

Stories in Storybook

- Choose the org
- Choose the namespace without script
- Choose the namespace without script on a phone
- Review permissions without script
- Review permissions without script on a phone
