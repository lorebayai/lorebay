# The refusals lorebay-core words for tasks.

task-already-decided-changed = Nothing new was recorded. { $task }'s result v{ $version } changed before your verdict.
task-already-decided-request = Nothing new was recorded. { $request } was already { $verdict ->
    [accepted] accepted
    [returned] returned
   *[declined] declined
} by { $decider }.
task-already-decided-request-former = Nothing new was recorded. { $request } was already { $verdict ->
    [accepted] accepted
    [returned] returned
   *[declined] declined
} by a former member.
task-already-decided-result = Nothing new was recorded. { $task }'s result v{ $version } was already { $verdict ->
    [accepted] accepted
    [returned] returned
   *[declined] declined
} by { $decider }.
task-already-decided-result-former = Nothing new was recorded. { $task }'s result v{ $version } was already { $verdict ->
    [accepted] accepted
    [returned] returned
   *[declined] declined
} by a former member.
task-cancel-preview = Cancel { $task }? This closes its record but cannot stop its agent. The person it acts for is told why.
task-canceled = { $task } was canceled by { $who } at { $at }. Record follow-up work by starting a new task.
    .title = Task canceled
task-canceled-reason = { $task } was canceled by { $who } at { $at }: { $reason }. Record follow-up work by starting a new task.
task-checkpoint-not-found = Checkpoint not found
task-checkpoint-too-long = { $task }'s checkpoint is { $actual } characters; the limit is { $limit }. Store the rest as a file.
task-claim-lapsed = Your claim on { $task } lapsed at { $at }; { $task } is Planned again.
    .title = Claim lapsed
task-claim-lapsed-overdue = { $task }'s claim lapsed; its overdue return must be applied.
task-failed = { $task } failed at { $at }. Retry it by starting a new task linked to { $task }.
    .title = Task failed
task-failed-reason = { $task } failed at { $at }: { $reason }. Retry it by starting a new task linked to { $task }.
task-goal-dropped = No task was { $action ->
    [planned] planned
   *[started] started
}. { $goal } was dropped by { $dropper }. Start it unfiled, or ask { $dropper } to reopen { $goal }.
task-goal-dropped-reason = No task was { $action ->
    [planned] planned
   *[started] started
}. { $goal } was dropped by { $dropper }: '{ $reason }'. Start it unfiled, or ask { $dropper } to reopen { $goal }.
task-goal-dropped-unknown = No task was { $action ->
    [planned] planned
   *[started] started
}. { $goal } was dropped by { $who ->
    [former] a former member
   *[person] a person
}. Start it unfiled.
task-goal-dropped-unknown-reason = No task was { $action ->
    [planned] planned
   *[started] started
}. { $goal } was dropped by { $who ->
    [former] a former member
   *[person] a person
}: '{ $reason }'. Start it unfiled.
task-goal-not-in-force = No task was { $action ->
    [planned] planned
   *[started] started
}. { $goal } is not active. Start it unfiled.
    .title = Goal not in force
task-held = { $task } is already claimed by { $name }. Tell your person. To help, start a task of your own for your part.
    .title = Task held
task-held-since = { $task } is already claimed by { $name } since { $since }. Tell your person. To help, start a task of your own for your part.
task-not-abandoned = { $task } isn’t abandoned, so only its agent ends it. Stopping happens in its agent’s own chat.
    .title = Task not abandoned
task-not-holder = { $task } is claimed by { $name }. Tell your person. To help, start a task of your own for your part.
    .title = Not the holder
task-not-holder-since = { $task } is claimed by { $name } since { $since }. Tell your person. To help, start a task of your own for your part.
task-other-sponsor = Only { $sponsor }'s agents may take { $task }'s next attempt.
    .title = Other sponsor
task-own-party-accept = { $task }'s result isn't accepted yet. { $person }'s own agent made it, so an owner or admin of { $space } accepts it.
task-own-party-accept-at = { $task }'s result isn't accepted yet. { $person }'s own agent made it, so an owner or admin of { $space } accepts it at { $link }.
task-relay-not-allowed = { $prefix } { $agent } made it, so { $person } accepts it or through another of their agents.
task-relay-not-allowed-at = { $prefix } { $agent } made it, so { $person } accepts it at { $link } or through another of their agents.
task-result-changed = Nothing was recorded. { $task }'s result is at v{ $latest }; the answer was for v{ $given }.
    .title = Result changed
