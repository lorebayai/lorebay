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

## Accepted lately

Stories: Further widgets, Further widgets, empty, and on a phone.

Accepted lately shows results accepted in the last 30 days as FileShelf
cards. Each card fills its picture area with the top file's preview and
names the task, its file count and time, and the face of the person who
accepted it. A result with several files keeps a stacked preview and
its "+n" badge. S shows 3 cards, M 5 and L a 4 × 2 mosaic; on a phone it
is a sideways shelf of fixed-width cards. Its orders are most recently
accepted, by goal and by agent, A–Z. With none it says "Nothing accepted
in 30 days". See all opens the library at Accepted.

## By goal

Stories: Further widgets, Further widgets, empty, and on a phone.

By goal has one BarList row per goal of requested files and links at
their latest versions, split into to review, returned, accepted and
delivered with printed counts. Each row carries the goal glyph and the
newest thumbnail as its detail; Unfiled goes last. S shows 3 goals, M 5
with thumbnails and L 8 with the goal's check pips; on a phone rows keep
small bars. Its orders are most to review first, worst health first and
most recent delivery. With none it says "No goals yet". See all opens
the library grouped by goal.

## Since you looked

Stories: Further widgets, Further widgets, empty, and on a phone.

Since you looked appears only where the `seen_state` gate is released.
It shows new files, new versions and verdicts since the reader last
looked as a StackedBar per goal: S and a phone show one bar and its
counts, M shows bars per goal, and L adds the three newest thumbnails
with a halo. Its orders are goals with the most change and by kind of
change. With none it says "Nothing new since you looked". It has no See
all, because the library has no changed order.

## Drafts

Stories: Further widgets, Further widgets, empty, Added widgets, and on a
phone.

The Drafts widget is a dashed shelf of FileShelf cards, one per file with
a draft in a working task. Each card shows the version and how long ago it
was written, with the agent mark; at L it adds the chapter name where the
file has one. Its orders are most recently written, by goal and by agent
A–Z. S shows 3 drafts, M 5 and L 8; on a phone it is a sideways shelf.
With none it says "No drafts in progress". It has no See all, because the
library has no drafts filter.

## Your recent files

Stories: Further widgets, Further widgets, empty, and on a phone.

Your recent files appears only where the `recent_files` gate is
released. It shows files the reader opened and files the reader's own
agents made, marked "opened 2 h ago" or "for you", in a sideways row on
a phone. S shows 3 thumbnails, M 5 and L 8. Its orders are most recent
and only those made for you. With none it says "Files you open appear
here". It has no See all, because the library has no rule for files opened or
made for the reader's agents.

## Kinds

Stories: Further widgets, Further widgets, empty, and on a phone.

Kinds is a BarList of requested files and links by kind with printed
counts and a Count or Size segmented control, using the bytes formatter
for Size. S shows the top 3 bars, M the top 5, L every bar with links
split by source, and a phone the top 2 plus "+ n". Its orders are largest
first and A–Z. Once a file exists it is never empty; with no files it
says "No files yet". See all opens the library grouped by kind.

## Largest files

Stories: Further widgets, Further widgets, empty, Added widgets, and on a
phone.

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

## Latest results

Latest results, here and on Home, leave out work that was declined or
canceled. All files keeps its files.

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
