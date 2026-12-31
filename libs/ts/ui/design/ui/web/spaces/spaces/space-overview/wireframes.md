# Overview

The Overview screen's states, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Overview

Story: Overview.
Stories: Live now, Latest results and Pinned ·
Empty ·
Viewer ·
Read-only.

- Mixed space pins
- Space pins as a Viewer
- Live now · Tasks panel

The Overview sits in a 1080 px column. The heading pairs a 44 px tile, the
space name in 28 px Fraunces, "5 people, 5 agents" linking to Members, and
Edit layout (grid icon) for Owners and Admins. Above the cards, any waiting
request appears with Answer (or Open) and "N more waiting on you" underneath;
failed tasks show a red "N failed" link to Tasks filtered to failed, keeping
At work now visible even when switched off. All cards share one equal size
with no tray around them (two columns on desktop, three from 1600 px, three
across when exactly three cards show; empty cards are omitted).

## Overview on a phone

Story: Overview on a phone.
Stories: Live now, Latest results and Pinned on a phone ·
Empty on a phone.

- Mixed space pins on a phone
- Space pins as a Viewer on a phone
- Live now · Tasks panel on a phone

The same Overview on a phone: no duplicate space title, counts, or headline
under the `Overview` tab; the `⋯` space menu sits beside Search in the top
header (holding Edit layout for leads and Dismiss for everyone when
applicable). When a request waits, the waiting card stands first with Answer
(or Open) and "N more waiting on you" underneath. Below it, each active card
becomes one flat 56 px row: 32 px rounded icon tile, name, one short fact,
arrow, with label-aligned dividers and no outer borders. Goals shows the worst
troubled goal's name with its state word and status dot (or "Goals · On track"
with a green dot when every goal is on track, omitting the fact otherwise). When
nothing waits or no healthy At work now row is shown, failed tasks appear as a
leading `Failed tasks` row (`XCircle`) with "N failed" and a red dot (without
forcing an off or empty At work now row). Otherwise At work now shows "N
failed" with a red dot, or "N working" with a green dot when tasks are running
(including below a leading `Failed tasks` row when nothing waits). Waiting on
people shows its muted total count,
opening the panel. Knowledge health shows the count of flags visible to the
reader (omitted when zero or empty), opening the Health view. Latest results omits any count the page does not read.
Tapping a row retries a failed card or opens the card's panel or destination
route.

## A new space's Overview

Story: A new space's Overview.

A new space opens with the setup card, here for a reader in an
org who sponsors no agent, as [Get started](../get-started/wireframes.md#get-started-1) draws its states.
It stays until the reader's agent joins this space, the reader hides it or a
lead dismisses it for everyone, and it stands across the page above the
widgets. While requests in this space wait on the reader, the line "1 waiting
on you · Open" or "3 waiting on you · Open" sits directly above the card,
whether or not a widget holds them. One request opens on its own; several
open Waiting on people beside the Overview. The Inbox count of 3 comes from
other spaces, so no line shows here. Goals reads "No goals · New goal ›", and "No goals" for
Viewers; each other empty widget shows its own one-line empty copy. Each
shows its records as soon as the first exists. The setup card and the
marked sample leave all six Balanced widgets in their saved order.

## A new space's Overview on a phone

Story: A new space's Overview on a phone.

The same space on a phone: the setup card first, under the waiting line
where there is one, then the empty widgets in the layout's order, each in
its compact form.

## Edit layout

Story: Edit layout.
Edit layout opens the shared popover list (or a phone sheet) with on cards in
a drag-and-keyboard sortable list (grip, name, switch) and off cards below
with switches only. There are no card sizes and no separate phone-order list.
Ready-made sets previews changes before applying and holds Reset to template
and Versions (when `layout_versions` is released). Nothing is written until
Save; Cancel discards the draft. Unpin sits under the rows for leads.

## Edit layout on a phone

On a phone, Edit layout opens the same shared list in a phone sheet titled
“Edit layout” from the `⋯` space menu. On cards show a grip, name and switch;
off cards follow below behind a counted disclosure when more than two are off.
Ready-made sets previews changes before applying and holds Reset to template
and Versions when released. Saving updates the layout for everyone in the
space; Save and Cancel sit at the foot. A layout conflict opens a full-screen
dialog with See theirs and Save mine.

Stories in Storybook

- Editing on a phone
- Manage pins in Edit layout on a phone
- Layout changed on a phone
