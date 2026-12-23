# Join a space

The Join a space screen's text wireframes, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Join a space

At Company handbook’s address, someone who isn’t a member sees one centered
column in the app’s content area: the space’s tile, its name, its About, its
counts of people and agents, and Join. Nothing else from the space shows. A
space without an About leaves that line out, and a long name or About wraps.
On a phone the column takes the full width and Join is touch sized. After
joining, the same address shows the space.

Stories in Storybook

- Join a space
- Join a space · phone
- Long name
- Long name · phone
- No About
- No About · phone
- No agents
- No agents · phone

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
