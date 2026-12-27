# Home

The Home screen's states and their Storybook stories. [Catch-up screens](../overview.md) explains the marks they use.

## Home, a first visit

Elena Ortiz starts on Balanced. The heading says what needs her and the
setup line offers Change, which opens the templates in Edit layout.
With no unseen changes, Since you looked leads with the current goals
of Crew launch, the space she joined last, worst health first.
Its heading opens the space's Goals list. While the setup card is
incomplete, [Get started](../../../spaces/spaces/get-started/wireframes.md#get-started-1)
sits above it. While a request waits, Waiting on you takes first place.
In a Personal namespace with no space and no Connect your AI card, the
`homeEmpty` place sits below what Home shows there, where a server may add
its own content.

Story: Home, a first visit.

## With a space and no tool

A person with a space and no tool signed in gets the same Connect your AI card
where Get started stands, below Waiting on you while a request waits. A Viewer
never gets it, and a shown invitation keeps Get started there instead. A tool
connected from the card leaves its next step there until the person leaves
Home.

Stories in Storybook

- Connect your AI with a space
- Connect your AI with a space on a phone

## Home, a Viewer's first visit

Noor Haddad starts on Follow along. The heading says where Crew launch
stands. Since you looked opens with the current goals of the
space Noor joined last and leads to that space's Goals list. This week
and Done lately cover the goals in the spaces Noor can open.

Story: Home, a Viewer's first visit.

## Home, the Lead goals template

Elena's heading says two things need her and Crew launch is off
track. Waiting on you leads with Quill's question. The remaining request
is one link away in the Inbox. A picked option keeps the same question
and the chosen answer with Undo for ten seconds, as in
[Waiting on you](../../../spaces/requests/waiting-on-you/wireframes.md#waiting-on-you-the-inboxs-default-tab).
My goals shows the reason, checks and recent health. Agent spend and
Done lately give their counts in figures.

Story: Home, the Lead goals template.

## Home, editing the layout

Edit layout keeps the dashboard in place. The toolbar opens five
illustrated templates or the gallery grouped by question. A widget's
grip moves it by pointer or keyboard. Each widget has its size, space
filters and a remove action. A line marks where a move lands. Save
applies the draft, Cancel restores the saved layout and Reset to
template restores the selected template. The gallery's Upkeep group ends
with its `homeUpkeep` place, where a server may add widgets.

Story: Home, editing the layout.

## Phone, editing the layout

On a phone, Edit layout opens full screen titled “Editing your Home”, with
Back in the header. The tools row holds Templates, Reset to template and
Add widget. One row per widget follows in phone order: a grip, the widget’s
name and Remove at the row’s end, then its size S, M or L, Move up and
Move down. Home adds Spaces and its chips when the widget can be limited.
Move up is disabled on the first row and Move down on the last; with one
widget, the grip and both moves are disabled. Remove has no confirmation,
and Cancel restores everything. With no widgets, one line says “No widgets.
Add one from the gallery.” Templates and the gallery open in phone sheets
with Done at the foot; the gallery’s categories wrap above its cards.
Pinned items follows the widgets when pins are released. Save and Cancel
stack full width at the foot, Save first, and Save writes the same layout
a computer shows.

Stories in Storybook

- Editing on a phone
- Editing · a widget moved on a phone
- Gallery on a phone
- Templates on a phone
- Resize and filter on a phone

## Home changed on another device

Saving over a newer layout keeps the person in Edit layout. The toolbar
says "Your Home changed on another device. Look it over and save again."
over the layout as it now stands. A save that fails says so in the same
place, above that line when both hold.

Stories in Storybook

- Editing · Changed on another device
- Editing · The next save fails

## Widgets limited to spaces

Under its title, a widget limited to spaces shows each one as a chip that
removes it. A long space name wraps.

Stories in Storybook

- Widgets limited to spaces
- Widgets limited to spaces · phone

## Home or a widget that can't load

Home keeps its title and offers Try again. A widget that fails says so in
its own card with Retry, and the rest of Home stays. A widget the server
can't draw shrinks to one line.

Stories in Storybook

- Home failed to load
- Widget failed
- A widget that can’t be shown

## In no space yet

A person who may create a space, with no tool signed in, gets the
[Connect your AI card](../../../spaces/requests/waiting-on-you/wireframes.md#connect-your-ai)
in place of the lines below, with the server's line under it, on their own
Home or an org's. On a phone the card gives a short address to type on the
computer. With a tool signed in, Home shows the card's next step.

Otherwise, in an org, Home offers the org's spaces when one is open to join, or
names an admin to ask, with the name leading to that person's page: "Ask Sam
to add you to a space."

Stories in Storybook

- No space yet · Browse
- No space yet · Ask an owner
- No space yet · Ask an owner with a long name
- No space yet · Connect your AI
- No space yet · Connect your AI on a phone
- No space yet · Connect your AI to an organization
- No space yet · Connect your AI to an organization on a phone

## Invitation waiting

Where the server shows a banner, such as a waiting invitation, Home draws it
above its content, in its `inboxBanner` place. The Connect your AI card or its
next step stays below it, with its main button secondary, and Create a space or
Browse is secondary too. In the person's own namespace with no space and no
card, the server's own content may follow below, in its `homeEmpty` place.

Stories in Storybook

- Invitation waiting
- Invitation waiting on a phone
- No space yet · Invitation waiting
- No space yet · Invitation waiting on a phone
- No space yet · Codex connected, invitation waiting
- No space yet · Codex connected, invitation waiting on a phone

## A personal namespace with no space

The page says there are no spaces yet and offers to create one. With
nothing else on it, the whole page is empty and centered. A banner, a
Connect your AI card or what a server adds below keeps the normal layout.

Stories in Storybook

- A personal namespace with no space and nothing else
- A personal namespace with no space and nothing else on a phone

## Phone, Home

The heading and compact widgets follow the single ordered layout under
the phone header, which holds the namespace menu and Search. Waiting on
you leads while a request waits. The question names its asker, presents
the recommended option first and links the other requests in its foot. A
goal's row is its title, what happened last and its health.

For an owner, Edit layout sits under the heading.

Story: Phone, Home.

## Home's Pinned widget

- Home already has 100 pins on a phone
