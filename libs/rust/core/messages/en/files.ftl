# The refusals lorebay-core words for files.

agent-file-not-found = File not found
agent-file-not-uploaded = The file content has not been uploaded
core-access-role-not-allowed-storage = Only Owners and Admins of { $space } can see its storage.
core-export-expired = This export has expired. Start a new one for a fresh copy.
core-export-idempotency-key-required = Send an Idempotency-Key to do this.
core-export-not-found = Export not found
core-export-not-starter = Only { $starter }, who started this export, can save it.
core-export-not-starter-former = Only a former member, who started this export, can save it.
core-export-role-org-permission = Only people with export permission for { $name } can export it.
core-export-role-space-owner = Only an Owner of { $name } can export it.
core-export-running = An export of { $name } is already running, started by { $starter } at { $time }.
core-export-running-former = An export of { $name } is already running, started by a former member at { $time }.
core-export-voided = Content was removed from { $name } since this export was made. Export it again for a fresh one.
core-export-voided-space-deleted = This export was voided because its space was deleted.
core-server-feature-unsupported-uploads = This Lorebay server doesn't support uploads past { $limit }. Record a link instead.
core-validation-failed-file-filter-default = Expected a task and file name in T-1/file form.
core-validation-failed-file-filter-space-id = This ID and this name are for different records. Send the ID alone.
core-validation-failed-file-filter-task = Expected a task key or ID.
core-validation-failed-file-filter-view = Choose results.
core-validation-failed-file-not-check = Only a file attached to a check can be removed here.
core-validation-failed-file-not-copy = { $file } isn't a copy stored on { $task }.
core-validation-failed-file-not-copy-on-task = Choose a copy stored on { $task }.
core-validation-failed-file-remove-preview = Confirm removing this file from its check.
core-validation-failed-file-text-address-secret = Must not contain a secret.
core-validation-failed-file-text-dot-name = Must not be "." or "..".
core-validation-failed-file-text-hidden-characters = The file's name must not contain hidden characters, text-direction controls, or line breaks.
core-validation-failed-file-text-invalid-timestamp = Must be an RFC 3339 timestamp.
core-validation-failed-file-text-key-shaped-name = Must not start with a level shaped like a file key, such as F-3.
core-validation-failed-file-text-not-http = Must be an http or https URL.
core-validation-failed-file-text-too-many-bytes = Text has { $actual } bytes; the limit is { $max }.
core-validation-failed-file-text-too-many-people = Must list at most { $max } people.
core-validation-failed-sent-below-received = The reported size is below the received bytes
core-validation-payload-too-large-part = The part exceeds the size limit
file-gone-deleted = File version deleted.
file-gone-deleted-at = deleted · { $at }
file-gone-deleted-at-reason = deleted · { $at } · { $reason }
file-gone-deleted-by = deleted by { $by } · { $at }
file-gone-deleted-by-reason = deleted by { $by } · { $at } · { $reason }
file-gone-deleted-reason = deleted · { $reason }
file-gone-deleted-version = v{ $version } deleted
file-gone-deleted-version-at = v{ $version } deleted · { $at }
file-gone-deleted-version-at-reason = v{ $version } deleted · { $at } · { $reason }
file-gone-deleted-version-by = v{ $version } deleted by { $by } · { $at }
file-gone-deleted-version-by-reason = v{ $version } deleted by { $by } · { $at } · { $reason }
file-gone-deleted-version-reason = v{ $version } deleted · { $reason }
file-gone-erased = File version erased.
file-gone-erased-at = erased · { $at }
file-gone-erased-version = v{ $version } erased
file-gone-erased-version-at = v{ $version } erased · { $at }
file-gone-removed = File version removed.
file-gone-removed-at = removed · { $at }
file-gone-removed-by = removed by { $by } · { $at }
file-gone-removed-version = v{ $version } removed
file-gone-removed-version-at = v{ $version } removed · { $at }
file-gone-removed-version-by = v{ $version } removed by { $by } · { $at }
file-larger-than-declared = The file is larger than its declared size
    .title = File refused
file-part-changed = The unfinished part has different bytes
    .title = File refused
file-part-misaligned = A part before the last must contain whole frames and be at least 5 MiB
    .title = File refused
file-page-unread =
    { $gap ->
        [part] Page { $page }: some of its text can't be read
       *[whole] Page { $page }: its text can't be read
    }
file-scan-unfinished =
    { $why ->
        [encrypted] { $file } is encrypted, so Lorebay can't check it for secrets; store it unencrypted or record a link.
        [not_pdf] Lorebay couldn't read { $file } as a PDF to check it for secrets; store a valid PDF or record a link.
        [not_utf8] { $file } isn't valid UTF-8, so Lorebay can't check it for secrets; store it as UTF-8 or record a link.
        [office] Lorebay couldn't read { $file }'s text to check it for secrets; store it again or record a link.
       *[text_layer] Lorebay couldn't read { $file }'s text layer to check it for secrets; record a link instead.
    }
    .title = Scan unfinished
file-secret-found =
    { $reader ->
        [person] { $place ->
            [page] { $file } holds a secret on page { $number }; remove it and attach again.
           *[line] { $file } holds a secret on line { $number }; remove it and attach again.
        }
       *[agent] { $place ->
            [page] { $file } holds a secret on page { $number }; remove it and store again.
           *[line] { $file } holds a secret on line { $number }; remove it and store again.
        }
    }
    .title = Secret found
file-store-ended = The store has ended
    .title = File refused
file-store-incomplete = The store is incomplete
    .title = File refused
file-store-name-taken = This name was taken while the file was uploading. Start the upload again to use the next available name.
    .title = File refused
file-preview-over-limit = { $size }; previews stop at { $limit }
file-text-cut = first { $limit } of { $total }
file-too-large = { $name } is { $size }; this server takes files up to { $limit }. Record a link instead.
    .title = File refused
file-version-deleted = The file version was deleted.
    .title = File refused
file-version-not-kept = v{ $asked } isn't kept. You're reading v{ $current }, the current version.
step-create-export = { $device } wants to export { $target }
step-create-export-action = Start export
step-create-export-confirmed = { $device } can export { $target } now
step-save-export = { $device } wants to save the export of { $target }
step-save-export-action = Save export
step-save-export-confirmed = { $device } can save the export of { $target } now
storage-keys-unavailable = Couldn't open this file. Try again in a moment.
    .title = Keys unavailable

file-delete-confirm = Its contents will be deleted for good.
file-delete-reason = Give a one-line reason for deleting this version.
file-delete-approval = Delete { $file } v{ $version } in { $space }
file-restored-from = restored by { $name } from v{ $version }
file-restore-leads = Only an owner or admin of { $space } restores a version. Who can: { $names }.
file-restore-task-not-done = { $task } isn't Done, so its files can't be restored.
file-restore-task-file = Choose a stored file on a task.
file-link-required = Choose a link record.
file-missing-description = a description of { $name }
file-missing-text = a text rendition of { $name }, if its words matter
file-version-invalid = Choose a version of this file.

file-trim-confirm = Confirm this count to trim older versions.
file-trim-plan-expired = This trim's count is out of date. Count again, then trim.
file-trim-reason = Give a reason for trimming.
file-trim-role = Only Owners and Admins of { $space } can trim older versions.
file-trim-running = A trim of { $space } is already running. Try again once it ends.
file-trim-unsupported = This server doesn't offer trimming.
file-trim-approval = Trim older file versions in { $space }?
export-space-archived = Archived: { $at }
export-space-archived-by = Archived: { $at } by { $by }
export-space-state = State: { $state }
