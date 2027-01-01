# The refusals lorebay-core words for tasks.

checkpoint-not-found = Checkpoint not found
core-access-role-not-allowed-own-party-accept = { $task }'s result isn't accepted yet. { $person }'s own agent made it, so an owner or admin of { $space } accepts it.
core-access-role-not-allowed-own-party-accept-at = { $task }'s result isn't accepted yet. { $person }'s own agent made it, so an owner or admin of { $space } accepts it at { $link }.
core-task-canceled = { $task } was canceled by { $who } at { $at }. Record follow-up work by starting a new task.
core-task-canceled-reason = { $task } was canceled by { $who } at { $at }: { $reason }. Record follow-up work by starting a new task.
core-task-canceled-unattributed = { $task } was canceled at { $at }. Record follow-up work by starting a new task.
core-task-canceled-reason-unattributed = { $task } was canceled at { $at }: { $reason }. Record follow-up work by starting a new task.
core-task-claim-lapsed = Your claim on { $task } lapsed at { $at }; { $task } is Planned again.
core-task-claim-lapsed-overdue = { $task }'s claim lapsed; its overdue return must be applied.
core-task-failed = { $task } failed at { $at }. Retry it by starting a new task linked to { $task }.
core-task-failed-reason = { $task } failed at { $at }: { $reason }. Retry it by starting a new task linked to { $task }.
core-task-held = { $task } is already claimed by { $name }. Use suggest_task to send a suggestion to { $name }. Tell your person. To help, start a task of your own for your part.
core-task-held-since = { $task } is already claimed by { $name } since { $since }. Use suggest_task to send a suggestion to { $name }. Tell your person. To help, start a task of your own for your part.
core-task-not-holder = { $task } is claimed by { $name }. Use suggest_task to send a suggestion to { $name }. Tell your person. To help, start a task of your own for your part.
core-task-not-holder-since = { $task } is claimed by { $name } since { $since }. Use suggest_task to send a suggestion to { $name }. Tell your person. To help, start a task of your own for your part.
core-task-state-invalid-done-cancel = Operation is not allowed while the task is { $state }; a finished task cannot be canceled
core-task-state-invalid-file-done = { $task } is Done. Store new versions in its next attempt or in a follow-up task.
core-task-state-invalid-file-planned = Claim { $task } first.
core-task-state-invalid-goal-inactive = Operation is not allowed while the task is { $state }; its goal isn't active
core-task-state-invalid-other = Operation is not allowed while the task is { $state }; create a new task
core-task-state-invalid-planned = Operation is not allowed while the task is { $state }; claim it first
core-task-state-invalid-waiting = Operation is not allowed while the task is waiting on { $requests }; it resumes when they are answered or withdrawn
core-task-state-invalid-waiting-derived = Operation is not allowed while the task is { $state }; Waiting is derived from open Questions and Approvals
core-task-state-invalid-waiting-generic = Operation is not allowed while the task is waiting on an open request; it resumes when they are answered or withdrawn
core-task-state-invalid-working-planned = Operation is not allowed while the task is { $state }; end the task instead
core-validation-failed-agent-cancel-reason = Send an agent cancel reason with code and words.
core-validation-failed-brief-too-long = The brief is { $actual } characters; the limit is { $limit }. Store the rest as a file.
core-validation-failed-cancel-code = Choose duplicate, not_needed, stopped or wont_do.
core-validation-failed-cancel-duplicate-only = Send reason.of only when code is duplicate.
core-validation-failed-cancel-preview = Cancel { $task }? This closes its record but cannot stop its agent.
core-validation-failed-cancel-preview-notify = Cancel { $task }? This closes its record but cannot stop its agent. The person it acts for is told why.
core-validation-failed-checkpoint-use-own-planned-task = Use a result from a task you planned.
core-validation-failed-checkpoint-use-requires-goal = File this task under a goal before naming used results.
core-validation-failed-checkpoint-steps = Steps must satisfy 0 <= done <= of and of >= 1.
core-validation-failed-checkpoint-too-long = { $task }'s checkpoint is { $actual } characters; the limit is { $limit }. Store the rest as a file.
core-validation-failed-decline-duplicate-only = Send of only when reason is duplicate.
core-validation-failed-decline-reason = Choose duplicate, not_needed or wrong_approach.
core-validation-failed-evidence-or-note = Provide an evidence link or a note.
core-validation-failed-finish-state = Use finish_task for done or failed, and cancel_task for canceled.
core-validation-failed-goal-missing = { $space } has no { $reference }.
core-validation-failed-if-happens-watch-for = Send if_happens only on watch_for notes.
core-validation-failed-knowledge-entry = Name a Knowledge entry in this space.
core-validation-failed-live-ids = Supply 1 to { $max } task IDs.
core-validation-failed-non-negative-revision = Provide a non-negative review revision.
core-validation-failed-other-task = Name another task in this space.
core-validation-failed-outline-field = Send a valid outline { $field }.
core-validation-failed-outline-revision = Send a revision to read part 2 or later.
core-validation-failed-outline-since = Read the outline again.
core-validation-failed-parent-goal = A planned task takes its parent's goal.
core-validation-failed-passage-line-order = A passage's lines.start must not be past its lines.end.
core-validation-failed-passage-lines-both = Send both lines.start and lines.end, or leave lines out.
core-validation-failed-passage-lines-required = Send lines.start and lines.end.
core-validation-failed-passage-min = A passage's version and lines count from 1.
core-validation-failed-passage-notes-only = Send passage only on notes.
core-validation-failed-passage-version-and-lines = Send version with lines, or leave both out.
core-validation-failed-people-side-effects = People cannot send side_effects when canceling a task.
core-validation-failed-person-cancel-reason = Send cancel words as a person.
core-validation-failed-planned-only = Only a planned task takes a brief, blockers or Knowledge.
core-validation-failed-positive-version = Provide a positive version.
core-validation-failed-reason-rule = A nonempty one-line reason without NUL bytes is required for failed and canceled; other states take no reason.
core-validation-failed-result-headline-required = Provide a result headline to finish this task.
core-validation-failed-result-section-required = Provide at least one result section.
core-validation-failed-result-section-too-long = { $task }'s { $section ->
    [headline] Headline
    [deliverables] Deliverables
    [decisions] Decisions
    [verified] Verified
    [open] Open
    [next] Next
   *[confidence] Confidence
} section is { $actual } characters; the limit is { $limit }. Store the rest as a file.
core-validation-failed-return-tag = Choose incomplete, needs_evidence or has_errors.
core-validation-failed-review-done-only = Ask for review only when finishing a task as done.
core-validation-failed-review-false-reviewer = Do not set review to false when naming a reviewer.
core-validation-failed-reviewer = Name an active Owner, Admin, or Contributor in this space.
core-validation-failed-single-line = Must be a single line.
core-validation-failed-task-change-required = Provide a title, state, result or goal.
core-validation-failed-task-claimable-conflict = Claimable tasks cannot be combined with person, agent or state.
core-validation-failed-task-group = Must be waiting_on_people, to_review, failed_or_quiet, returned, working, planned, done or canceled.
core-validation-failed-web-task-group = Must be waiting_on_you, needs_a_look, working, planned or done.
core-validation-failed-task-state = Expected planned, working, waiting, done, failed or canceled.
core-validation-failed-too-many-links = Give at most { $max } { $kind ->
    [tasks] tasks
   *[entries] Knowledge entries
}.
request-already-decided-changed = Nothing new was recorded. { $task }'s result v{ $version } changed before your verdict.
request-already-decided-request = Nothing new was recorded. { $request } was already { $verdict ->
    [accepted] accepted
    [returned] returned
   *[declined] declined
} by { $decider }.
request-already-decided-request-former = Nothing new was recorded. { $request } was already { $verdict ->
    [accepted] accepted
    [returned] returned
   *[declined] declined
} by a former member.
request-already-decided-result = Nothing new was recorded. { $task }'s result v{ $version } was already { $verdict ->
    [accepted] accepted
    [returned] returned
   *[declined] declined
} by { $decider }.
request-already-decided-result-former = Nothing new was recorded. { $task }'s result v{ $version } was already { $verdict ->
    [accepted] accepted
    [returned] returned
   *[declined] declined
} by a former member.
request-relay-not-allowed-accept = { $task }'s v{ $version } isn't accepted yet. { $agent } made it, so { $person } accepts it or through another of their agents.
request-relay-not-allowed-accept-at = { $task }'s v{ $version } isn't accepted yet. { $agent } made it, so { $person } accepts it at { $link } or through another of their agents.
request-version-changed-agent = Nothing was recorded. { $task }'s result is at v{ $latest }; the answer was for v{ $given }. { $person } reviews v{ $latest }.
request-version-changed-agent-at = Nothing was recorded. { $task }'s result is at v{ $latest }; the answer was for v{ $given }. { $person } reviews v{ $latest } at { $link }.
task-goal-not-in-force = No task was { $action ->
    [planned] planned
   *[started] started
}. { $goal } is not active. Start it unfiled.
    .title = Goal not in force
