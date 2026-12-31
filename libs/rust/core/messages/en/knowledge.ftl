# The refusals lorebay-core words for Knowledge.

core-validation-failed-knowledge-display-name = Expected a display name without control characters or surrounding whitespace.
core-validation-failed-knowledge-key-shaped-name = Choose a path whose first level isn't shaped like an entry key, such as K-3, or an ID.
core-validation-failed-knowledge-multiple-lines = Must be one line.
core-validation-failed-knowledge-no-changes = Provide path, name, summary, content or rule.
core-validation-failed-knowledge-not-accepted = This field is not accepted.
core-validation-failed-knowledge-path = Expected nonempty path levels without dot levels, control characters or surrounding whitespace.
core-validation-failed-knowledge-path-change = Move an entry to change its path.
core-validation-failed-knowledge-reserved-name = Choose a path whose first level isn't health, proposals, propose or rules.
core-validation-failed-knowledge-rollback-version = Choose an existing content version to roll back to.
core-validation-failed-knowledge-target = Provide exactly one of path and key.
core-validation-failed-knowledge-not-me-target = Provide exactly one of version and mark.
core-validation-failed-knowledge-files = Choose distinct IDs of files attached to this entry.
knowledge-difference-attaches-file = Attaches { $file }
knowledge-difference-removes-file = Removes { $file }
core-validation-failed-knowledge-too-many-chars =
    { $field ->
        [path] The path is { $actual } characters; the limit is { $limit }.
        [name] The name is { $actual } characters; the limit is { $limit }.
        [summary] The summary is { $actual } characters; the limit is { $limit }.
        [content] The body is { $actual } characters; the limit is { $limit }.
       *[rationale] The rationale is { $actual } characters; the limit is { $limit }.
    }
core-validation-failed-knowledge-version = Provide a positive version.
knowledge-entry-removed = Entry was removed.
    .title = Entry removed
knowledge-moved-notice = This entry moved to { $path }.
knowledge-name-taken = Knowledge name is already in use
knowledge-name-taken-deleted = Knowledge name is already in use by a deleted entry; roll it back instead
knowledge-name-taken-proposal = A proposal for this name is waiting for review ({ $request }).
knowledge-not-found = Knowledge entry not found
knowledge-rules-limit-reached = This Rule needs { $needed }% of the Rules limit; { $left }% is left.
    .title = Rules limit reached
knowledge-version-changed = Knowledge entry changed since you opened it; version { $current_version } is in force.
    .title = Version changed
link-version-not-kept = Version { $requested } isn't kept. This is version { $current }.
knowledge-version-restored-by = restored by { $person } from v{ $version }
knowledge-version-taken-back-by = v{ $version } taken back by { $person } (Not me)
export-knowledge-approver = Approver: { $person }
export-knowledge-author-agent = Author: { $agent } (for { $person })
export-knowledge-author-person = Author: { $person }
export-knowledge-date = Date: { $at }
export-knowledge-put-back = { $line }
export-knowledge-version = Version: v{ $version }
request-invalid-query-knowledge-filter = Provide either a valid prefix or a nonempty keyword without NUL bytes, not both.
request-invalid-query-knowledge-health-flag = Choose change_waiting, broken_link, review_date_passed, changed_since_marked_up_to_date, orphaned or unused.
request-invalid-query-knowledge-health-folder = Provide a valid folder path.
knowledge-flag-change-waiting =
    { $count ->
        [one] 1 change waiting
       *[other] { $count } changes waiting
    }
knowledge-flag-broken-link =
    { $count ->
        [one] 1 link broken
       *[other] { $count } links broken
    }
