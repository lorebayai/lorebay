# The sentences lorebay-core words for requests.

core-feed-approval-decided = { $verdict } “{ $prompt }”
core-feed-approval-decided-words = { $verdict } “{ $prompt }” · { $words }
core-feed-approval-decided-plain-words = { $verdict } a request · { $words }

request-channel-chat-relay = in chat, relayed by { $agent }
request-channel-cli = CLI
request-channel-cli-device = CLI, { $device }
request-channel-cli-relay = relayed by { $agent }
request-channel-form = in a form in { $tool }
request-channel-relayer = { $agent } ({ $vendor })
request-channel-step-up = on the step-up page
request-channel-step-up-tool = on the step-up page, opened from { $tool }
request-channel-web = on the web

core-request-already-decided = Request is already decided.
core-request-already-stale = Request is already stale.
core-request-already-withdrawn = Request is already withdrawn.
core-request-withdrawn-without-actor = Nothing was recorded. { $request } was withdrawn at { $time }.
core-request-approved-without-decider = Nothing new was recorded. { $request } was already approved at { $time }: '{ $words }'.
core-request-not-held-join = Only a request Core opened for a held join takes a server's approval.
core-request-allow-agent-join = Allow { $agent } to join
core-request-private-change = A change only the people it concerns can see

core-access-role-not-allowed-own-proposal = You proposed this, so an owner or admin approves it
core-access-role-not-allowed-own-proposal-agent = Your agent proposed this, so an owner or admin approves it
core-caller-browser-only-request-click = Only a click in your browser approves { $request }: { $link }.
core-caller-browser-only-request-click-refused = Only a click in your browser approves { $request }: { $link }. Nothing was approved.
core-caller-step-up-page-only-request-click-refused = { $request } { $change }, so only the step-up page takes it. Approve it there: { $link }
request-taken-back-click = { $person } took this answer back. Only { $person } can decide it now, in the browser at { $link }. Give { $person } the link; a yes in chat doesn't count.
request-taken-back-click-no-page = { $person } took this answer back. Only { $person } can decide it now, in the browser. A yes in chat doesn't count.
core-server-feature-unsupported-approval-page = Nothing was asked. A person approves only on the web, and this Lorebay server shows no page for it. Don't do it on a yes in chat. Tell { $person } that whoever runs this server has to turn on its web pages first.
core-server-feature-unsupported-rule-step-up = Rule changes can't be approved here yet. You can still decline this one.
core-server-feature-unsupported-approval-step-up = This approval can't be approved here yet. You can still decline it.
core-offer-question = Will you take { $task }?
core-offer-take = Take it
core-offer-decline = No thanks
request-withdrawn-task-claimed = { $task } was claimed by { $agent }
request-withdrawn-task-deleted = the task was deleted
request-withdrawn-not-me = taken back by { $name } (Not me)
export-request-withdrawn-by = Withdrawn by { $name } at { $at }.
export-request-withdrawn-at = Withdrawn at { $at }.
export-request-closed-at = Closed at { $at }.
export-request-reason = Reason: { $reason }
request-withdrawn-offered-again = { $task } was offered again
request-withdrawn-offerer-is-next-owner = it would have passed back to { $name }, who offered it
request-withdrawn-member-removed = { $name } was removed from the space
request-withdrawn-no-decider = { $name } can't decide it now, and nobody else is named to
core-validation-failed-offer-self = Offer it to someone else. Your own agent claims it with claim_task.
core-validation-failed-offer-text = An offer takes only one of its two options.
core-validation-failed-note-line = note must be a single line.
core-validation-failed-after-and-cursor = Send either after or cursor, not both.
core-validation-failed-answered-approval = { $request } is an Approval. Only a click in your browser approves it: { $link }. To decline it, use lorebay request decline.
core-validation-failed-as-of-future = Choose a time no later than the server's.
core-validation-failed-as-of-position = Send the `as_of` from the position.
core-validation-failed-as-of-time = Provide a valid time.
core-validation-failed-batch-filter = Expected a request key or ID.
core-validation-failed-blank-field = { $field } must contain text without NUL bytes.
core-validation-failed-control-operation = Ask for change_space, rotate_join_code, add_member, change_member, remove_member, leave_space archive_space or delete_file here.
core-validation-failed-decision-id = Provide a decision UUID.
core-validation-failed-decline-text = Provide nonempty text without NUL bytes.
core-validation-failed-distinct-options = Option labels must be distinct.
core-validation-failed-duplicate-of = Name a live published entry in this space.
core-validation-failed-edit-restores-deleted-entry = A proposal restoring a deleted entry cannot be edited during approval.
core-validation-failed-either-part = { $first } or { $second }
core-validation-failed-field-too-long = { $field } has { $actual } characters; the limit is { $limit }.
core-validation-failed-future-version = The answer names a future version.
core-validation-failed-held-decision = { $request } already has a held decision; wait for it or undo it.
core-validation-failed-held-quote = A held Not me takes no quote.
core-validation-failed-hold-and-undo = Send hold or undo, not both.
core-validation-failed-hold-and-held = Send hold or held, not both.
core-validation-failed-held-id = Provide a hold UUID.
core-validation-failed-host-reason-code = Reason code must be 1 to 100 portable ASCII key characters.
core-validation-failed-host-message-unregistered = Message code isn't in any registered catalog, or its values don't match.
core-validation-failed-host-withdrawal = Host withdrawal applies only to host request kinds.
core-validation-failed-kind-achievement = { $request } asks you to confirm a goal. Use lorebay request confirm or lorebay request not-yet.
core-validation-failed-kind-agent-join = { $request } is an agent's request to join. Use lorebay request approve or lorebay request decline.
core-validation-failed-kind-decision = This kind doesn't declare that decision.
core-validation-failed-kind-form = The words must match the request kind's form.
core-validation-failed-kind-knowledge = { $request } is a Knowledge proposal. Use lorebay knowledge approve or lorebay knowledge { $no }.
core-validation-failed-kind-people = A kind that changes people asks only for an Approval outside a space.
core-validation-failed-kind-question = { $request } is a question. Use lorebay request answer.
core-validation-failed-kind-result = { $request } is a result to review. Use lorebay task accept, lorebay task return or lorebay task decline.
core-validation-failed-kind-unregistered = This request kind isn't registered.
core-validation-failed-kind-unserved = This request's kind isn't served by this server.
core-validation-failed-no-not-me = There is no active Not me of yours to undo.
core-validation-failed-no-pick = There is no active pick of yours to undo.
core-validation-failed-nonblank-reference = Send a nonblank name or ID without NUL characters.
core-validation-failed-not-me-knowledge = That decision is a Knowledge approval; use not_me_knowledge to take it back.
core-validation-failed-not-reversing-proposal = { $request } isn't a reversing proposal; only a reversing proposal is dismissed.
core-validation-failed-one-answer = Provide exactly one option or written text; a held pick requires an option.
core-validation-failed-one-recommended = Recommend at most one option.
core-validation-failed-option-id = Provide an option UUID from this Question.
core-validation-failed-option-unknown = Pick an option from this Question.
core-validation-failed-own-decision = That { $noun } was yours; Not me takes back only a decision recorded in your name.
core-validation-failed-people-kind-space = A kind that changes people is approved only outside a space.
core-validation-failed-pick-held = This Question already has a held pick.
core-validation-failed-pick-option = A held pick requires an option.
core-validation-failed-preview-only = A { $kind ->
    [goal-offer] goal offer
    [goal] goal confirmation
    [offer] task offer
   *[verdict] verdict
} cannot be held or undone; confirm its preview to take it back.
core-validation-failed-proposal-grouping = Expected 'batch' or 'folder'.
core-validation-failed-quote-agent-only = quote is only for an agent relaying its person's words.
core-validation-failed-quote-not-relaying = Send the person's words only when relaying.
core-validation-failed-recipient = Ask an active Owner, Admin, or Contributor in this space.
core-validation-failed-recipient-listed = Ask an active Owner, Admin, or Contributor in this space. Eligible people: { $people }.
core-validation-failed-recipient-more = Ask an active Owner, Admin, or Contributor in this space. Eligible people: { $people }, and { $count } more.
core-validation-failed-recipient-namespace = Ask an active person in this workspace.
core-validation-failed-recipient-required = Name who to ask.
core-validation-failed-request-approve-preview = Send the preview of the change as you read it.
core-validation-failed-request-decline-reason = Choose duplicate, not_true, wrong_place or not_needed.
core-validation-failed-required-part = Provide { $part }.
core-validation-failed-reversing-proposal = { $request } reverses a change taken back by Not me; approve it or dismiss it.
core-validation-failed-revision-proposal = Give the proposal's ID.
core-validation-failed-take-back-confirm = Read what taking back the { $noun } does, then confirm.
core-validation-failed-task-outside-space = Requests outside a space cannot hold a task.
core-validation-failed-undo-alone = Undo cannot include hold, option, or text.
core-validation-failed-wait-task = wait requires task_id.
core-validation-failed-why-line = why must be a single line.
core-validation-failed-withdraw-achievement = Achievement requests cannot be withdrawn.
core-validation-failed-withdraw-result = Result requests cannot be withdrawn.
knowledge-proposal-out-of-date = Needs redoing · the entry changed since.
    .title = Proposal out of date
