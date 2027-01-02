# The refusals lorebay-core words for tasks.

work-end-became-viewer = [qaa] { $name } became a Viewer of { $space }
work-end-became-viewer-no-space = [qaa] { $name } became a Viewer, so this isn't needed any more.
work-end-member-left = [qaa] { $name } left { $place }
work-end-member-left-no-space = [qaa] { $name } left, so this isn't needed any more.
work-end-member-removed = [qaa] { $name } was removed from { $place }
work-end-member-removed-no-space = [qaa] { $name } was removed, so this isn't needed any more.
work-end-member-removed-by = [qaa] { $name } was removed from { $place } by { $actor }
work-end-member-removed-by-no-space = [qaa] { $name } was removed by { $actor }, so this isn't needed any more.
work-end-nothing-recorded = [qaa] Ended without a result: nothing recorded for { $count } { $unit }
work-end-disconnected = [qaa] disconnected by { $name }
work-end-dropped-from-plan = [qaa] dropped from { $agent }'s plan
work-end-duplicate = [qaa] duplicate of { $task }
work-end-goal-achieved = [qaa] not needed: { $goal } was achieved
work-end-goal-dropped = [qaa] not needed: { $goal } was dropped by { $name }
work-end-goal-dropped-by-former-member = [qaa] not needed: { $goal } was dropped by a former member
work-end-goal-returned-to-proposed = [qaa] not needed: { $goal } returned to Proposed
work-end-not-needed = [qaa] not needed
work-end-claim-lapsed = [qaa] { $agent } recorded nothing for { $count } { $unit }
work-end-stopped = [qaa] stopped by { $name }
work-end-task-canceled = [qaa] not needed: { $task } was canceled
work-end-wont-do = [qaa] { $agent } won't do this
task-sponsor-state-invalid = [qaa] This task is no longer working or failed, and you have no unpicked suggestion on it.

core-feed-former-member = [qaa] { $name } · former member

export-task-stepped-in = [qaa] ## Where people stepped in
export-task-stepped-in-suggestion = [qaa] - { $key } from { $author }: { $words } (addressed by { $by })
export-task-stepped-in-relay = [qaa]   - Relayed by { $name }
export-task-stepped-in-answer = [qaa] - { $key } { $status } by { $by }: { $outcome }
export-task-stepped-in-answer-bare = [qaa] - { $key } { $status } by { $by }
core-validation-failed-checkpoint-use-own-planned-task = [qaa] Use a result from a task you planned.
core-validation-failed-checkpoint-use-requires-goal = [qaa] File this task under a goal before naming used results.
