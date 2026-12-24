# The refusals lorebay-core words for tasks.

task-canceled = { $task } was canceled by { $who } at { $at }. Record follow-up work by starting a new task.
    .title = Task canceled
task-canceled-reason = { $task } was canceled by { $who } at { $at }: { $reason }. Record follow-up work by starting a new task.
task-claim-lapsed = Your claim on { $task } lapsed at { $at }; { $task } is Planned again.
    .title = Claim lapsed
task-claim-lapsed-overdue = { $task }'s claim lapsed; its overdue return must be applied.
task-failed = { $task } failed at { $at }. Retry it by starting a new task linked to { $task }.
    .title = Task failed
task-failed-reason = { $task } failed at { $at }: { $reason }. Retry it by starting a new task linked to { $task }.
task-held = { $task } is already claimed by { $name }. Tell your person. To help, start a task of your own for your part.
    .title = Task held
task-held-since = { $task } is already claimed by { $name } since { $since }. Tell your person. To help, start a task of your own for your part.
task-not-holder = { $task } is claimed by { $name }. Tell your person. To help, start a task of your own for your part.
    .title = Not the holder
task-not-holder-since = { $task } is claimed by { $name } since { $since }. Tell your person. To help, start a task of your own for your part.
task-state-invalid = Operation is not allowed while the task is { $state }; { $hint }
    .title = Wrong task state
task-state-invalid-done-cancel = Operation is not allowed while the task is { $state }; a finished task cannot be canceled
task-state-invalid-other = Operation is not allowed while the task is { $state }; create a new task
task-state-invalid-planned = Operation is not allowed while the task is { $state }; claim it first
task-state-invalid-waiting = Operation is not allowed while the task is waiting on { $requests }; it resumes when they are answered or withdrawn
task-state-invalid-waiting-derived = Operation is not allowed while the task is { $state }; Waiting is derived from open Questions and Approvals
task-state-invalid-waiting-generic = Operation is not allowed while the task is waiting on an open request; it resumes when they are answered or withdrawn
task-state-invalid-working-planned = Operation is not allowed while the task is { $state }; end the task instead
