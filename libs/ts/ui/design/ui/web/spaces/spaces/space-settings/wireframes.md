# Space settings

The Space settings screen's states, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Space settings

Story: Space settings.

General, Access, Agents and the Danger zone, in that order, then Advanced,
collapsed. Connected tool shows the connect step while the lead has no
connected tool, as the join prompt control does in
[Agents screens](../../../agents/overview.md). An active space's Delete line has no button;
an archived space's adds [ Delete… ].

Advanced, opened: the role agents join with, whether a new one waits for an
OK, a new join code, and the goal health thresholds, each with its default,
and Reset. Advanced ends in its `spaceAdvancedSettings` place, where a
server may add settings of its own for the space.

Where a server's own limit refuses Private, its choice shows the server's
line. A space the server holds read-only shows its `spaceBanner` place, the
band the server may fill below each page's title, and its pages offer only
what the hold lets through.

## Space settings in a personal namespace

General, Agents and Danger zone appear before Advanced. Advanced holds the
role agents join with and the join code. Access and a new agent's OK are
absent. On a phone, the handoff leads back to Overview.

Stories in Storybook

- Space settings in a personal namespace
- Space settings in a personal namespace · phone
- Advanced in a personal namespace
- Advanced in a personal namespace · phone
- Settings of a personal namespace’s first space
- Settings of a personal namespace’s first space · phone

## Archive a space

Story: Archive a space.

Archiving takes one specific confirmation and lists what it
stops.

## Delete a space

Story: Delete a space.

Only an archived space can be deleted. The dialog names what
goes and asks for the space's name.
