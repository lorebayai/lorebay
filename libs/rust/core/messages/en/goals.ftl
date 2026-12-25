# The refusals lorebay-core words for goals.

core-access-role-not-allowed-goal-edit-owner = { $goal } is not changed. Only { $owner } can edit { $goal }.
core-access-role-not-allowed-goal-role = Viewers in { $space } don't set goals.
core-not-found-generic-goal = Record not found.
core-validation-failed-goal-budget-amount = Give a finite, non-negative amount.
core-validation-failed-goal-cadence = Choose daily, weekly, two_weeks or monthly.
core-validation-failed-goal-change-required = Give at least one change.
core-validation-failed-goal-check-change-required = Give C-{ $check } its new wording, kind, target, decider or evidence.
core-validation-failed-goal-check-required = Give at least one check.
core-validation-failed-goal-check-required-key = Give a check of { $goal }.
core-validation-failed-goal-check-twice = C-{ $check } is named twice. Give each check one change.
core-validation-failed-goal-check-words = Give the check's words.
core-validation-failed-goal-confirm-preview = Confirm that { $goal } is achieved.
core-validation-failed-goal-cursor = Invalid goal cursor.
core-validation-failed-goal-decider-judgment-only = Only a judgment check takes a decider.
core-validation-failed-goal-drop-preview = Confirm dropping { $goal }.
core-validation-failed-goal-due-format = Use YYYY-MM-DD.
core-validation-failed-goal-due-future = Choose a date today or later, in YYYY-MM-DD.
core-validation-failed-goal-evidence-required = Give a link or a note.
core-validation-failed-goal-gate-change-required = Give a gate to add, edit or remove.
core-validation-failed-goal-gate-conflict = Gate { $gate } is both edited and removed. Give it one change.
core-validation-failed-goal-gate-edit-required = Give gate { $gate } new wording or a person.
core-validation-failed-goal-keep-check = Keep at least one check.
core-validation-failed-goal-no-check = { $goal } has no { $reference }.
core-validation-failed-goal-no-gate = { $goal } has no gate { $reference }.
core-validation-failed-goal-note-person-only = Only a person can add a note.
core-validation-failed-goal-pursuer-ambiguous = Several agents match { $pursuer }: { $list }. Use the agent's ID.
core-validation-failed-goal-reading-finite = Give a finite number.
core-validation-failed-goal-reading-required = Not recorded: a reading on { $check } needs a value in { $expected }.
core-validation-failed-goal-supported-value = Choose a supported value.
core-validation-failed-goal-target-finite = Give finite numbers.
core-validation-failed-goal-target-only = Only a target check takes a target.
core-validation-failed-goal-target-required = Give a target.
core-validation-failed-goal-too-long = { $field } is { $count } characters; the limit is { $limit }.
core-validation-failed-goal-verdict-or-reading = Give a verdict or a reading, not both.
core-validation-failed-goal-verdict-required = Give pass or fail.
core-validation-failed-goal-wording-version-range = Give a terms version of { $goal } from 1 to { $max }.
core-validation-failed-goal-wording-version-required = Give the wording version you read.
core-validation-failed-goal-words-required = Give words.
goal-check-changed =
    .title = Check changed
goal-check-changed-finding = { $kind ->
    [target] { $check } changed since you read it. At version { $version } it reads: '{ $wording }'. Read it, then record a reading again.
   *[other] { $check } changed since you read it. At version { $version } it reads: '{ $wording }'. Read it, then record a pass or a fail again.
}
goal-check-changed-preview = { $goal }'s checks changed since you read them. Read them, then confirm again.
goal-decider-not-allowed =
    .title = Decider not allowed
goal-decider-not-allowed-agent = Not saved: only a person can decide a check.
goal-decider-not-allowed-not-member = Not saved: only people in { $space } can decide a check.
goal-decider-not-allowed-viewer = Not saved: Viewers in { $space } can't decide a check.
goal-not-joined =
    .title = Not joined
goal-not-joined-finding = Join { $goal } as verifying before you record a finding on it.
goal-not-pursuer =
    .title = Not the pursuer
goal-not-ready =
    .title = Goal not ready
goal-not-target-check =
    .title = Not a target check
goal-not-target-check-reading = Not recorded: C-{ $check } takes a pass or a fail, not a reading.
goal-owner-required =
    .title = Goal owner required
goal-owner-required-leave = This change would leave a goal without an eligible owner. Arrange an Owner or Admin in the space first.
goal-pursued =
    .title = Goal pursued
goal-role-held =
    .title = Role held
goal-state-invalid =
    .title = Goal state invalid
goal-state-invalid-active = { $goal } is already active.
goal-state-invalid-change-declined = { $action ->
    [reopen] { $goal } was declined, so it can't be reopened.
   *[change] { $goal } was declined, so it can't be changed.
}
goal-state-invalid-change-ended = { $state ->
    [achieved] { $goal } is achieved. Reopen it to change it.
   *[dropped] { $goal } is dropped. Reopen it to change it.
}
goal-state-invalid-confirm-declined = { $goal } was declined, so it isn't confirmed.
goal-state-invalid-confirm-ended = { $state ->
    [achieved] { $goal } is achieved, so it isn't confirmed.
   *[dropped] { $goal } is dropped, so it isn't confirmed.
}
goal-state-invalid-confirm-proposed = { $goal } isn't started yet, so it isn't confirmed.
goal-state-invalid-confirm-repeats = { $goal } repeats, so it isn't confirmed.
goal-state-invalid-finding-declined = { $goal } was declined, so its checks take no findings.
goal-state-invalid-finding-ended = { $state ->
    [achieved] { $goal } is achieved, so its checks take no findings.
   *[dropped] { $goal } is dropped, so its checks take no findings.
}
goal-state-invalid-join-declined = { $goal } was declined, so no agent can verify it.
goal-state-invalid-join-ended = { $state ->
    [achieved] { $goal } is achieved, so no agent can verify it.
   *[dropped] { $goal } is dropped, so no agent can verify it.
}
goal-state-invalid-proposed = { $goal } isn't started yet. It's still proposed, so agents wait until { $owner } approves it.
goal-state-invalid-pursue-declined = { $goal } was declined, so no agent can work on it.
goal-state-invalid-pursue-ended = { $state ->
    [achieved] { $goal } is achieved, so no agent can work on it.
   *[dropped] { $goal } is dropped, so no agent can work on it.
}
goal-unit-mismatch =
    .title = Unit mismatch
goal-unit-mismatch-baseline = Not recorded: the baseline of C-{ $check } is in { $given }, not { $expected }.
goal-unit-mismatch-reading = Not recorded: C-{ $check } takes readings in { $expected }, not { $given }.
goal-version-changed =
    .title = Goal version changed
goal-version-changed-terms = { $goal }'s terms are at v{ $current } now; this change was made against v{ $given }. Read { $goal } again and send version { $current }.