knowledge-flag-changed-since-marked-up-to-date = Changed since marked up to date
knowledge-flag-orphaned = Orphaned
knowledge-flag-unused = Unused
knowledge-flag-review-date-passed = Review date passed · { $date }
knowledge-own-version-mark = An owner or admin may mark this up to date.
knowledge-invalid-mark-batch = Send between 1 and { $limit } entries to mark up to date.
knowledge-invalid-mark-version-conflict = Each entry in one request may only carry one version.
knowledge-invalid-review-date = Provide a calendar date as YYYY-MM-DD, or null to clear it.
knowledge-mark-up-to-date-not-allowed = You need write access to mark Knowledge entries up to date.
knowledge-mark-self-relay = { $name } isn't marked up to date yet. { $agent } wrote its version in force, so { $person } marks it up to date themselves or through another of their agents.
knowledge-take-back-mark = Takes the mark off { $name }.
knowledge-take-back-mark-raises-review-date = Raises Review date passed again.
knowledge-take-back-mark-raises-changed = Raises Changed since marked up to date again.

core-access-role-not-allowed-personal-context-viewer = Viewer in { $space } · set by { $space }. You can only read Personal context.
core-not-found-generic-personal-context-proposal = This private proposal doesn't exist or you don't have access.
core-validation-failed-personal-context-blank = Enter some text.
core-validation-failed-personal-context-blank-selection = Choose at least one line with text.
core-validation-failed-personal-context-confirm-delete = Review the deletion before continuing.
core-validation-failed-personal-context-confirm-share = Review who will see these lines before sending.
core-validation-failed-personal-context-exact-suggestion = Save the exact suggestion you showed { $person }.
core-validation-failed-personal-context-line-range = Choose consecutive lines from 1 to { $count }.
core-validation-failed-personal-context-needs-editing = These lines need editing before you can share them.
core-validation-failed-personal-context-no-change = This proposal would change nothing.
core-validation-failed-personal-context-no-saved = There is no saved Personal context.
core-validation-failed-personal-context-nul-byte = Remove the null character.
core-validation-failed-personal-context-owner-selector = Choose a space. Personal context always belongs to you.
core-validation-failed-personal-context-revision-required = Read your Personal context first.
core-validation-failed-personal-context-share-path = Choose a valid folder and page name outside existing pages.
core-validation-failed-personal-context-summary-range = Give a one-line summary of 1 to { $limit } characters.
core-validation-failed-personal-context-summary-too-long = The summary is { $actual } characters; the limit is { $limit }.
core-validation-failed-personal-context-too-many-chars = Personal context is { $actual } characters. The limit is { $limit }.
knowledge-agent-only = Only a personal agent can suggest a private change. Save your text directly.
    .title = Not allowed
knowledge-context-changed = Your Personal context changed. Read it again before continuing.
    .title = Conflict
knowledge-context-proposal-pending = A Personal context proposal is already waiting in { $space }. Wait for { $person } to decide before suggesting another change.
    .title = Conflict
knowledge-detected-line-hidden =
    { $count ->
        [one] { $count } hidden character detected on line { $line }.
       *[other] { $count } hidden characters detected on line { $line }.
    }
knowledge-detected-line-secret =
    { $count ->
        [one] { $count } secret detected on line { $line }. Rotate it.
       *[other] { $count } secrets detected on line { $line }. Rotate them.
    }
knowledge-path-taken = An entry already holds { $path }. Choose another folder and page name.
    .title = Path taken
knowledge-personal-context-delete-effect = Delete your Personal context and discard any pending proposal in { $space }? Changes already sent to Knowledge stay there.
personal-context-save-disclosure = Tools that post only to you in this space receive this text automatically, including tools already connected. Review or disconnect them in My agents. Each tool's own data terms apply.
knowledge-personal-context-share-audience = Your party and people who can decide the change can review it when you send it. Everyone in { $space } can read it after approval.
knowledge-proposal-changed = Proposal changed since you opened it.
    .title = Proposal changed
knowledge-removed-by = Removed by { $by } · { $at }
knowledge-removed-line-hidden =
    { $count ->
        [one] { $count } hidden character removed on line { $line }.
       *[other] { $count } hidden characters removed on line { $line }.
    }