knowledge-proposal-out-of-date-version = Needs redoing · the entry changed since (written for version { $version }).
knowledge-proposal-revise-needs-content = Read version { $version } of the entry first, then revise this proposal with content.
knowledge-proposal-stale = Entry was removed.
    .title = Proposal stale
person-request-not-found = Request not found
request-already-decided = Request is already decided
    .title = Already decided
request-already-decided-at = Nothing new was recorded. { $request } was already { $decision ->
    [answer_goal] answered
    [answer_request] answered
    [approve_request] approved
    [accept_task] accepted
    [return_task] returned
    [dismiss_question] dismissed
   *[declined] declined
} by { $decider } { $channel } at { $time }: '{ $words }'.
request-already-decided-proposal = Nothing new was recorded. This change was already { $decision ->
    [approved] approved
    [dismissed] dismissed
   *[rejected] declined
} by { $decider }.
request-already-decided-closed = Nothing new was recorded. { $request } is already closed.
request-already-decided-taken-back = Nothing new was recorded. { $person } took back { $request }'s { $noun } (Not me) on the web at { $time }.
request-already-stale =
    .title = Request already stale
request-already-stale-gone = Nothing was recorded. { $request } went stale.
request-already-stale-result = Nothing was recorded. { $request } went stale: { $task }'s result is at v{ $latest }.
request-already-withdrawn =
    .title = Already withdrawn
