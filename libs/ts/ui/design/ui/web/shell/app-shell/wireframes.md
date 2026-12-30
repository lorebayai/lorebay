# App shell

The App shell screen's states, one per heading. [Navigation screens](../overview.md) explains the marks they use.

## Desktop shell, personal pages selected

The selected personal page uses the full content width and shows its title. The
namespace menu is at the top and the avatar menu at the foot. An organization's
logo fills the namespace tile; without one, or when it fails to load, the
organization's letter shows. The rail lists only the areas the server shows,
with the shell's navigation place after them. A role whose shell a server limits
sees only the entries the server names.

Choosing Spaces opens the last accessible space and section with the
switcher closed. If the section is unavailable, the space opens at its
address. With no accessible last space, All spaces opens where
`namespace_page` is released, and otherwise the start page at `/`.

Stories in Storybook

- The Inbox selected
- Organization logo
- A logo that fails to load

## Desktop shell, a space selected

Spaces is selected. The space switcher heads the sidebar (208 px wide, 24 px
tile, space name, gray waiting count, switcher chevron). The separate count row
below the switcher is gone; Copy prompt and Leave sit inside the space switcher
menu under a separator (Members is already a sidebar row). The current space's
sections follow. Choosing the switcher opens the list of spaces, pinned spaces
first, then the rest in the person's saved order, with Arrange spaces, All
spaces and Create a space at its foot. For readers offered Spaces, `g` then `s`
opens that list from any desktop area and moves focus into it. The dot beside
Spaces summarizes the changed dots in the switcher. Members and Settings come
last for leads. The sidebar lists only the sections the server shows.

Stories: Space shell, fewer sections · Space shell, every section · A contributor's space shell · Space actions · Copy prompt · Copying refused.

In the Crew launch Overview, choose Crew launch at the head of the sidebar to open the switcher with that space checked.

## Phone, the space tabs and More

Inside a space on a phone, the row under the header shows three fixed tabs
(Overview, Goals, Tasks — or the first three available) and More. There is no
sideways scrolling. Tapping More opens a bottom sheet titled with the space's
name listing the remaining sections (Knowledge, Files, Feed, Members, Settings);
choosing one opens it and shows it as the fourth tab with a chevron to reopen
the same sheet. Every section stays within two taps. The bottom bar also bounds
its tabs with an overflow More sheet when extra route or host entries are added.

Stories: A contributor's space shell · Phone More sheet · Many server entries on a phone · The space sheet for a lead.

## Search

Desktop Search is a 640 px window over a scrim that covers the rail too.
Before typing, it shows "Opened lately" (up to the configured limit of recently
visited authorized records, omitted with no heading when empty). Results group
under "Best match" and "Also found", keeping kind labels, folder paths, archive
tags, and per-kind "More" links. Keys show only when the query is key-shaped.
The space name appears at the end only when it is another space than the open
one (outside a space: always). Nothing found shows no seal: "Nothing found for
“<query>”" and "Try another word." On a phone, search is full-screen over the
dock with a back arrow header, a separate 48 px boxed field, divided single-line
rows, and no keyboard footer.

Stories: Search, recent visits · Search, ranked results · Search by name · Search, no match · Search archived records.

## Phone, the space sheet

Tapping the space's name opens the space sheet, titled with the
space's name. The count row comes first, with the icon button Copy the join
prompt. The person's spaces follow, pinned first. Arrange spaces, All spaces
and Create a space sit at the foot. For the space's leads, Settings sits above
Leave, and Leave is last.

Stories: The space sheet for a lead · The space sheet for a contributor · The space menu row on a phone.

## Arrange spaces

Arrange spaces at the switcher's foot opens a dialog, a sheet on a
phone. Pinned spaces and Your spaces each list their spaces with a grip, the
name and a pin control, and pinning a space moves it into Pinned. Cancel
restores the last saved arrangement, and Save keeps it on every device. A
space the person joins comes right after their pinned spaces.

Stories: Arrange spaces · Fourteen spaces · On a phone · A newly joined space.

## Phone, the Me tab

The single header holds the namespace menu, with the `‹namespaceMenuEnd›`
placeholder, and Search.
The Inbox tab shows what waits on the person. The Me tab opens the settings
index under Elena Ortiz's identity. It lets Elena open Profile, My agents,
Notifications and the other account actions. The index lists the person's
sections and the server's entries, then Developer (Tokens, Webhooks,
Plugin commands ›, each only where the server shows it), then
Help (including API reference › where the server shows it) and Sign out; no note points to a computer. Back in a settings page header
opens this index again. A role whose shell a server limits holds only the tabs
the server names. Where the server gives an address for help, the
[Help and shortcuts](#help-and-shortcuts) line "Email us" sits under Help.
With nothing to show in it, the index has no Help.

```text
Phone Me index
┌───────────────────────────────┐
│ (M) Elena Ortiz               │
│ Profile · Sign-in & security  │
│ Notifications · Appearance    │
│ ‹settingsNavItems›            │
│ DEVELOPER                     │
│ Tokens · Webhooks             │
│ Plugin commands ›             │
│ Help                          │
│ API reference ›               │
│ Sign out                      │
└───────────────────────────────┘
```

Story: Me on a phone.

## Help and shortcuts

The avatar menu and Me open a dialog, a sheet on a phone, with the single-key
shortcuts switch where the server offers it and six primary keys first, followed
by a "See all keys" disclosure for the remaining shortcuts. A phone lists no
keys. Where the server gives an address for help, "Email us" opens the person's
mail app with that address and nothing else filled in. The address follows it
with a small copy icon. Where `api_reference` is released, API reference sits
under Help.

Stories: Help and shortcuts · Help and shortcuts on a phone.

## After a deletion

After the person deletes a space, the page they land on shows a neutral
one-line banner above its content naming what was deleted, such as
“Fall webinars is deleted.” It shows once to the person who deleted it, is
gone after a reload or after moving to another page, and is set by no URL
parameter or address.

Stories: After a deletion · After a deletion on a phone.
