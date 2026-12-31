# Space settings

The Space settings screen's states, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Space settings

Story: Space settings.

Three cards inside the 640 px column (880 px at `>= 1000 px` container width),
with 52 px rows and a 160 px label column. The first card has no heading and
holds Name, About and Look (when `space_looks` is released). `Who gets in`
holds Who can find it (non-personal only), Who adds people, New people can,
New agents can and New agents wait (non-personal only). Rows state what each
role does (`Add and change things`, `Only read`, `Manage people and settings`);
the role name stands inside the edit sheet.

`More` holds Join prompt (with `Copy prompt` only), Goal limits (when
thresholds exist on a non-personal space), Advanced (address, join code,
connected tool, join prompt disclosure, guidance, export and
`spaceAdvancedSettings`) and End this space (archive or delete). `Edit` opens a
460 px question sheet (`ConfirmDialog`) with `Cancel` and `Save` so the page
behind never shifts. `Open` opens the subview inside the same column with a
`‹ Settings` back button.

An active space's Delete line has no button; an archived space's adds
[ Delete… ]. Export stays available on active, archived and read-only held
spaces. Read-only held Private spaces allow only reopening visibility to Open.

Where a server's own limit refuses Private, its choice shows the server's
line. A space the server holds read-only shows its `spaceBanner` place, the
band the server may fill below each page's title, and its pages offer only
what the hold lets through.

## Space settings in a personal namespace

The first card holds Name, About and Look (when released). `Who gets in` holds
New agents can. `More` holds Join prompt, Advanced (address, join code,
connected tool, export) and End this space. Who can find it, New agents wait
and Goal limits are absent. On a phone, the same index lists the personal
namespace's readable sections, and each opens with Back.

Stories in Storybook

- Space settings in a personal namespace
- Space settings in a personal namespace · phone
- Advanced in a personal namespace
- Advanced in a personal namespace · phone
- Settings of a personal namespace’s first space
- Settings of a personal namespace’s first space · phone

## Space settings on a phone

On a phone Space settings opens as a 6-row index with no title under the
Settings tab: `Name and look` (or `Name and about` when Look is absent),
`Who gets in`, `Join prompt`, `Goal limits` (when present), `Advanced` and
`End this space`. Banners and receipt lines sit above the index and inside a
section. Each row opens its subpage with Back and the section name as the
title; Back returns to the index and focuses that row. Single-edit rows show
the value under the label with a chevron and open the bottom sheet on tap,
with `Reset` inside the sheet when changed from its default. Archived spaces
show Restore in their banner.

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
and links to the space stop working; below, it holds the space's Export row,
and asks for the space's name. Canceling an Export opened from Delete restores
the Delete dialog. After the space is deleted,
the page its owner lands on shows
[After a deletion](../../../shell/app-shell/wireframes.md#after-a-deletion),
such as “Fall webinars is deleted.” once, and it is gone after a reload.