knowledge-removed-line-secret =
    { $count ->
        [one] { $count } secret removed from Personal context on line { $line }. Rotate it.
       *[other] { $count } secrets removed from Personal context on line { $line }. Rotate them.
    }
knowledge-removed-more = And { $count } more.
knowledge-removed-summary-hidden =
    { $count ->
        [one] { $count } hidden character removed from the summary.
       *[other] { $count } hidden characters removed from the summary.
    }
knowledge-removed-summary-secret =
    { $count ->
        [one] { $count } secret removed from the summary. Rotate it.
       *[other] { $count } secrets removed from the summary. Rotate them.
    }
knowledge-sentences = { $first } { $rest }
token-personal-context-not-allowed = Personal tokens can't use Personal context. Use your own CLI sign-in.
    .title = Not allowed

knowledge-erase-role-required = Only an Owner of { $space } can erase Knowledge.
knowledge-erase-confirm = Erase this entry for good? What agents already hold in their own tools can't be recalled.
knowledge-confirm-mismatch = The name doesn't match the entry's name exactly.
    .title = Name does not match
knowledge-erased-reason = The Knowledge it changed was erased.
knowledge-erase-entry-prompt = Erase the Knowledge entry for good
knowledge-erase-entry-key = Erase { $name } ({ $key }) for good
knowledge-erase-entry-folder = Erase { $name } ({ $key }, in { $folder }) for good
knowledge-erasure-scope-expanded = Erasing this version would now erase the whole entry. Ask for approval again so an Owner can review the whole-entry erasure.
knowledge-erase-versions = Versions: { $count }
knowledge-erase-proposals = Proposals: { $count }
knowledge-erase-comments = Comments and replies: { $count }
knowledge-erase-pins = Pins: { $count }
knowledge-erase-copies = The entry, History, search, map, Rules and outlines lose this Knowledge. What agents already hold in their own tools can't be recalled.

core-feed-approval-relay = { $approval }, relayed by { $agent }

knowledge-erase-version-copies = This version and any change that wrote it lose their text, rationale, revisions, comments, replies and pins. History keeps the erased line and any decision stays. Open proposals based on it are withdrawn. What agents already hold in their own tools can't be recalled.
knowledge-erase-reopened = The reopened change that wrote this version is withdrawn.
knowledge-erase-reopened-closes = The reopened change that wrote this version is withdrawn, and its open request closes.
knowledge-erase-only-version = This is the entry's only remaining version, so the entry is erased.
knowledge-erase-removal-version = v{ $version } is the entry's removal and holds no text. Erase the entry or one of its versions.
knowledge-erase-rules-fallback = v{ $version } is back in force as a plain entry, since as a Rule it would pass the Rules' 10,000-character limit. A lead can mark it a Rule again once there is room.
knowledge-erase-version = Version: v{ $version }

knowledge-proposal-open = Proposal { $proposal } is still open. Decide or withdraw it before erasing its text.
knowledge-erase-proposal-copies = The proposal loses its text, rationale, revisions, comments, replies and pins. Its decision stays. What agents already hold in their own tools can't be recalled.
knowledge-proposal-erased = Change erased by { $person } · { $date }
knowledge-proposal-erased-unknown = Change erased · { $date }
knowledge-erase-proposal-confirm = Erase this proposal's text for good? What agents already hold in their own tools can't be recalled.
core-feed-knowledge-moved = Moved { $title }
core-feed-knowledge-moved-removed = Moved a removed Knowledge entry

knowledge-move-effect =
    { $count ->
        [one] 1 entry links here; its links redirect to the new path.
       *[other] { $count } entries link here; their links redirect to the new path.
    }
core-knowledge-batch-not-viewed = View every proposal in the batch before approving all ({ $viewed } of { $of } viewed).
core-knowledge-step-up-required = Approve this Rule change on the step-up page.
knowledge-erase-outcome = Outcome

core-validation-failed-knowledge-file-count = A call can add at most 10 files.
