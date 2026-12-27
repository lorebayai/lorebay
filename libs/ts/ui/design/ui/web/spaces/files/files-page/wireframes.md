# Files page

The Files page screen's states, one state per heading. [Files screens](../overview.md) explains the marks they use.

## Files page

Story: Files page.

- Pinned link at its card
- Every card and row names its file. A card for a result with several files names the file it shows.
- When a space has files or links but no delivered result cards, the page shows the list of files instead of "No results yet".

## Files page, a few files

When a space has at most five files and links and no more pages to load, the list itself is the page: no "All files" button, no "Latest results" heading, no "See all" button, and no format and size line such as "Markdown 74 B". Each row names its file alongside the task title and agent, keeps review and declined/canceled status marks, and opens the file page where its actions stay reachable. Pinned items appear below the list when any exist or when reading pins failed.

Stories in Storybook

- Files page, a few files
- Files page, a few files on a phone

## Files page, empty

Stories: Contributor, and on a phone.
Stories: Lead, and on a phone.
Stories: Viewer, and on a phone.

A space whose agents have stored nothing yet, as a contributor with
several agents sees it: no count strip, a muted, labeled sample of three
dashed tiles beside the one action, and the other widgets' empty messages.
The action follows the reader's own agents as on Tasks, copies "Add a file
to a task in Crew launch: <short link>", and shows only on this empty
page. Viewers get none. Pinned says "Nothing pinned yet" and adds "Owners
and admins pin files here" for space leads. Storage still shows the
tenant's storage, with 0 GB here, and the server's limit where it shows
one.

## Phone, the Files page

Story: Phone, the Files page.

The count sits under the title at full width. Actions are All files and one
"…" sheet menu holding Edit layout (for a space lead), each widget's order
choices, and Add to my Home actions. Result cards show their title, agent and
review mark; To review shows the total waiting count in its heading and oldest
first rows with who and how long each waits, with no row button. Pinned file
tiles combine kind, version and any newer-version note into one text line on
the link.

- Pinned link at its card on a phone
- Results shelf large text on a phone

## Edit layout, the gallery

Stories: Widget gallery, and on a phone.

A space lead opens Add widget from Edit layout. The gallery lists the
widgets not yet on the Files page, grouped with the question each
answers: Accepted lately and By goal under Outcomes, Since you looked
under Catch-up, Drafts under Agents, Your recent files and Kinds under
Shortcuts, and Largest files under Upkeep. Choosing a group shows its
preview cards, each with the widget's name, a live preview from sample
data, its description and Add. Add on a card puts it on the draft layout
and closes the gallery, with a receipt naming it. A widget whose release
gate is off is absent from the gallery and draws nothing on the page. As
on the Overview, a widget disappears from the gallery once it is on the
page. On a phone the gallery opens in a sheet. The six default widgets
keep a grip and moves only; added widgets have Remove and no size control,
because each keeps the one size its Files definition gives.

## Two widgets added

Stories: Two widgets added, and on a phone.

With Drafts and Largest files added, the draft layout shows each of them
with Remove and no size control. On desktop that is Remove beside the
grip. On a phone every row with no size control stays on one line: the
grip, the name, then the moves and Remove at the end, all 44px. A long
name truncates with an ellipsis before it pushes the buttons. Removing has
no confirmation, and Cancel restores the saved layout.

## At 12 widgets

Stories: Widget limit, and on a phone.

A Files page holds at most 12 widgets. At 12, the gallery stays open, a
line above the categories says "A Files page holds up to 12 widgets.
Remove one to add another.", and every remaining card stays listed with
Add disabled. Add widget stays enabled so the reason can be read. The
limit counts the draft layout's rows, and adding refuses past it.

## Added widgets

Stories: Added widgets, and on a phone.

The saved Files layout after drafts and largest files were added, at their
fixed sizes among the six defaults. See all appears only where the
library has the filter or order.

## Phone, editing the layout

Story: Editing on a phone.

On a phone, Edit layout opens full screen titled “Edit layout”, with Back in
the header. Each row takes one line: a grip, the widget's name, then Move
up, Move down and Remove at the row's end, all 44px; a long name
truncates with an ellipsis before it pushes the buttons. Move up is
disabled on the first row and Move down on the last, and the grip uses the
same pointer and keyboard move as on a computer. Add widget sits above the
rows and opens the gallery in a sheet. There is no size control on Files
widgets. Cancel restores the saved order. Save and Cancel stack full width
at the foot, Save first, and Save writes the same layout a computer shows.
A layout conflict keeps the same choice in a full-screen dialog, actions
stacked, Save mine first.

Stories in Storybook

- Results shelf on a phone
- Editing on a phone
- Editing · a widget moved on a phone
- Widget gallery on a phone
- Two widgets added on a phone
- Widget limit on a phone
- Added widgets on a phone
- Layout changed on a phone