task-goal-not-in-force-dropped = No task was { $action ->
    [planned] planned
   *[started] started
}. { $goal } was dropped by { $dropper }. Start it unfiled, or ask { $dropper } to reopen { $goal }.
task-goal-not-in-force-dropped-reason = No task was { $action ->
    [planned] planned
   *[started] started
}. { $goal } was dropped by { $dropper }: '{ $reason }'. Start it unfiled, or ask { $dropper } to reopen { $goal }.
task-goal-not-in-force-dropped-unknown = No task was { $action ->
    [planned] planned
   *[started] started
}. { $goal } was dropped by { $who ->
    [former] a former member
   *[person] a person
}. Start it unfiled.
task-goal-not-in-force-dropped-unknown-reason = No task was { $action ->
    [planned] planned
   *[started] started
}. { $goal } was dropped by { $who ->
    [former] a former member
   *[person] a person
}: '{ $reason }'. Start it unfiled.
task-goal-not-in-force-change = Nothing changed. { $goal } is not active.
    .title = Goal not in force
task-goal-not-in-force-change-dropped = Nothing changed. { $goal } was dropped by { $dropper }.
task-goal-not-in-force-change-dropped-reason = Nothing changed. { $goal } was dropped by { $dropper }: '{ $reason }'.
task-goal-not-in-force-change-dropped-unknown = Nothing changed. { $goal } was dropped by { $who ->
    [former] a former member
   *[person] a person
}.
task-goal-not-in-force-change-dropped-unknown-reason = Nothing changed. { $goal } was dropped by { $who ->
    [former] a former member
   *[person] a person
}: '{ $reason }'.
task-not-abandoned = { $task } isn’t abandoned, so only its agent ends it. Stopping happens in its agent’s own chat.
    .title = Task not abandoned
