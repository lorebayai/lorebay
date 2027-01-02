# The refusals lorebay-core words for requests.
request-channel-form = [qaa] in a form in { $tool }

core-feed-approval-decided = [qaa] { $verdict } “{ $prompt }”
core-caller-step-up-page-only-request-click-refused = [qaa] { $request } { $change }, so only the step-up page takes it. Approve it there: { $link }
core-feed-approval-decided-words = [qaa] { $verdict } “{ $prompt }” · { $words }
core-feed-approval-decided-plain-words = [qaa] { $verdict } a request · { $words }

work-end-space-archived = [qaa] { $space } was archived
work-end-target-gone = [qaa] The member is no longer in this space.
work-end-agent-gone = [qaa] The agent no longer exists.
work-end-person-left = [qaa] No change was made. { $name } has left the organization.
request-change-open-space-role = [qaa] Anyone in the organization can find this space and join it. Those who join get the role the space gives when they join, now { $role }.
request-change-space-prompt = [qaa] Change { $space }
work-end-no-change = [qaa] No change was made. { $holds ->
    [agent] [qaa] The agent is already disconnected.
    [in-org] [qaa] { $name } is already in { $place }.
    [member] [qaa] { $name } is already a member of { $place }.
    [not-member] [qaa] { $name } is no longer a member of { $place }.
    [person-removed] [qaa] The person is already removed.
    [person-change] [qaa] The person already has that name and role.
    [out] [qaa] The agent is already out of this space.
    [role] [qaa] { $name } already has the { $role } role in { $place }.
    [settings] [qaa] { $name } already has these settings.
    [token] [qaa] The token is already revoked, stopped or expired.
   *[sign-in] [qaa] The sign-in is already disconnected.
}
work-end-control-target-gone = [qaa] The target no longer exists.

request-withdrawn-task-claimed = [qaa] { $task } was claimed by { $agent }
request-withdrawn-task-deleted = [qaa] the task was deleted
request-withdrawn-not-me = [qaa] taken back by { $name } (Not me)
export-request-withdrawn-by = [qaa] Withdrawn by { $name } at { $at }.
export-request-withdrawn-at = [qaa] Withdrawn at { $at }.
export-request-closed-at = [qaa] Closed at { $at }.
export-request-reason = [qaa] Reason: { $reason }
request-withdrawn-offered-again = [qaa] { $task } was offered again
request-withdrawn-offerer-is-next-owner = [qaa] it would have passed back to { $name }, who offered it
request-withdrawn-member-removed = [qaa] { $name } was removed from the space
request-withdrawn-no-decider = [qaa] { $name } can't decide it now, and nobody else is named to

request-stale-goal-dropped = [qaa] { $goal } was dropped
request-stale-entry-removed = [qaa] { $entry } was removed
request-stale-check-lost-pass = [qaa] { $goal }'s { $check } lost its pass
request-stale-check-has-no-pass = [qaa] { $goal }'s { $check } has no pass
core-request-already-stale-reason = [qaa] Nothing was recorded. { $request } went stale: { $reason }.
request-already-withdrawn-reason-period = [qaa] Nothing was recorded. { $request } was withdrawn: { $reason }.
work-end-task-ended = [qaa] { $task } ended
request-already-withdrawn-reason = [qaa] Nothing was recorded. { $request } was withdrawn: { $reason }

request-channel-cli-token = CLI, token { $token }
core-validation-failed-kind-blocked-goal = [qaa] { $request } asks for an answer on a blocked goal. Use lorebay request answer.

request-stale-goal-ended = { $goal } was { $state }
request-stale-goal-terms-changed = { $goal } is at terms v{ $version }
task-take-back-leaves-returned = [qaa] Takes { $task } out of Returned
request-take-back-withdraws-result = [qaa] Withdraws { $request }, since nobody waits for it
task-take-back-use-request = [qaa] Use not_me_request to take back a verdict that resolved a Result request.
core-validation-failed-hold-and-held = [qaa] Send hold or held, not both.
core-validation-failed-held-id = [qaa] Provide a hold UUID.
request-held-changed =
    .title = [qaa] Held answer changed
request-held-changed-pick = [qaa] Nothing was changed. Another answer is held on { $request }: '{ $option }'.
request-held-changed-not-me = [qaa] Nothing was changed. A Not me decision is already held on { $request }.
request-held-changed-none = [qaa] Nothing was changed. The answer this was made against is no longer held on { $request }.
request-passed-role-changed = [qaa] their space role changed
request-passed-goal-accepted = [qaa] the goal changed owners
request-passed-member-removed = [qaa] they were removed from the space
request-passed-member-left = [qaa] they left the space
request-passed-person-removed = [qaa] they were removed from the org
request-passed-person-left = [qaa] they left the org

core-validation-failed-gate-needs-goal = [qaa] Name the goal when naming a gate.
core-validation-failed-check-needs-goal = [qaa] Name a goal or a task under a goal when naming a check.
core-validation-failed-gate-task-goal = [qaa] The task belongs to another goal.
core-validation-failed-gate-decider = [qaa] This gate waits on its designated person; omit to or name that person.
core-validation-failed-goal-approval-no-gate = [qaa] { $goal } has no such gate. Its gates: { $gates }.
goal-state-invalid-gate-approval = [qaa] { $goal } is not active, so it takes no Approval asks.
request-approval-gate = [qaa] { $goal } · Ask before: '{ $wording }'
request-approval-gate-unlisted = [qaa] { $goal } · Ask before: not listed
request-stale-goal-gate-changed = [qaa] The gate's wording or person changed
request-stale-goal-gate-removed = [qaa] The gate was removed
core-validation-failed-hand-off-no-deciders = [qaa] Nobody else may decide this request.
core-validation-failed-hand-off-deciders = [qaa] Choose someone who may decide this request: { $people }.
core-validation-failed-hand-off-deciders-more = [qaa] Choose someone who may decide this request: { $people }, and { $count } more.

request-decision-noun = [qaa] { $operation ->
    [accept_goal] acceptance
    [offer_goal] offer
    [accept_task] acceptance
    [ack_goal] acknowledgment
    [answer_goal] answer
    [answer_request] answer
    [approve_goal] approval
    [approve_request] approval
    [approve_knowledge] approval
    [confirm_goal] confirmation
    [not_yet_goal] Not yet
    [return_task] request for changes
    [dismiss_goal] dismissal
    [dismiss_question] dismissal
    [up_to_date_knowledge] mark
   *[decline] decline
}
# What a decision that carries no words of its own came to, quoted inside another sentence.
request-relayed-acknowledgment = [qaa] Acknowledged
request-form-words-removed = [qaa] Question removed · { $asker } needs to ask again
core-request-allow-agent-join = [qaa] Allow { $agent } to join
core-validation-failed-host-message-unregistered = [qaa] Message code isn't in any registered catalog, or its values don't match.
request-words-removed =
    .title = [qaa] Question removed
request-agent-words-removed = [qaa] Nothing was recorded. { $request }'s words were removed, so { $asker } needs to ask again.
