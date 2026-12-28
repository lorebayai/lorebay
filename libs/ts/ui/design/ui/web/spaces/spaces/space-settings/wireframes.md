# Space settings

The Space settings screen's states, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Space settings

Story: Space settings.

General, Access, Agents and the Danger zone, in that order, then Advanced,
collapsed. Access holds who can find the space, the role people join with and
who adds people: Owners and Admins, or Contributors too. Connected tool shows the connect step while the lead has no
connected tool, as the join prompt control does in
[Agents screens](../../../agents/overview.md), with the tool the lead last
picked chosen. Its dialog waits for the connection by itself once something is
copied, closes when the tool connects, and offers Check connection only after
it stops waiting. An active space's Delete line has no button;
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
absent. On a phone, the same index lists the personal namespace's readable
sections, and each opens full screen with Back.

Stories in Storybook

- Space settings in a personal namespace
- Space settings in a personal namespace · phone
- Advanced in a personal namespace
- Advanced in a personal namespace · phone
- Settings of a personal namespace’s first space
- Settings of a personal namespace’s first space · phone

## Space settings on a phone

On a phone Space settings opens as an index: a card of rows for General,
Access, Agents, Danger zone and Advanced, each with its icon and chevron,
followed by only the sections that have rows. Banners and receipt lines sit
above the index and inside a section. Each row opens its section full screen
with Back and the section name as the title; Back returns to the index and
focuses that row. Advanced opens its cards directly, without a disclosure.
Archived spaces show Restore in their banner.

Stories in Storybook

- Phone
- General on a phone · Editing the space name on a phone · Access choices on a phone
- Connect a tool on a phone · New agent waits for an OK on a phone
- Advanced on a phone · Make a new join code on a phone
- Archive on a phone · Archived on a phone · Delete on a phone
- Worst case on a phone · Space settings, as served on a phone
- Space settings in a personal namespace on a phone
- Advanced in a personal namespace on a phone
- Loading on a phone · Offline on a phone · Read-only hold on a phone
- Viewer on a phone · Contributor on a phone · Deleted on a phone

## Export · none running

Only a space's Owners see the Export row in the Danger zone, above Archive
and Delete. Admins, Contributors and Viewers see no Export row. Exporting is
allowed on active, archived and read-only held spaces.

Starting an export opens a confirmation dialog (`Export <space>?`) explaining
that a fresh sign-in may be asked for, progress shows here, and Download asks
for a fresh sign-in when needed. If the server refuses because a fresh sign-in
is required, the tab saves the pending export (action, space and namespace IDs,
idempotency key, user ID, timestamp) in session storage, sends the person to
Sign in (`Sign in again to export`) with `resume=<key>` in `next`, and resends
that export once with the same key when they return. On a phone, the Export
row keeps its label and action on the first line and places its value full
width below (`stackValue`).

If an earlier export failed, expired, or was voided because content was
removed, its short note replaces the idle description while keeping
`Export…` so an Owner can start a fresh one.

## Export · running

Shows a compact progress bar and item counts (`done of total`) when the total
is known, or a spinner and `Preparing the export…` while counting. No start
button is shown while it runs. The row refreshes while open and notes that the
person can leave the page and come back when it is ready. If a refresh fails,
the row keeps retrying every 5 seconds and notes that it is trying again.

## Export · ready

Shows the file size (when known) and when it lapses, with a Download link to
`/web/exports/<export>?namespace=<namespaceId>&space=<spaceId>`. The browser
follows a fresh sign-in challenge or refusal notice from the download route.

## Export · started by someone else

When starting an export returns `export.running` and reading the caller's own
export by scope shows none running or ready, the row displays the server's
message naming who started it and when (or a former member). `Export…` stays
available to try again once it finishes.

Stories in Storybook

- Export · none running · Export · none running on a phone
- Export · running · Export · running on a phone
- Export · ready · Export · ready on a phone
- Export · started by someone else · Export · started by someone else on a phone

## Archive a space

Story: Archive a space.

Archiving takes one specific confirmation and lists what it
stops.

## Delete a space on a phone

An archived space's Delete opens a full-screen type-to-confirm view with the
space name field above stacked actions at the foot, the destructive action
first and Cancel under it.

## Delete a space

Story: Delete a space.

Only an archived space can be deleted. The dialog names what
goes, that Personal context goes with it and is in no export, and that exports
of the space stop working; below, it holds the space's Export row, and asks for
the space's name. After the space is deleted,
the page its owner lands on shows
[After a deletion](../../../shell/app-shell/wireframes.md#after-a-deletion),
such as “Fall webinars is deleted.” once, and it is gone after a reload.
