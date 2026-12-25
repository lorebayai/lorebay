# Overview

The Overview screen's states, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Overview

Story: Overview.
Stories: Live now, Latest results and Pinned at S ·
M ·
L ·
Empty ·
Viewer ·
Read-only.

- Mixed space pins
- Space pins as a Viewer
- Live now · Tasks panel

The Overview on the Balanced template, filled with Crew launch's
records as Elena, a space Owner, sees them. Counts and Edit layout
stand above the template's widgets, each at its size: M two thirds of a
row, S one third. The row of the question waiting on Elena opens it beside
the Overview, where she answers it.
Each widget's rows are shown in its own area: the
[Goals widget](../../goals/widgets/wireframes.md#goals-widget),
[Waiting on people](../../requests/waiting-on-people/wireframes.md#waiting-on-people-a-spaces-full-list),
[At work now](../../tasks/widgets/wireframes.md#at-work-now) and the [Feed](../../../catch-up/catch-up/feed/wireframes.md#feed-1);
Deadlines, Since you looked and the Feed are drawn at S.

## Overview on a phone

Story: Overview on a phone.
Stories: Live now, Latest results and Pinned on a phone ·
Empty on a phone.

- Mixed space pins on a phone
- Space pins as a Viewer on a phone
- Live now · Tasks panel on a phone

The same Overview on a phone: the counts, then Edit layout under the counts
for leads, then the same widgets in the same order, each in its compact
form. Goals leads
with health counts for the whole space and shows the one goal with the
worst health. Waiting on people gives its counts. Its See all list has
the question waiting on Elena, and the row opens it full screen, where she
answers it.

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
Where `layout_versions` is released, Versions › sits beside Reset to template.

A lead takes a pin off the Pinned list with Unpin, without Save. Once the
server answers, the row stays in its place, reads “Unpinned” and the pin's
name, and offers Undo for ten seconds. A refusal stands in the row, which
keeps Undo where trying again can help. Closing Edit layout ends the offer,
and a refusal that lands after that shows in a toast.

- Manage pins in Edit layout

## Edit layout on a phone

On a phone, Edit layout opens full screen titled “Edit layout”, with Back in
the header. The tools row holds Templates, Reset to template, Versions when
released and Add widget, followed by the lead’s Pinned list where pins can
be unpinned. One row per widget follows in phone order: a grip, the widget’s
name and Remove at the row’s end, then its size S, M or L, Move up and
Move down. Move up is disabled on the first row and Move down on the last;
with one widget, the grip and both moves are disabled. Remove has no
confirmation, and Cancel restores everything. With no widgets, one line
says “No widgets. Add one from the gallery.” Templates and the gallery open
in phone sheets with Done at the foot. A layout conflict keeps the same
choice in a full-screen dialog, actions stacked, Save mine first. Save and
Cancel stack full width at the foot, Save first, and Save writes the same
layout a computer shows.

Stories in Storybook

- Editing on a phone
- Widget gallery on a phone
- Editing · a widget moved on a phone
- Manage pins in Edit layout on a phone
- Layout changed on a phone
