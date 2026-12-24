# Members

The Members screen's text wireframes, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Members

Crew launch’s roster gives role counts in the header. The rows show each person’s role and work. Open a record for its joined date and actions.
While a new agent waits for a lead’s OK, its row reads Waiting for an OK;
for a person who may give the OK, pressing it opens that request in the Inbox,
where it is decided.

Stories in Storybook

- Members
- Not a lead
- Make a Viewer
- Worst case

## Role picker

A lead opens a person’s record to choose among the roles they may set. The
picker gives each role's one-line description. Choosing Viewer opens the
confirmation. An agent's record has the same menu, with Contributor and Viewer.

Stories in Storybook

- Member details
- Member details · phone

## Add people

A lead can search Rowanfield’s members and pick the role before adding
someone to Crew launch. Where the space lets Contributors add people, a
Contributor gets the same form, offering Contributor and Viewer.

Stories in Storybook

- Add people
- Add people · phone
- Delegated Add

## Add people, someone read-only

Where a server limits a person's role, the form offers nothing above the
limit and says why under the role. A single role left reads as plain text.

Stories in Storybook

- Add people, someone read-only
- Add people, someone read-only on a phone

## Add people, someone not in the org

When the name typed matches nobody in Rowanfield, the form adds no one and
gives Core's line, "Lee Park is not in Rowanfield." A server may fill
`addPeopleOutside` with its own way to bring the person in: the fill takes
that line's place, the field is labeled "Name or email address", and the
fill's button sits where Add does. A server's own rows below a space's
members sit in `spaceMembersEnd`.

Stories in Storybook

- Not In Org
- Not In Org Phone

## Members on a phone

The roster, records and Add people are available in the phone layout.

Stories in Storybook

- Members on a phone
- Lead · phone

## Members in a personal namespace

The roster shows the namespace's user and their agents. The Former filter
and new-agent approval are absent. In Add people's place, the one line
"Just you here." stands, ending in its `personalSpaceLineEnd` place, where
a server may add its own way to work with others.

Stories in Storybook

- Members in a personal namespace
- Members in a personal namespace · phone
- Agent details in a personal namespace
- Agent details in a personal namespace · phone
- Members of a personal namespace’s first space
- Members of a personal namespace’s first space · phone
