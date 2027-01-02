# Home

The Home screen's states and their Storybook stories. [Catch-up screens](../overview.md) explains the marks they use.

## Home, a first visit

Elena Ortiz starts on Balanced. The heading says what needs her.
With no unseen changes, Since you looked leads with the current goals
of Crew launch, the space she joined last, worst health first.
Its heading opens the space's Goals list. While the setup card is
incomplete, [First steps](../../../spaces/spaces/get-started/wireframes.md#first-steps-1)
sits above it. While a request waits, Waiting on you takes first place.
In a Personal namespace with no space and no Connect your AI card, the
`homeEmpty` place sits below what Home shows there, where a server may add
its own content.

While there is nothing waiting and no goal, agent or populated widget, the
first steps center on the page below “Hello, Elena.” The first sentence says
where the agents' questions and results will show. A phone gives the shorter
computer hint and uses full-width tool rows. See the First visit · First steps
story and its phone state.

Story: Home, a first visit.

## With a space and no tool

A person with a space and no tool signed in gets the same Connect your AI card
where First steps stands, below Waiting on you while a request waits. A Viewer
never gets it, and a shown invitation keeps First steps there instead. A tool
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

Elena's heading omits the greeting while something waits: "Two things are
waiting on you. Crew launch is off track." Each sentence is a link. When
nothing waits, it reads "Nothing is waiting on you, Elena." followed by the
goal clause ("All goals are on track." or the off-track goal). Waiting on you
always leads while something waits, and its switch stays locked on. When
nothing waits, Waiting on you leaves and Done lately takes the end when it has
data. All cards share one equal size with no tray around them in a 1080 px
column (two columns on desktop, three from 1600 px when the card count fits,
with the last place left empty when there is an incomplete row).

Story: Home, the Lead goals template.

## Home, editing the layout

Edit layout opens one popover list (or a phone sheet) from the grid-icon
button at the end of the page head, keeping the dashboard visible behind it.
On cards sit first inside a drag-and-keyboard sortable list: grip, name,
optional space-scope arrow, and switch. Cards already off sit below. A card switched off keeps its row and filters
while the list is open. It has no grip.
Saved second copies appear with their space name so they can be switched off;
no new duplicate can be added. Pins and the `homeUpkeep` place sit above Ready-made
sets, which previews the card count that changes before applying a template
(without sizes). Re-enabling a card removed while the list stays open restores
its position and filters. Changes save immediately on Home.

Story: Home, editing the layout.

## Phone, editing the layout

On a phone, Edit layout opens the same list in a phone sheet with Done beside
the title. On cards drag and reorder by grip or arrow keys; off cards sit below
with switches only, collapsing surplus choices behind a counted disclosure.
Ready-made sets previews changes before applying. Changes save immediately.

Stories in Storybook

- Editing on a phone
- Editing · a widget moved on a phone
- Templates on a phone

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
its own card with “This card didn't load.” and “Load again” centered in the
card, and the rest of Home stays. A widget the server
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
nothing else on it, first steps center under a welcome seal.

Stories in Storybook

- A personal namespace with no space and nothing else
- A personal namespace with no space and nothing else on a phone

## Phone, Home

The heading sits under the phone header, which holds the namespace menu,
Search, and a `⋯` menu for Edit layout (falling back inline at 641–760 px when
the shell is non-compact). Waiting on you stays a card while a request waits:
asker, space, blocking state when applicable, recommended answer, More answers,
and one Inbox link below. Below it (or from the top when nothing waits), each
active card becomes one flat 56 px row: 32 px rounded icon tile, name, one
short fact, and arrow, separated by inset hairlines aligned to the label and
chevron with no outer top or bottom borders. Failed tasks stay visible as a
leading `XCircle` row at the top when nothing waits (or when no `At work now`
row covers them), with a red dot and foreground ink. Facts are omitted when the
page does not read them or while loading (Latest results omits a new count
until read); danger states (`off`, `blocked`, `failed`, load-failed) show a red
dot with foreground ink, positive/active states (`On track`, `working`) show a
green dot with muted ink, and plain counts and `at risk` stay muted with no dot.
Tapping a row opens the same panel or route as the card header on desktop (or
retries a failed read).

Story: Phone, Home.

## Home's Pinned widget

- Home already has 100 pins on a phone