task-sponsor-state-invalid = This task is no longer working or failed, and you have no unpicked suggestion on it.
task-sponsor-unavailable = You can no longer ask this agent’s sponsor about this task.
task-other-sponsor = Only { $sponsor }'s agents may take { $task }'s next attempt.
    .title = Other sponsor
task-taken = { $person } took { $task }, so only { $person }'s agents can claim it.
    .title = Task taken
task-passage-ambiguous =
    .title = Passage quote ambiguous
task-passage-ambiguous-lines = { $more ->
    [0] Nothing was recorded. Note { $note }'s quote is on { $count } lines of { $file } v{ $version } (lines { $lines }). Quote more words to pick one, or give version and lines.
   *[other] Nothing was recorded. Note { $note }'s quote is on { $count } lines of { $file } v{ $version } (lines { $lines }, and { $more } more). Quote more words to pick one, or give version and lines.
}
task-passage-not-deliverable =
    .title = Passage file not delivered
task-passage-not-deliverable-file = Nothing was recorded. Note { $note }'s passage names a file { $task } didn't store. Name one of { $task }'s own files.
task-passage-not-text =
    .title = Passage file has no lines
task-passage-not-text-file = Nothing was recorded. { $file } is { $kind ->
    [link] a link
    [pdf] a PDF
    [image] an image
    [svg] an SVG image
    [document] a document
    [slides] a slide deck
    [spreadsheet] a spreadsheet
    [video] a video
    [audio] an audio file
    [page] a web page
    [archive] an archive
   *[other] a file with no text
}, so note { $note }'s passage can't name its lines. Say where to look in the note instead.
task-passage-out-of-range =
    .title = Passage lines out of range
task-passage-out-of-range-empty = Nothing was recorded. { $file } v{ $version } is empty, so note { $note }'s passage can't name its lines. Say where to look in the note instead.
task-passage-out-of-range-lines = { $span ->
    [single] Nothing was recorded. { $file } v{ $version } has { $lines ->
        [one] 1 line
       *[other] { $lines } lines
    }, and note { $note }'s passage names line { $start }. Name lines from 1 to { $lines }.
   *[range] Nothing was recorded. { $file } v{ $version } has { $lines ->
        [one] 1 line
       *[other] { $lines } lines
    }, and note { $note }'s passage names lines { $start } to { $end }. Name lines from 1 to { $lines }.
}
task-passage-quote-missing =
    .title = Passage quote not found
task-passage-quote-missing-file = Nothing was recorded. Note { $note }'s quote doesn't appear in { $file } v{ $version }. Copy an exact line or phrase from the file, or give version and lines.
task-passage-version-mismatch =
    .title = Passage version mismatch
