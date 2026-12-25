# The refusals lorebay-core words for pages.

comment-label-proposal = the change to { $key }
comment-label-result = { $task }'s result
comment-not-author = Comment { $number } on { $label } is { $author }'s; only { $author } can change it.
    .title = Comment author only
comment-not-offered = Comments go on files, Knowledge entries and proposals, and task results.
    .title = Comments unavailable
comment-text-removed-detail = An Owner removed the text of comment { $number } on { $label }, so it can't be edited.
comment-too-long = A comment holds up to 5,000 characters; yours has { $actual }.
    .title = Comment too long
core-access-role-not-allowed-comment-viewer = Viewers in { $space } can read comments but not write them.
core-not-found-generic-comment = Not found.
core-not-found-generic-pin = Record not found.
core-server-feature-unsupported-comments = This server does not offer comments.
core-server-feature-unsupported-pins = Pins are unavailable.
core-validation-failed-comment-blank = Write a comment.
core-validation-failed-comment-confirm = Confirm that this comment's text can't be brought back.
core-validation-failed-comment-confirm-preview = The text of comment { $number } on { $label } will be removed, and can't be brought back.
core-validation-failed-comment-cursor = The comment cursor is invalid.
core-validation-failed-comment-nul = A comment cannot contain a NUL character.
core-validation-failed-cursor = Send a cursor this list returned.
core-validation-failed-pin-limit = Choose a limit from 1 to 100.
core-validation-failed-pin-target = Send a valid record target.
core-validation-failed-pin-target-address = Send a valid record address.
core-validation-failed-pin-target-ambiguous = More than one record matches. Use its key or ID.
core-validation-failed-pin-target-key = Send a record key or ID.
core-validation-failed-pin-version = Choose one positive file version.
pin-not-offered = Pins hold goals, Knowledge entries, live views, files and links.
    .title = Pin not offered
pin-not-pinned = { $target } isn't pinned in { $space }.
    .title = Record not pinned
pin-place-out-of-range =
    { $count ->
        [one] { $space } has { $count } pin; choose a place from 1 to { $count }.
       *[other] { $space } has { $count } pins; choose a place from 1 to { $count }.
    }
    .title = Pin place out of range
previews-not-ready = This preview is still being prepared.
    .title = Preview not ready
