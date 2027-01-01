# Editor

The Editor screen's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.

## Editor

Contributors can change the title, summary, folder, kind and Markdown body.
The title is editable in the colored cover, alongside `Draft saved` when a
draft of an existing entry is kept in this browser, `⋯`, `✕` and the action
button. Search and New entry stay visible while editing. In one sentence sits
directly below the cover. A new entry shows `Folder` in the body from the
start; an existing entry keeps `Folder` and `Delete draft` inside `⋯`. A row
of working formatting tools sits above a Markdown field that grows with the
text. Closing an existing entry's draft with `✕` keeps it in this browser
for the current person and shows `Your draft` with `Go on` on the entry.
Send for approval, Publish (`Publish?`), Restore (`Restore this version?`)
and `Review my edits` open in the shared 460px question modal on a computer
and bottom sheet on a phone.

Stories in Storybook

- Contributor editor
- Ask for approval preview
- Proposal Phone

## Editor, as a lead

The editor shows placement and Rules limit as the lead edits. The lead can
review and publish their changes. Unsaved changes stay when the entry moves.

A conflict lists each changed part, path, title, summary and kind, before and
after, with the body's difference, and offers a choice of draft. Use latest
version takes every part; Keep my draft keeps what the person changed. A
Contributor's editor does the same.

Before the choice, the conflict says what Keep my draft does with the newer
changes. It names any parts both writers changed, says the draft replaces
those parts in full, and shows their difference from the version in force.
When the parts differ, it reads "Keeping your draft keeps Dana Brooks’s changes too."
When the server can merge the edits, the editor shows the merged draft, the
difference from the version in force, and Undo. The writer publishes the draft
after reviewing it.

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

## Editor on a phone

The editor fills the screen with Close and the editable title in the
colored cover. In one sentence comes first. For a new entry, Folder shows
its folder or "Choose a folder". For an existing entry, Folder sits in
the cover's options along with formatting tools and Preview. Publish or
Send for approval sits at the foot. Contributor, rule, and
restriction notes sit in the scrolling body above it. Confirmations open
over the editor.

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