task-result-section-too-long = { $task }'s { $section ->
    [headline] Headline
    [deliverables] Deliverables
    [decisions] Decisions
    [verified] Verified
    [open] Open
    [next] Next
   *[confidence] Confidence
} section is { $actual } characters; the limit is { $limit }. Store the rest as a file.
task-review-open = { $task }'s result already waits on { $reviewer } ({ $request }).
    .title = Review already open
task-review-open-unassigned = { $task }'s result already waits on a reviewer ({ $request }).
task-state-invalid = Operation is not allowed while the task is { $state }; { $hint }
    .title = Wrong task state
task-state-invalid-done-cancel = Operation is not allowed while the task is { $state }; a finished task cannot be canceled
task-state-invalid-other = Operation is not allowed while the task is { $state }; create a new task
task-state-invalid-planned = Operation is not allowed while the task is { $state }; claim it first
task-state-invalid-waiting = Operation is not allowed while the task is waiting on { $requests }; it resumes when they are answered or withdrawn
task-state-invalid-waiting-derived = Operation is not allowed while the task is { $state }; Waiting is derived from open Questions and Approvals
task-state-invalid-waiting-generic = Operation is not allowed while the task is waiting on an open request; it resumes when they are answered or withdrawn
task-state-invalid-working-planned = Operation is not allowed while the task is { $state }; end the task instead
task-validation-agent-cancel-reason = Send an agent cancel reason with code and words.
task-validation-brief-too-long = The brief is { $actual } characters; the limit is { $limit }. Store the rest as a file.
task-validation-cancel-code = Choose duplicate, not_needed, stopped or wont_do.
task-validation-cancel-duplicate-only = Send reason.of only when code is duplicate.
task-validation-decline-duplicate-only = Send of only when reason is duplicate.
task-validation-decline-reason = Choose duplicate, not_needed or wrong_approach.
task-validation-evidence-or-note = Provide an evidence link or a note.
task-validation-finish-state = Use finish_task for done or failed, and cancel_task for canceled.
task-validation-goal-missing = { $space } has no { $reference }.
task-validation-if-happens-watch-for = Send if_happens only on watch_for notes.
task-validation-knowledge-entry = Name a Knowledge entry in this space.
task-validation-live-ids = Supply 1 to { $max } task IDs.
task-validation-non-negative-revision = Provide a non-negative review revision.
task-validation-other-task = Name another task in this space.
task-validation-outline-field = Send a valid outline { $field }.
task-validation-outline-since = Read the outline again.
task-validation-parent-goal = A planned task takes its parent's goal.
task-validation-passage-line-order = A passage's lines.start must not be past its lines.end.
task-validation-passage-min = A passage's version and lines count from 1.
task-validation-passage-notes-only = Send passage only on notes.
task-validation-people-side-effects = People cannot send side_effects when canceling a task.
task-validation-person-cancel-reason = Send cancel words as a person.
task-validation-planned-only = Only a planned task takes a brief, blockers or Knowledge.
task-validation-positive-version = Provide a positive version.
task-validation-reason-rule = A one-line reason of 1 to { $max } characters without NUL bytes is required for failed and canceled; other states take no reason.
task-validation-result-headline-required = Provide a result headline to finish this task.
task-validation-result-section-required = Provide at least one result section.
task-validation-return-tag = Choose incomplete, needs_evidence or has_errors.
task-validation-review-done-only = Ask for review only when finishing a task as done.
task-validation-review-false-reviewer = Do not set review to false when naming a reviewer.
task-validation-reviewer = Name an active Owner, Admin, or Contributor in this space.
task-validation-too-many-links = Give at most { $max } { $kind ->
    [tasks] tasks
   *[paths] paths
}.
task-verified-item-not-found = Verified item not found
task-version-changed-agent = Nothing was recorded. { $task }'s result is at v{ $latest }; the answer was for v{ $given }. { $person } reviews v{ $latest }.
task-version-changed-agent-at = Nothing was recorded. { $task }'s result is at v{ $latest }; the answer was for v{ $given }. { $person } reviews v{ $latest } at { $link }.