request-already-withdrawn-by = Nothing was recorded. { $actor } withdrew { $request } at { $time }.
request-already-withdrawn-reason = Nothing was recorded. { $request } was withdrawn: { $reason }
request-approval-rule-step-up = { $request } changes a Rule, so it steps up. Approve it on the step-up page: { $link }
request-approval-gate-step-up = { $request } is under an Ask before on { $goal }, so it steps up. Approve it on the step-up page: { $link }
request-approval-control-step-up = { $request } is a change { $agent } asked for, so it steps up. Approve it on the step-up page: { $link }
request-approval-unapprovable = Nobody can approve { $request } now: this Lorebay server shows no page for it. It can still be declined.
# What Not me calls a decision, inside another sentence.
request-decision-noun = { $operation ->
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
request-decision-outcome = { $decision ->
    [approve_goal] Approved
    [approve_request] Approved
    [ok_agent] Approved
    [accept_task] Accepted
    [confirm_goal] Confirmed
    [not_yet_goal] Not yet
    [return_task] Returned
    [dismiss_question] Dismissed
   *[declined] Declined
}
request-invalid-body-empty-batch = Provide at least one proposal.
request-invalid-query-request-filter = Expected a valid status, a nonempty keyword without NUL bytes, and space and agent filters without NUL bytes.
request-relayed-ambiguous-agent = More than one agent has this name. Use the agent ID.
request-not-decider =
    .title = Request waits on someone else
request-not-decider-waits = This request waits on { $decider }; { $decider } decides it from the request in Lorebay.
request-not-decider-waits-unnamed = This request waits on its decider; its decider decides it from the request in Lorebay.
request-preview-changed = What taking back the { $noun } does changed; read the new preview, then confirm.
    .title = Preview changed
request-change-label-finds = Who can find it
request-change-label-joins = Who can join
request-change-open-to-organization = Anyone in the organization can find this space and join it. Those who join get the { $role } role.
request-change-open-space-role = Anyone in the organization can find this space and join it. Those who join get the role the space gives when they join, now { $role }.
request-change-space-prompt = Change { $space }
request-change-private = Only its members and anyone with reach into every space can find this space.

request-archive-prompt = Archive this space
request-archive-label-effect = What happens
request-archive-effect = Archiving makes this space read-only and removes it from the space switcher. An Owner can restore it. Restoring keeps canceled tasks canceled, withdrawn requests withdrawn, and agents disconnected.
request-archive-label-told = Notice
request-archive-told = Members and the people who run its agents are told.
request-archive-label-agents = Agents to disconnect
request-archive-label-named-agents = Agents
request-archive-label-tasks = Tasks to cancel
request-archive-label-planned = Planned tasks to return
request-archive-label-requests = Requests to withdraw
request-archive-label-goals = Goals to freeze
request-archive-label-named-goals = Goals
request-leave-prompt = Leave { $space }
request-leave-label-person = Person
request-leave-label-access = Access
request-leave-label-work = Work
request-leave-label-goal = Goal { $key }
request-leave-goal-passes = { $title } passes to { $name } (@{ $username }).
request-leave-label-agent = Agent { $name } leaves
request-leave-agent-effects = { $goals } goals released, { $tasks } tasks canceled, { $planned } planned tasks returned, { $requests } requests withdrawn.
request-leave-agent-preview = Agent { $name } leaves: { $goals } goals released, { $tasks } tasks canceled, { $planned } planned tasks returned, { $requests } requests withdrawn.
request-leave-label-requests = Open requests
request-leave-requests-pass = { $count } pass to { $name } (@{ $username }).
request-leave-requests-named = Pass to { $name } (@{ $username }).
request-leave-label-withdrawn = Requests withdrawn
request-leave-requests-withdrawn = { $count ->
    [one] { $count } request withdrawn.
   *[other] { $count } requests withdrawn.
}
request-leave-preview-changed = What leaving { $space } does changed, so nothing was recorded. Decline this request and ask your agent for a fresh one to review.
request-change-grew = Nothing was applied. Changed since you read it: { $lines }
request-relay-not-allowed =
    .title = Relay not allowed
request-take-back-activates-goal = Makes { $goal } active again with its checks as they were
request-take-back-and-removes = { $preview }; the Proposal removes the entry
request-take-back-decision-id = Decision { $id }
request-take-back-keeps-attempt = Keeps the next attempt on { $task } ({ $state })
request-take-back-keeps-claim = Keeps the claim on { $task } ({ $state })
request-take-back-keeps-goal = Keeps { $goal } { $state ->
    [proposed] proposed
    [active] active
    [achieved] reached
    [dropped] dropped
   *[declined] declined
}
request-take-back-keeps-path = { $preview }; keeps its path, since { $path } is taken
request-take-back-keeps-resolved = Keeps { $request } resolved
request-take-back-leaves = Leaves { $task }'s v{ $version } { $verdict ->
    [accepted] accepted
    [changes_requested] returned
   *[declined] declined
} by { $who } (review revision { $revision })
request-take-back-removed = { $name } was removed since; takes back v{ $version }'s approval and changes nothing else
request-take-back-removes = Removes { $name } and reopens { $asker }'s change
request-take-back-reopens = Reopens { $request } waiting on { $person }
request-take-back-reopens-owner = Reopens { $request } waiting on its owner
request-take-back-releases-offer = Releases { $task }, so others can claim it
request-take-back-restores = Restores v{ $version } of { $name } and reopens { $asker }'s change
request-take-back-returns-agent = Returns { $agent } to { $goal }
request-take-back-returns-pursuer = Returns the pursuing agent to { $goal }
request-take-back-reverses = Keeps v{ $latest } of { $name } and opens a Proposal reversing v{ $version }'s change
request-take-back-reverses-withdrawn = Keeps v{ $latest } of { $name } and opens a Proposal reversing it, since { $request } was withdrawn
request-take-back-stale-state = { $request } is out of date then: { $task } is { $state }.
request-take-back-stale-version = { $request } is out of date then: { $task } already has a newer result.
request-take-back-unreviews = Makes { $task }'s v{ $version } unreviewed again
request-take-back-withdraws-offer = Withdraws { $request } instead of reopening it; the offer can no longer be taken or declined
# What names a request that has no key, inside another sentence.
request-unnamed = { $place ->
    [this] this request
    [this-start] This request
    [the-start] The request
   *[the] the request
}
# A task's state, inside another sentence.
request-task-state = { $state ->
    [planned] planned
    [working] working
    [waiting] waiting
    [done] done
    [failed] failed
   *[canceled] canceled
}
# A decider whose name isn't known, inside another sentence.
request-unnamed-person = { $who ->
    [agent] an agent
    [former] a former member
   *[person] a person
}
request-version-changed =
    .title = Request version changed
