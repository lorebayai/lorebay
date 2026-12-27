# The refusals lorebay-core words for files.

file-scan-unfinished =
    { $why ->
        [encrypted] [qaa] { $file } is encrypted, so Lorebay can't check it for secrets; store it unencrypted or record a link.
        [not_utf8] [qaa] { $file } isn't valid UTF-8, so Lorebay can't check it for secrets; store it as UTF-8 or record a link.
        [text_layer] [qaa] Lorebay couldn't read { $file }'s text layer to check it for secrets; store it again or record a link.
       *[office] [qaa] Lorebay couldn't read { $file }'s text to check it for secrets; store it again or record a link.
    }
    .title = [qaa] Scan unfinished
