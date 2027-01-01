# Join a space

The Join a space screen's text wireframes, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Join a space

At Company handbook’s address, someone who isn’t a member sees one centered
460 px column in the app’s content area: the space’s tile, its name, its About,
the people count (and the agent count when nonzero), and a full-width Join
button. Nothing else from the space shows. A space without an About leaves that
line out, and a long name or About wraps. On a phone the column takes the full
width, the space summary centers vertically, and Join is full width at 48 px
height pinned above the tab bar. After joining, the same address shows the
space.

Stories in Storybook

- Join a space
- Join a space · phone
- Long name
- Long name · phone
- No About
- No About · phone
- No agents
- No agents · phone

## A link into the space

Any address under the space, such as a task's, an entry's or its members',
shows the same column with “You can join this space.” above Join, whether or
not the address names a thing. Once they join, the address shows what it
names.

Stories in Storybook

- A link into the space
- A link into the space · phone

## A request link

A request short link into an Open space the person hasn't joined opens outside
the app shell in a centered column under the wordmark: the space's tile, its
name, its About, the people count (and the agent count when nonzero), “You can
join this space.”, Join, and any outcome line directly under Join. Nothing of
the request shows, and opening the link decides nothing. On a phone the column
fills the width and Join spans the column at 48 px height. After joining, the
same link opens the request.

Stories in Storybook

- A request link
- A request link on a phone

## Joining

Join keeps its place and shows it is working, and can’t be pressed again.

Stories in Storybook

- Joining
- Joining · phone

## Result unknown

A line under Join says Lorebay couldn’t get the result and to try again.
Pressing Join again retries the same request.

Stories in Storybook

- Result unknown
- Result unknown · phone

## Refused

A line under Join gives the server’s reason, and Join can be pressed again. A
space that is no longer open to them shows the same page as an address that
doesn’t exist.

Stories in Storybook

- Refused
- Refused · phone