request-version-changed-answer = Nothing was recorded. { $request } is at v{ $latest }; the answer was for v{ $given }.
request-held-changed =
    .title = Held answer changed
request-held-changed-pick = Nothing was changed. Another answer is held on { $request }: '{ $option }'.
request-held-changed-not-me = Nothing was changed. A Not me decision is already held on { $request }.
request-held-changed-none = Nothing was changed. The answer this was made against is no longer held on { $request }.

core-validation-failed-kind-goal-proposal = Use goal approve or goal decline with the proposal version to decide a goal proposal.

work-end-space-archived = { $space } was archived
work-end-target-gone = The member is no longer in this space.
work-end-agent-gone = The agent no longer exists.
work-end-person-left = No change was made. { $name } has left the organization.
work-end-no-change = No change was made. { $holds ->
    [agent] The agent is already disconnected.
    [in-org] { $name } is already in { $place }.
    [member] { $name } is already a member of { $place }.
    [not-member] { $name } is no longer a member of { $place }.
    [person-removed] The person is already removed.
    [person-change] The person already has that name and role.
    [out] The agent is already out of this space.
    [role] { $name } already has the { $role } role in { $place }.
    [settings] { $name } already has these settings.
    [token] The token is already revoked, stopped or expired.
   *[sign-in] The sign-in is already disconnected.
}
work-end-control-target-gone = The target no longer exists.

