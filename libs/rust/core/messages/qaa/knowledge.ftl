# The refusals lorebay-core words for Knowledge.
link-version-not-kept = «Version { $requested } isn't kept. This is version { $current }.»
knowledge-moved-notice = [qaa] This entry moved to { $path }.

knowledge-erase-role-required = [qaa] Only an Owner of { $space } can erase Knowledge.
knowledge-erase-confirm = [qaa] Erase this entry for good? What agents already hold in their own tools can't be recalled.
knowledge-confirm-mismatch = [qaa] The name doesn't match the entry's name exactly.
    .title = Name does not match
knowledge-erased-reason = [qaa] The Knowledge it changed was erased.
knowledge-erase-versions = [qaa] Versions: { $count }
knowledge-erase-proposals = [qaa] Proposals: { $count }
knowledge-erase-comments = [qaa] Comments and replies: { $count }
knowledge-erase-pins = [qaa] Pins: { $count }
knowledge-erase-copies = [qaa] The entry, History, search, map, Rules and outlines lose this Knowledge. What agents already hold in their own tools can't be recalled.
knowledge-name-taken-proposal = [qaa] A proposal for this name is waiting for review ({ $request }).
core-feed-knowledge-moved = [qaa] Moved { $title }
core-feed-knowledge-moved-removed = [qaa] Moved a removed Knowledge entry

knowledge-move-effect =
    { $count ->
        [one] [qaa] 1 entry links here; its links redirect to the new path.
       *[other] [qaa] { $count } entries link here; their links redirect to the new path.
    }

core-knowledge-batch-not-viewed = [qaa] View every proposal in the batch before approving all ({ $viewed } of { $of } viewed).
core-knowledge-step-up-required = [qaa] Approve this Rule change on the step-up page.
