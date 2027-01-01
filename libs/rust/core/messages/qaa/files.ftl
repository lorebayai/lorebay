# The refusals lorebay-core words for files.

file-scan-unfinished =
    { $why ->
        [encrypted] [qaa] { $file } is encrypted, so Lorebay can't check it for secrets; store it unencrypted or record a link.
        [not_pdf] [qaa] Lorebay couldn't read { $file } as a PDF to check it for secrets; store a valid PDF or record a link.
        [not_utf8] [qaa] { $file } isn't valid UTF-8, so Lorebay can't check it for secrets; store it as UTF-8 or record a link.
        [office] [qaa] Lorebay couldn't read { $file }'s text to check it for secrets; store it again or record a link.
       *[text_layer] [qaa] Lorebay couldn't read { $file }'s text layer to check it for secrets; record a link instead.
    }
    .title = [qaa] Scan unfinished
file-missing-description = [qaa] a description of { $name }
file-missing-text = [qaa] a text rendition of { $name }, if its words matter
