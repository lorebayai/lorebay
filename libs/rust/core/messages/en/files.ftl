# The refusals lorebay-core words for files.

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
file-gone-deleted = File version deleted.
file-gone-deleted-at = deleted by a former member · { $at }
file-gone-deleted-by = deleted by { $by } · { $at }
file-gone-erased = File version erased.
file-gone-removed = File version removed.
file-scan-unfinished =
    { $why ->
        [encrypted] { $file } is encrypted, so Lorebay can't check it for secrets; store it unencrypted or record a link.
        [not_utf8] { $file } isn't valid UTF-8, so Lorebay can't check it for secrets; store it as UTF-8 or record a link.
       *[text_layer] Lorebay couldn't read { $file }'s text layer to check it for secrets; store it again or record a link.
    }
    .title = Scan unfinished
file-secret-found =
    { $place ->
        [page] { $file } holds a secret on page { $number }; remove it and store again.
       *[line] { $file } holds a secret on line { $number }; remove it and store again.
    }
    .title = Secret found
file-version-deleted = The file version was deleted.
    .title = File refused