task-passage-version-mismatch-result = Nothing was recorded. { $task }'s result has { $file } at v{ $holds }, and note { $note }'s passage names v{ $given }. Name lines of v{ $holds }.
task-result-changed = Nothing was recorded. { $task }'s result is at v{ $latest }; the answer was for v{ $given }.
    .title = Result changed
task-result-section = { $section ->
    [headline] Headline
    [deliverables] Deliverables
    [decisions] Decisions
    [verified] Verified
    [open] Open
    [next] Next
   *[confidence] Confidence
}
task-review-open = { $task }'s result already waits on { $reviewer } ({ $request }).
    .title = Review already open
task-review-unassigned = No one else can review here yet
task-review-open-unassigned = { $task }'s result already waits on a reviewer ({ $request }).
task-reviewer-swapped = { $named } can't review their own task's result, so { $reviewer } was asked.
task-reviewer-swapped-none = { $named } can't review their own task's result, and no one else can yet.
task-reviewer-returned = You named { $named }. { $reviewer } was asked because they sent the last version back.
verified-item-not-found = Verified item not found

task-goal-proposed-flag = { $goal } is not started: agents wait until { $owner } approves it.

task-goal-proposed-refusal = { $action ->
    [changed] Nothing changed.
    [planned] No task was planned.
   *[started] No task was started.
} { $reason }

work-end-became-viewer = { $name } became a Viewer of { $space }
work-end-became-viewer-no-space = { $name } became a Viewer, so this isn't needed any more.
work-end-member-left = { $name } left { $place }
work-end-member-left-no-space = { $name } left, so this isn't needed any more.
work-end-member-removed = { $name } was removed from { $place }
work-end-member-removed-no-space = { $name } was removed, so this isn't needed any more.
work-end-member-removed-by = { $name } was removed from { $place } by { $actor }
work-end-member-removed-by-no-space = { $name } was removed by { $actor }, so this isn't needed any more.
work-end-nothing-recorded = Ended without a result: nothing recorded for { $count } { $unit }
work-end-disconnected = disconnected by { $name }
work-end-dropped-from-plan = dropped from { $agent }'s plan
work-end-duplicate = duplicate of { $task }
work-end-goal-achieved = not needed: { $goal } was achieved
work-end-goal-dropped = not needed: { $goal } was dropped by { $name }
work-end-goal-dropped-by-former-member = not needed: { $goal } was dropped by a former member
work-end-goal-returned-to-proposed = not needed: { $goal } returned to Proposed
work-end-not-needed = not needed
work-end-claim-lapsed = { $agent } recorded nothing for { $count } { $unit }
work-end-stopped = stopped by { $name }
work-end-task-canceled = not needed: { $task } was canceled
work-end-wont-do = { $agent } won't do this

core-feed-former-member = { $name } · former member

core-feed-task-work-named = { $state ->
    [task_started] Started working on { $title }
   *[task_ended] Stopped working on { $title }
}
core-feed-task-ended-named = { $state ->
    [task_failed] Failed { $title }
   *[task_canceled] Canceled { $title }
}{ $has_reason ->
    [yes] { " · " }{ $reason }
   *[no] { "" }
}
core-feed-task-delivered-named = { $has_headline ->
    [yes] Delivered { $headline } on { $title }
   *[no] Delivered a result on { $title }
}
core-feed-task-verdict-named = { $verb } v{ $version } of { $title }{ $has_reason ->
    [yes] { " · " }{ $reason }
   *[no] { "" }
}
core-feed-task-review-opened-named = Asked for review of v{ $version } of { $title }{ $suffix }
core-feed-task-review-answered-named = { $answer } v{ $version } of { $title }

export-task-agent = Agent: { $agent } (for { $person })
export-task-canceled = Canceled: { $reason }
export-task-created = Created: { $at }
export-task-decision = - Decision: { $choice }
export-task-decision-alternatives = Alternatives ruled out: { $text }
export-task-decision-dead-ends = Dead ends: { $text }
export-task-decision-reason = Reason: { $text }
export-task-deliverable = - Deliverable: { $name } ({ $path })
export-task-deliverable-link = - Deliverable link: { $name } ({ $url })
export-task-deliverable-missing = - Deliverable: { $name } (not in archive)
export-task-ended = Ended: { $at }
export-task-ended-by = Ended: { $at } by { $by }
export-task-failure = Failure: { $reason }
export-task-failure-needed = - Needed: { $text }
export-task-failure-next = - Next: { $text }
export-task-failure-tried = - Tried: { $text }
export-task-files = ## Files
export-task-link = - Link: { $label } ({ $url })
export-task-open-question = { $key }: { $prompt }
export-task-open-question-waiting = { $key }: { $prompt } (waiting on { $name })
export-task-open-questions = ## Open questions
export-task-person = Person: { $person }
export-task-previous-agent = Previous agent: { $agent }
export-task-previous-agent-for = Previous agent: { $agent } (for { $person })
export-task-result-decided-at = - Decided at { $at }
export-task-result-heading = ## Result { $version } (by { $agent } for { $person } at { $at })
export-task-result-reason = - Reason: { $reason }
export-task-returned-reason = Returned reason: { $reason }
export-task-started = Started: { $at }
export-task-state = State: { $state }
export-task-state-declined = declined
export-task-state-returned = returned
export-task-state-waiting-for-review = waiting for review
export-task-verified-checked = Checked
export-task-verified-failed = Failed
export-task-verified-not-checked = Not checked
export-task-verified-not-run = Not run

