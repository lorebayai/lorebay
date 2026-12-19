# Widgets

The Widgets screen's states, one state per heading. [Files screens](../overview.md) explains the marks they use.

## Evidence for checks

Stories: Evidence for checks, and on a phone.

The Files page shows the widget at size L on desktop and in its compact
form on a phone. Each check of an active goal sits beside its evidence at
the version it verified, checks lacking evidence everyone here can open
first. Its See all opens the library's Evidence chip, grouped by goal.

When there are no checks, it says "No checks yet".
When every check has readable evidence, it says "Every check has
evidence". Checks with missing evidence still show in a space with no
files.
Stories: No checks, and on a phone.
Stories: Every check covered, and on a phone.
Stories: No files, with checks, and on a phone.

## Drafts

Stories: Added widgets, and on a phone.

The Drafts widget is a dashed shelf of FileShelf cards, one per file with
a draft in a working task. Each card shows the version and how long ago it
was written, with the agent mark; at L it adds the chapter name where the
file has one. Its orders are most recently written, by goal and by agent
A–Z. S shows 3 drafts, M 5 and L 8; on a phone it is a sideways shelf.
With none it says "No drafts in progress". It has no See all, because the
library has no drafts filter.

## Largest files

Stories: Added widgets, and on a phone.

The Largest files widget lists stored files by size, versions included.
Each row has the thumbnail, the title, a size bar scaled to the largest
file, a Kept chip for a check or result and the version count. S shows 3
files, M 5 and L 8, with "Reclaimable: <size>" in the foot, formatted
with the storage amount formatter. Its orders are largest first, most versions and
oldest of the large files. With none it says "No stored files". On a
phone it stays rows. It has no See all, because the library has no largest
order.

## Storage near the limit

Stories: Storage near the limit, and on a phone.

The Storage widget in its M form, as Jordan, an owner of the space, sees
it at 80% of the storage limit the server sets and shows, marked where new
files stop. Trim older versions shows to the space's owners and admins.
Below the bars sits its `storageFooter` place, the foot a server may fill
under Storage.

## Storage past the limit

Stories: Storage past the limit, and on a phone.

The amount past the limit stands beside the amount stored. The bar runs
past the mark where new files stop, and the part past it takes the
warning color. "Full." leads, and the consequence stays in view.

## Storage with no limit

Stories: Storage with no limit, and on a phone.

Where the server sets or shows no limit, the widget gives only this
space's total and its parts: no share used, no mark and no consequence.

## Trim older versions

Story: Trim older versions.

The dialog a space's leads open from Storage. Apart from it, a lead
deletes one version at a time from the file view.

## Latest results didn't load

Stories: Latest results didn't load, and on a phone.

The widget keeps its title and its place, and says it didn't load beside
Retry. The other widgets stay as they are.

## Files delivered

The 30-day strip under Latest results at size L fits the widget, its label
above the bars when narrow. A phone shows the sideways shelf without it.

Stories in Storybook

- Results shelf
- Results shelf held sideways
- Results shelf on a phone