request-stale-goal-dropped = { $goal } was dropped
request-stale-entry-removed = { $entry } was removed
request-stale-goal-returned-to-proposed = { $goal } returned to Proposed
request-stale-check-lost-pass = { $goal }'s { $check } lost its pass
request-stale-check-has-no-pass = { $goal }'s { $check } has no pass
core-request-already-stale-reason = Nothing was recorded. { $request } went stale: { $reason }.
request-already-withdrawn-reason-period = Nothing was recorded. { $request } was withdrawn: { $reason }.
work-end-task-ended = { $task } ended

request-channel-cli-token = CLI, token { $token }
core-validation-failed-kind-blocked-goal = { $request } asks for an answer on a blocked goal. Use lorebay request answer.

request-stale-goal-ended = { $goal } was { $state }
request-stale-goal-terms-changed = { $goal } is at terms v{ $version }
request-feed-taken-back = { $answer } · taken back by { $name } (Not me)
request-passed-role-changed = their space role changed
request-passed-goal-accepted = the goal changed owners
request-passed-member-removed = they were removed from the space
request-passed-member-left = they left the space
request-passed-person-removed = they were removed from the org
request-passed-person-left = they left the org
request-feed-taken-back-unnamed = { $answer } · taken back (Not me)
request-relayed-answer-quote = Relayed words “{ $quote }”

task-take-back-leaves-returned = Takes { $task } out of Returned
request-take-back-withdraws-result = Withdraws { $request }, since nobody waits for it
task-take-back-use-request = Use not_me_request to take back a verdict that resolved a Result request.

request-relayed-acknowledgment = Acknowledged
request-agent-departure-label = Effects
request-agent-departure-effects = { $spaces } spaces, { $goals } goals released, { $tasks } tasks canceled, { $planned } planned tasks returned, { $requests } requests withdrawn.
request-agent-departure-tasks = Tasks canceled
request-agent-departure-planned = Planned tasks returned
request-agent-departure-requests = Requests withdrawn
request-agent-departure-goals = Goals released
request-agent-departure-key = { $work } in { $space }

core-validation-failed-gate-needs-goal = Name the goal when naming a gate.
core-validation-failed-check-needs-goal = Name a goal or a task under a goal when naming a check.
core-validation-failed-gate-task-goal = The task belongs to another goal.
core-validation-failed-gate-decider = This gate waits on its designated person; omit to or name that person.
core-validation-failed-goal-approval-no-gate = { $goal } has no such gate. Its gates: { $gates }.
goal-state-invalid-gate-approval = { $goal } is not active, so it takes no Approval asks.
request-approval-gate = { $goal } · Ask before: '{ $wording }'
request-approval-gate-unlisted = { $goal } · Ask before: not listed
request-stale-goal-gate-changed = The gate's wording or person changed
request-stale-goal-gate-removed = The gate was removed
core-validation-failed-hand-off-no-deciders = Nobody else may decide this request.
core-validation-failed-hand-off-deciders = Choose someone who may decide this request: { $people }.
core-validation-failed-hand-off-deciders-more = Choose someone who may decide this request: { $people }, and { $count } more.
request-form-words-removed = Question removed · { $asker } needs to ask again
request-words-removed =
    .title = Question removed
request-agent-words-removed = Nothing was recorded. { $request }'s words were removed, so { $asker } needs to ask again.