core-suggestion-too-many = You sent { $limit } suggestions this hour; try again at { $at }.
core-suggestions-unsupported = Suggestions aren't available on this server.
core-suggestion-not-found = Suggestion not found
core-suggestion-already-picked-up = { $suggestion } was picked up at { $at }, so it can't be withdrawn.
core-suggestion-not-recipient = { $suggestion } went to { $agent }.
core-suggestion-not-recipient-holder = { $suggestion } is on { $task }, now with { $agent }.
core-suggestion-not-recipient-goal = { $suggestion } is on { $goal }, now pursued by { $agent }.
core-suggestion-not-pursuer = Only { $goal }'s pursuing agent can answer { $suggestion }.
core-suggestion-state-invalid = { $suggestion } can't be answered in its current state.
core-suggestion-state-invalid-unpicked = { $suggestion } hasn't been picked up yet.
core-suggestion-state-invalid-withdrawn = { $suggestion } was withdrawn.
core-suggestion-state-invalid-answered = { $suggestion } was already answered.
core-suggestion-state-invalid-read-back = { $suggestion } was already read back.
core-suggestion-state-invalid-not-read-back = { $suggestion } hasn't been read back yet.
core-suggestion-state-invalid-task-read-back = { $suggestion } is on a task and doesn't need a read-back.
core-suggestion-state-invalid-task-correct = { $suggestion } is on a task and can't be corrected this way.
core-suggestion-by-invalid = Choose a checkpoint or result decision of this task by ID.
core-suggestion-goal-by-invalid = Choose a plan revision ID or D-key decision of this goal.
core-suggestion-reason-invalid = Write a reason of 1 to { $limit } characters.
core-suggestion-read-back-invalid = Write a one-line read-back of 1 to { $limit } characters.
core-suggestion-next-step-read-back = { $suggestion } from { $author } is picked up and not yet read back.
core-suggestion-next-step = { $suggestion } ({ $id }) from { $author } is picked up and unanswered. Call address_suggestion or decline_suggestion.
core-suggestion-words-invalid = Write a suggestion of 1 to { $limit } characters.
core-suggestion-anchor-invalid = Choose a record on this task, at its current revision or an earlier one.
core-suggestion-goal-anchor-invalid = Choose a record on this goal, at its current revision or an earlier one.
core-suggestion-goal-no-pursuer = No agent is working on this yet.
core-suggestion-no-read-back = { $agent } didn't restate it first
core-suggestion-default-agent = The agent
core-suggestion-ended = not picked up · { $task } ended
core-suggestion-goal-ended = not picked up · { $agent } stopped pursuing { $goal }
core-suggestion-waiting-no-call = not picked up · { $hours } h · { $agent } hasn't called yet
core-suggestion-waiting = not picked up · { $hours } h · { $agent }'s last call { $last } h ago
core-suggestion-checkpoint = checkpoint { $number }
core-suggestion-round = round { $number }
core-suggestion-target-checkpoint = checkpoint
core-suggestion-target-decision = decision
core-suggestion-target-plan = Plan changed: { $diff }
core-suggestion-target-plan-revision = plan revision
core-suggestion-decision = the { $number } decision of v{ $version }
core-suggestion-decision-draft = the { $number } decision so far
core-suggestion-anchor-outdated = { $label } · outdated
core-suggestion-anchor-behind = { $label } · selected at rev { $selected }, now rev { $current }
core-suggestion-anchor-current = { $label } · selected at rev { $revision }

export-task-stepped-in = ## Where people stepped in
export-task-stepped-in-suggestion = - { $key } from { $author }: { $words } (addressed by { $by })
export-task-stepped-in-relay =   - Relayed by { $name }
export-task-stepped-in-answer = - { $key } { $status } by { $by }: { $outcome }
export-task-stepped-in-answer-bare = - { $key } { $status } by { $by }
