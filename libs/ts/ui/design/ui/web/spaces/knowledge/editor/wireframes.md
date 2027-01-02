# Editor

The Editor screen's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.

## Editor

Contributors can change the title, summary, folder, kind and Markdown body.
The title is editable in the colored cover, alongside `Draft saved` when the
current draft (existing or new entry) is kept in this browser, `⋯`, `✕` and
the action button. Search and New entry stay visible while editing. A new entry
shows a compact `Folder` selector first (`In <folder>` or `Choose a folder`),
then `In one sentence` (`What it answers`), then a row of working formatting
tools above a formatted writing surface (`Write here`) that grows with the
text. No raw Markdown marks show by default; `Markdown` sits in `⋯` and opens
automatically with a one-line notice when the entry uses unsupported syntax. Similar
entries appear right under the title as a closed count (`N entries are close to
this`). An existing entry keeps `Folder` and `Delete draft` inside `⋯`.
Closing a saved draft with `✕` keeps it in this browser for the current person
(existing entries show `Your draft` with `Go on`; new entries resume when
opened again). Send for approval, Publish (`Publish?`), Restore (`Restore this
version?`), `Review my edits` and unresolved conflicts open in the shared 460px
question modal on a computer and bottom sheet on a phone, with 24px (20px on
phone) edges and no close button.

Stories in Storybook

- Contributor editor
- Ask for approval preview
- Proposal Phone

## Editor, as a lead

The editor shows placement and Rules limit as the lead edits. The lead can
review and publish their changes. Unsaved changes stay when the entry moves.

An unresolved conflict opens the shared question sheet naming the other writer
when known ("Dana changed this too"), stating what using the writer's draft
replaces, showing the relevant difference once, and offering "See Dana’s text"
and "Use mine" as equal buttons. When the server can merge independent edits,
the editor shows the merged draft, the difference from the version in force,
and Undo so the writer can review and publish it.

If the entry was removed while open in the editor, sending says who removed it
and when (where known), keeps everything typed, disables Publish or Ask for
approval until the person chooses, and offers Keep as a new entry. Choosing
Keep as a new entry switches the draft to a new ordinary entry with the typed
text kept, using a free path (such as adding `-2`) when the removed entry still
holds that path so the title can stay unchanged.

Stories in Storybook

- Editor
- Editor · phone
- Changed Since Opened
- Changed since opened · moved
- Changed since opened · title and summary
- Changed since opened · now a Rule
- Changed since opened · body and summary
- Changed since opened · long body
- Changed since opened · use latest
- Changed since opened · keep my draft
- Publish confirmation
- Non-Latin combining marks
- Attachment chosen
- Attachment sending
- Attachment connection failure
- Attachment connection failure on a phone
- Attachment too big
- Attachment moved partial
- Attachment long name on a phone

## Editor on a phone

The editor fills the screen with Close and the editable title in the
colored cover. For a new entry, a compact `Folder` selector (`In <folder>` or
"Choose a folder") comes first, followed by `In one sentence` (`What it
answers`) and `Write here`. For an existing entry, `Folder` sits in the cover's
options along with formatting tools and `Markdown`. A waiting change keeps its
actor line and white `Review` button above the summary. Publish or Send for
approval sits at the foot. Contributor, rule, and restriction notes sit in the
scrolling body above it. Confirmations and unresolved conflicts open as bottom
sheets over the editor.

Choosing New folder in an existing entry's options closes the sheet and
focuses New folder name in the form.

Stories in Storybook

- Editor on a phone
- New entry on a phone
- Contributor editor on a phone
- Publish confirmation on a phone

## Earlier versions on a phone

Pick a version in the folded list. Restore and Not me sit in reach at the
foot, with the same confirmations and refusals as on a computer.

Stories in Storybook

- Entry history · earlier version on a phone
- Contributor · propose a restore on a phone
- Restore · path taken on a phone
