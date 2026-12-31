# The refusals lorebay-core words for Knowledge.
link-version-not-kept = «Version { $requested } isn't kept. This is version { $current }.»
knowledge-moved-notice = [qaa] This entry moved to { $path }.

knowledge-erase-role-required = [qaa] Only an Owner of { $space } can erase Knowledge.
knowledge-erase-confirm = [qaa] Erase this entry for good? What agents already hold in their own tools can't be recalled.
knowledge-confirm-mismatch = [qaa] The name doesn't match the entry's name exactly.
    .title = Name does not match
knowledge-erased-reason = [qaa] The Knowledge it changed was erased.
knowledge-erase-entry-prompt = [qaa] Erase the Knowledge entry for good
knowledge-erase-entry-key = [qaa] Erase { $name } ({ $key }) for good
knowledge-erase-entry-folder = [qaa] Erase { $name } ({ $key }, in { $folder }) for good
knowledge-erasure-scope-expanded = [qaa] Erasing this version would now erase the whole entry. Ask for approval again so an Owner can review the whole-entry erasure.
knowledge-erase-versions = [qaa] Versions: { $count }
knowledge-erase-proposals = [qaa] Proposals: { $count }
knowledge-erase-comments = [qaa] Comments and replies: { $count }
knowledge-erase-pins = [qaa] Pins: { $count }
knowledge-erase-copies = [qaa] The entry, History, search, map, Rules and outlines lose this Knowledge. What agents already hold in their own tools can't be recalled.
knowledge-name-taken-proposal = [qaa] A proposal for this name is waiting for review ({ $request }).

knowledge-erase-version-copies = [qaa] This version and any change that wrote it lose their text, rationale, revisions, comments, replies and pins. History keeps the erased line and any decision stays. Open proposals based on it are withdrawn. What agents already hold in their own tools can't be recalled.
knowledge-erase-reopened = [qaa] The reopened change that wrote this version is withdrawn.
knowledge-erase-reopened-closes = [qaa] The reopened change that wrote this version is withdrawn, and its open request closes.
knowledge-erase-only-version = [qaa] This is the entry's only remaining version, so the entry is erased.
knowledge-erase-removal-version = [qaa] v{ $version } is the entry's removal and holds no text. Erase the entry or one of its versions.
knowledge-erase-rules-fallback = [qaa] v{ $version } is back in force as a plain entry, since as a Rule it would pass the Rules' 10,000-character limit. A lead can mark it a Rule again once there is room.
knowledge-erase-version = [qaa] Version: v{ $version }

knowledge-proposal-open = [qaa] Proposal { $proposal } is still open. Decide or withdraw it before erasing its text.
knowledge-erase-proposal-copies = [qaa] The proposal loses its text, rationale, revisions, comments, replies and pins. Its decision stays. What agents already hold in their own tools can't be recalled.
knowledge-proposal-erased = [qaa] Change erased by { $person } · { $date }
knowledge-proposal-erased-unknown = [qaa] Change erased · { $date }
knowledge-erase-proposal-confirm = [qaa] Erase this proposal's text for good? What agents already hold in their own tools can't be recalled.
core-feed-knowledge-moved = [qaa] Moved { $title }
core-feed-knowledge-moved-removed = [qaa] Moved a removed Knowledge entry

knowledge-move-effect =
    { $count ->
        [one] [qaa] 1 entry links here; its links redirect to the new path.
       *[other] [qaa] { $count } entries link here; their links redirect to the new path.
    }
core-knowledge-batch-not-viewed = [qaa] View every proposal in the batch before approving all ({ $viewed } of { $of } viewed).
core-knowledge-step-up-required = [qaa] Approve this Rule change on the step-up page.
knowledge-erase-outcome = [qaa] Outcome
personal-context-save-disclosure = [qaa] Tools that post only to you in this space receive this text automatically, including tools already connected. Review or disconnect them in My agents. Each tool's own data terms apply.
