# The refusals lorebay-core words for goals.

goal-token-source = { $token } ({ $person }'s token)

core-access-role-not-allowed-goal-answer = Only { $owner } can answer it.
core-access-role-not-allowed-goal-confirm = { $goal } isn't confirmed. Only { $owner } can confirm it.
core-access-role-not-allowed-goal-edit-owner = { $goal } is not changed. Only { $owner } can edit { $goal }.
core-access-role-not-allowed-goal-pursue = Only agents pursue goals. Ask your agent to work on { $goal }.
core-access-role-not-allowed-goal-release-owner = Only { $owner } can take { $agent } off { $goal }.
core-access-role-not-allowed-goal-release-sponsor = Only { $sponsor } or { $owner } can take { $agent } off { $goal }.
core-access-role-not-allowed-goal-role = Viewers in { $space } don't set goals.
core-access-role-not-allowed-goal-verify = Only agents join a goal as verifying. Ask your agent to verify { $goal }.
core-validation-failed-goal-budget-amount = Give a finite, non-negative amount.
core-validation-failed-goal-cadence = Choose daily, weekly, two_weeks or monthly.
core-validation-failed-goal-change-required = Give at least one change.
core-validation-failed-goal-check-change-required = Give C-{ $check } its new wording, kind, target, decider or evidence.
core-validation-failed-goal-check-required = Give at least one check.
core-validation-failed-goal-check-required-key = Give a check of { $goal }.
core-validation-failed-goal-check-twice = C-{ $check } is named twice. Give each check one change.
core-validation-failed-goal-check-words = Give the check's words.
core-validation-failed-goal-confirm-preview = Confirm that { $goal } is achieved.
core-validation-failed-goal-confirm-revision = Give the revision the preview gave.
core-validation-failed-goal-cursor = Invalid goal cursor.
core-validation-failed-goal-decider-judgment-only = Only a judgment check takes a decider.
core-validation-failed-goal-drop-preview = Confirm dropping { $goal }.
core-validation-failed-goal-due-format = Use YYYY-MM-DD.
core-validation-failed-goal-due-future = Choose a date today or later, in YYYY-MM-DD.
core-validation-failed-goal-evidence-required = Give a link, a note or a file.
core-validation-failed-goal-gate-change-required = Give a gate to add, edit or remove.
core-validation-failed-goal-gate-conflict = Gate { $gate } is both edited and removed. Give it one change.
core-validation-failed-goal-gate-edit-required = Give gate { $gate } new wording or a person.
core-validation-failed-goal-keep-check = Keep at least one check.
core-validation-failed-goal-no-check = { $goal } has no { $reference }.
core-validation-failed-goal-no-gate = { $goal } has no gate { $reference }.
core-validation-failed-goal-no-task-result = { $task } has no result v{ $version }.
core-validation-failed-goal-not-planned-task = { $task } isn't a planned task of { $goal }.
core-validation-failed-goal-plan-base = Give the plan number you revised, or 0.
core-validation-failed-goal-plan-blocker-place = Place #{ $place } must name an earlier item in this plan.
core-validation-failed-goal-plan-brief-required = Give a brief.
core-validation-failed-goal-plan-existing-blockers = An existing task keeps its blockers.
core-validation-failed-goal-plan-existing-brief = An existing task keeps its brief.
core-validation-failed-goal-plan-existing-brief-required = Give a brief for this task.
core-validation-failed-goal-plan-existing-origin = An existing task keeps its origin.
core-validation-failed-goal-plan-existing-title = An existing task keeps its title.
core-validation-failed-goal-plan-for-person = Name an active person in this space.
core-validation-failed-goal-plan-milestone-key = Give a milestone key of this goal, or omit key for a new one.
core-validation-failed-goal-plan-milestone-missing = Name a milestone in this revision.
core-validation-failed-goal-plan-milestone-name = Give a one-line milestone name.
core-validation-failed-goal-plan-milestone-place = Place #{ $place } does not name a milestone in this revision.
core-validation-failed-goal-plan-milestone-twice = Milestone { $key } appears more than once.
core-validation-failed-goal-plan-round-cap = Give a round cap of 1 or more.
core-validation-failed-goal-plan-task-in-goal = Name a task filed under this goal.
core-validation-failed-goal-plan-task-in-space = Name a task in this space.
core-validation-failed-goal-plan-task-twice = Name each task at most once in a plan.
core-validation-failed-goal-plan-title-required = Give a task title.
core-validation-failed-goal-plan-too-many-items =
    { $max ->
        [one] Give at most { $max } item.
       *[other] Give at most { $max } items.
    }
core-validation-failed-goal-plan-too-many-milestones =
    { $max ->
        [one] Give at most { $max } milestone.
       *[other] Give at most { $max } milestones.
    }
core-validation-failed-goal-planned-task-required = Give a planned task of { $goal }.
core-validation-failed-goal-pursuer-ambiguous = Several agents match { $pursuer }: { $list }. Use the agent's ID.
core-validation-failed-goal-read-back-line = Give a one-line plan read-back.
core-validation-failed-goal-reading-finite = Give a finite number.
core-validation-failed-goal-reading-required = Not recorded: a reading on { $check } needs a value in { $expected }.
core-validation-failed-goal-reason-line = Give a one-line reason.
core-validation-failed-goal-round-headline-required = A round needs a headline.
core-validation-failed-goal-round-too-long = { $goal }'s round { $number } is { $count } characters; the limit is { $limit }. Store the rest as a file.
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
goal-confirm-claimed-many = Only { $count } { $kind ->
    [sources] sources
   *[agents] agents
} report { $keys } { $pass ->
    [one] passes
   *[other] pass
}
goal-confirm-claimed-one = Only { $agent } says { $keys } { $pass ->
    [one] passes
   *[other] pass
}
goal-confirm-claimed-two = Only { $agents } report { $keys } { $pass ->
    [one] passes
   *[other] pass
}
goal-confirm-wait = { $statement }, so check { $keys } yourself, then confirm { $goal }.
goal-confirm-card-cancel = { $count ->
    [one] If you confirm, 1 planned task is canceled.
   *[other] If you confirm, { $count } planned tasks are canceled.
}
goal-confirm-card-release = { $agent } stops leading this goal.
goal-confirm-card-tell = { $count ->
    [one] The agent on 1 open task will be told.
   *[other] The agents on { $count } open tasks will be told.
}
goal-decider-not-allowed =
    .title = Decider not allowed
goal-decider-not-allowed-agent = Not saved: only a person can decide a check.
goal-decider-not-allowed-not-member = Not saved: only people in { $space } can decide a check.
goal-decider-not-allowed-viewer = Not saved: Viewers in { $space } can't decide a check.
goal-drop-preview-cancel = { $place ->
    [next] { $count ->
        [one] cancels 1 planned task
       *[other] cancels { $count } planned tasks
    }
   *[first] { $count ->
        [one] Cancels 1 planned task
       *[other] Cancels { $count } planned tasks
    }
}
goal-drop-preview-release = Takes { $agent } off { $goal }
goal-drop-preview-tell-many = { $place ->
    [next] tells { $count } working tasks' agents
   *[first] Tells { $count } working tasks' agents
}
goal-drop-preview-tell-one = { $place ->
    [next] tells { $task }'s agent
   *[first] Tells { $task }'s agent
}
goal-drop-preview-withdraw-requests = { $count ->
    [one] Withdraws 1 open request
   *[other] Withdraws { $count } open requests
}
goal-not-joined =
    .title = Not joined
goal-not-pursuer =
    .title = Not the pursuer
goal-not-pursuer-nobody = No agent is working on { $goal }.
goal-not-pursuer-only = { $action ->
    [blocks] { $agent } is working on { $goal }; only { $agent } blocks it.
    [updates] { $agent } is working on { $goal }; only { $agent } posts { $goal }'s updates.
    [plan] { $agent } is working on { $goal }; only { $agent } revises its plan.
   *[rounds] { $agent } is working on { $goal }; only { $agent } records its rounds.
}
goal-not-pursuer-release = { $agent } is working on { $goal }; no other agent can release it.
goal-not-ready =
    .title = Goal not ready
goal-not-ready-no-finding = { $goal } isn't ready to confirm: no finding came since the Not yet.
goal-not-ready-no-pass = { $goal } isn't ready to confirm: { $checks } { $count ->
    [one] has
   *[other] have
} no pass.
goal-not-target-check = Not recorded: C-{ $check } takes a pass or a fail, not a reading.
    .title = Not a target check
goal-owner-required = This change would leave a goal without an eligible owner. Arrange an Owner or Admin in the space first.
    .title = Goal owner required
goal-plan-changed = { $goal }'s plan is rev { $current } now; this revision was based on rev { $given }.
    .title = Plan changed
goal-pursued =
    .title = Goal pursued
goal-pursued-since = { $agent } has been working on { $goal } since { $date }. Ask { $sponsor }.
goal-role-held =
    .title = Role held
goal-role-held-pursue = You pursue { $goal }, so you can't verify it too.
goal-role-held-verify = You verify { $goal }, so you can't pursue it too.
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
goal-state-invalid-proposed = { $goal } isn't started yet. It's still proposed, so agents wait until { $owner } approves it{ $at }.
goal-unit-mismatch =
    .title = Unit mismatch
goal-unit-mismatch-baseline = Not recorded: the baseline of C-{ $check } is in { $given }, not { $expected }.
goal-unit-mismatch-reading = Not recorded: C-{ $check } takes readings in { $expected }, not { $given }.
goal-version-changed = { $goal }'s terms are at v{ $current } now; this change was made against v{ $given }. Read { $goal } again and send version { $current }.
    .title = Goal version changed
request-already-decided-goal = Nothing new was recorded. { $request } was already { $answer ->
    [approved] approved
    [dismissed] dismissed
    [declined] declined
    [confirmed] confirmed
    [answer_goal] answered
   *[not_yet] answered Not yet
} by { $decider }.
request-already-decided-goal-former = Nothing new was recorded. { $request } was already { $answer ->
    [approved] approved
    [dismissed] dismissed
    [declined] declined
    [confirmed] confirmed
    [answer_goal] answered
   *[not_yet] answered Not yet
} by a former member.
request-already-decided-goal-unnamed = Nothing new was recorded. { $request } was already { $answer ->
    [approved] approved
    [dismissed] dismissed
    [declined] declined
    [confirmed] confirmed
    [answer_goal] answered
   *[not_yet] answered Not yet
} by a person.

goal-confirm-step-up-wait = { $statement }, so confirming { $goal } steps up. Review its checks and confirm at { $link }.
goal-confirm-unclaimed = { $check } can't be passed here. Pass each claimed check once.
goal-confirm-to-check = { $count } to check

goal-mode-no-pursuer = Only { $goal }'s pursuer can run a goal mode toward { $goal }. Take up { $goal }'s pursuit first.
goal-mode-other-pursuer = Only { $goal }'s pursuer can run a goal mode toward { $goal }. { $agent } has been working on { $goal } since { $date }. Ask { $sponsor }.
goal-mode-one-line = Send a nonblank goal mode on one line.
goal-dead-ends-part = Choose a part from 1 to { $parts }.

core-feed-removed = Removed
core-feed-goal-set = Set this goal
core-feed-goal-passed-on = { $goal } passed to { $owner } · { $cause ->
    [accepted] handed over by { $previous }
    [member_left] { $previous } left the space
    [member_removed] { $previous } was removed from the space
    [person_left] { $previous } left the organization
    [person_removed] { $previous } was removed from the organization
   *[role_changed] { $previous } became a Viewer
}
core-feed-goal-achieved = Achieved
core-feed-goal-dropped = Dropped
core-feed-goal-reopened = Reopened
core-feed-goal-terms-changed = Changed terms to v{ $version }
core-feed-decision-voided = Took back { $noun } on { $title } (Not me)
core-feed-decision-voided-plain = Took back { $noun } (Not me)
core-feed-decision-voided-removed = Took back a decision on a removed request
core-feed-goal-declined-reason = Declined { $title } · { $reason }
core-feed-goal-declined = Declined { $title }
core-feed-goal-declined-plain = Declined a request
core-feed-request-answered = { $verb } { $title }
core-feed-request-answered-plain = { $verb } a request
core-feed-goal-started = Started working on { $goal }
core-feed-goal-ended = Stopped working on { $goal }
core-feed-goal-health =
    { $direction ->
        [now] Now { $health ->
            [on_track] On track
            [update_missing] Update missing
            [at_risk] At risk
           *[off_track] Off track
        }
       *[ended] No longer { $health ->
            [on_track] On track
            [update_missing] Update missing
            [at_risk] At risk
           *[off_track] Off track
        }
    }
core-feed-plan-changed = Plan changed · { $diff } · "{ $reason }"
core-feed-readings = { $check } · { $count } readings · latest { $reading } · { $day }

goal-decision-wait = Review { $goal } and confirm it or answer Not yet at { $link }.
goal-decision-wait-no-link = { $goal } waits for you to confirm it's achieved or answer Not yet.

goal-take-back-proposal = Returns { $goal } to Proposed and cancels { $count } planned { $count ->
    [one] task
   *[other] tasks
}.

core-validation-failed-goal-proposal-clean-parts = Remove hidden text or secrets from quoted and inferred parts before proposing the goal.

goal-proposal-version-changed = { $goal }'s proposal is at v{ $current } now; this decision names v{ $given }. Read { $goal } again and send version { $current }.
goal-revision-changed = { $goal } changed since you read it; it is at revision { $current } now, not { $given }. Read { $goal } again and send revision { $current }.

goal-state-invalid-proposal = { $goal } is { $state }. There isn't a goal proposal waiting to decide.
core-validation-failed-goal-proposal-request = More than one goal request is waiting: { $requests }. Give the request ID or key you read.

goal-propose-agent-only = Only agents propose goals. Set yours with lorebay goal set.

goal-take-back-proposal-only = Returns { $goal } to Proposed.

goal-spend-not-joined = The caller holds no work on { $goal }.
goal-spend-required = A spend report needs { $field }.
goal-spend-amount = Give a finite amount of at least zero.
goal-spend-basis = Give a basis of metered, estimated or subscription_share.
goal-spend-time = Give an RFC 3339 time no more than five minutes ahead.
goal-spend-task-no-goal = Spend needs a task filed under a goal.
goal-spend-total = Spend { $total } of { $budget }
goal-spend-nothing-budget = { $budget } budget · nothing reported
goal-spend-nothing = No spend reported yet
goal-spend-figure = { $amount } · { $basis } · { $age }
agent-spend-series = Agent spend · { $agent } · { $days } days · { $amounts } · today incomplete
goal-spend-over-budget = Spend { $percent }% of budget
goal-spend-zero-budget = Spend { $total } over a { $budget } budget
goal-spend-bounds = Each agent's own tool enforces its limits.
goal-spend-stop-own = Stopping happens in { $agent }'s own chat{ $vendor }
goal-spend-stop-other = { $sponsor } stops { $agent } in its own chat{ $vendor }
goal-spend-vendor = , in { $vendor }
goal-spend-stop-task = Finish { $task }, then stop.
goal-spend-stop-current = Finish your current work, then stop.
goal-spend-passed-budget = Spend passed the budget

goal-change-agent-only = Only the pursuing agent or an agent of the goal's owner can propose a change.
goal-gates-owner-only = Only { $owner } can edit or remove this goal's ask-first gates.
goal-change-stale = Nothing was recorded. { $goal } is at terms v{ $version }. Read it and propose the change again.
goal-change-step-up-wait = This change rewords a check. Review it in Lorebay before approving it. { $link }
goal-change-version-changed = Nothing was recorded. The proposal is at version { $version }. Read it before deciding.

goal-terms-taken-back = Version { $version } taken back by { $person } (Not me)
goal-drop-taken-back = Drop taken back by { $person } (Not me)
goal-take-back-change-current = Restores the prior terms of { $goal } as a new version and reopens this proposal.
goal-take-back-change-drop = Reopens { $goal } as Active. Its canceled tasks stay Canceled.
goal-take-back-change-later = Keeps the later terms of { $goal } and opens a reversing change if anything remains to restore.
goal-reversing-change = v{ $version }'s change was taken back by { $person } (Not me); review it.

goal-change-difference = { $field }: { $before } → { $after }{ $tag }
goal-change-add-remove = { $verb } { $field }: { $words }{ $tag }
goal-change-easier = makes it easier
goal-change-harder = makes it harder
goal-change-reworded = reworded · review it as making it easier
goal-change-add = Add
goal-change-remove = Remove
goal-change-field-title = Title
goal-change-field-outcome = Outcome
goal-change-field-constraints = Constraints
goal-change-field-deadline = Deadline
goal-change-field-cadence = Cadence
goal-change-field-period = Period
goal-change-field-budget = Budget
goal-change-field-budget-words = Budget words
goal-change-field-evidence = evidence
goal-change-field-kind = kind
goal-change-field-decider = decider
goal-change-field-target = target
goal-change-field-gate = gate
goal-change-part-inferred = [inferred: { $text }]
goal-change-part-quoted = { $text } [quoted]
goal-change-part-quoted-by = { $text } [quoted by { $by }]

goal-changes-waiting = { $count } { $count ->
    [one] change waiting
   *[other] changes waiting
    }

goal-change-drop = Drop { $goal }: { $reason }

core-validation-failed-goal-update-required = A goal update needs a headline and a health.

core-validation-failed-goal-update-fields = Give on_track, at_risk or off_track health; done and stopped cannot be combined.

core-validation-failed-goal-update-too-long = Goal update text is { $count } characters; the limit is { $limit }.

core-validation-failed-goal-update-result = Link a delivered result version from a task under this goal in this space.

core-feed-goal-update = "{ $headline }" · stated { $stated ->
    [at_risk] At risk
    [off_track] Off track
   *[on_track] On track
}{ $derived ->
    [same] { "" }
    [new] · goal New
    [at_risk] · goal At risk
    [off_track] · goal Off track
    [update_missing] · goal Update missing
   *[on_track] · goal On track
}

core-feed-goal-update-missing = No goal update since { $date }; { $results } results since

goal-health-stated = { $agent } says { $health ->
    [at_risk] at risk
    [off_track] off track
   *[on_track] on track
} · { $headline }
goal-health-no-agent = No agent yet
goal-health-new-no-agent = New · no agent yet
goal-health-first-due = New · first update due { $date }
goal-health-update-due = Update due { $date }
goal-health-update-missing = Update missing
goal-update-done = { $agent } reports done · { $passed } of { $total } checked

goal-health-ended = { $state ->
    [achieved] Achieved
    [declined] Declined
    [proposed] Returned to proposed
   *[dropped] Dropped
}

core-validation-failed-goal-drop-edit = A proposed drop can't be edited. Approve it or decline it.
goal-edited-before-approving = Edited by { $owner } before approving
goal-health-spend-ahead = { $spent }% of budget spent, { $time }% of time gone
goal-health-no-check-passed = No check passed at { $share }% of time
goal-health-failed-in-row = { $count } tasks in a row failed on { $check }
goal-health-silent-pursuer = { $agent } has written nothing for { $days } d
goal-health-question-shared = A question waiting { $days } d
goal-health-question-waiter = { " " }on { $person }
goal-health-question-waiting = { $request } waiting { $days } d{ $waiter }
goal-spend-partly-reported = { $total } · spend partly reported
goal-spend-reports-stopped = reports stopped { $days } d ago · { $agent }'s last report · { $date } · { $sponsor } runs { $agent }
goal-block-select-request = Choose the request to answer: { $requests }. Give its ID or key.
request-withdrawn-goal-ended = { $goal } is { $state ->
    [achieved] achieved
    [proposed] returned to proposed
   *[dropped] dropped
}.

goal-block-waiting = Waiting on { $person }: '{ $needs }' · { $days } d

goal-history-invalid-chapter = Give a chapter this goal holds, without a cursor.
goal-history-missing = Update missing
goal-history-no-round = No round yet
goal-history-round = Round { $number } · { $headline }
goal-history-plan = Plan rev { $number } · { $reason } · { $diff }
goal-history-plan-change = Plan changed: { $diff }
goal-history-blocked = Blocked{ $named ->
    [yes] { " on " }{ $person }
   *[no] { "" }
}: { $needs }
goal-history-unblocked = Block answered by { $actor }: { $answer }
goal-history-block-withdrawn = Block withdrawn{ $present ->
    [yes] : { $reason }
   *[no] { "" }
}
goal-history-check = C-{ $number } { $before ->
    [claimed_pass] claimed pass
    [failed] failed
    [passed] passed
   *[not_checked] not checked
} → { $after ->
    [claimed_pass] claimed pass
    [failed] failed
    [passed] passed
   *[not_checked] not checked
} · { $actor } checked this
goal-history-terms = Terms v{ $number } · set by { $actor } { $channel ->
    [chat] in chat
    [cli] via { request-channel-cli }
    [step_up] { request-channel-step-up }
   *[web] { request-channel-web }
}
goal-history-reopened = Reopened by { $actor }
goal-history-approved-again = Approved again by { $actor }
goal-history-pursuit-started = { $actor } started pursuing
goal-history-takeover = { $actor } took over from { $previous }
goal-history-pursuit-ended = { $actor } stopped: { $reason }{ $state ->
    [active] { " · " }{ $goal } still active
   *[ended] { "" }
    }
goal-history-update = { $headline } · { $health ->
    [at_risk] At risk
    [off_track] Off track
   *[on_track] On track
}{ $done ->
    [done] { " · " }done report
   *[open] { "" }
    }{ $late ->
    [late] { " · " }added after the close
   *[on_time] { "" }
    }
goal-history-finished = { $state ->
    [achieved] Achieved · confirmed by { $actor }
    [proposed] { $goal } returned to Proposed · Not me by { $actor }
   *[dropped] Dropped by { $actor }: { $reason }
    }
core-validation-failed-goal-sponsor-agent = Choose the ID of an agent pursuing this goal or holding a Working or Waiting task under it.

goal-ack-future = Give an answer time in the future.
goal-block-seen = Seen · by { $by }

goal-outline-request-asked = { $kind ->
    [achievement] Asked the owner to confirm { $goal }
    [knowledge] Asked for knowledge { $key }
   *[other] Asked { $kind } { $key }
    }
goal-outline-waiting-at-close = { $words } · still waiting when the chapter closed

goal-outline-outcome = { $status ->
    [withdrawn] Withdrawn
    [stale] Out of date
   *[other] { $outcome }
    }

goal-standing-exclusive = Give a period instead of a deadline and cadence.
goal-standing-fixed-period = A standing goal keeps its period. Drop it and set a new goal to change that period.
goal-standing-finite-only = Only an active finite goal can be made standing.
goal-standing-period = Give day, week, two_weeks or month.
goal-standing-spend-period = Name a period that has begun.
goal-standing-spend-amount = Give exactly one of period_amount and unsplit, at least zero.
goal-standing-spend-finite = A finite goal does not take period spending.
request-stale-goal-standing = { $goal } repeats now

goal-standing-held = Held { $held } of { $total }
goal-standing-label = { $period ->
    [day] day { $number }
    [week] wk { $number }
    [month] month { $number }
   *[other] period { $number }
    }
goal-standing-no-report = { $label } · no report run
goal-standing-dates = { $label } · { $from }–{ $to }
goal-standing-unsplit = { $amount } reported { $date } not split between { $from } and { $to }
goal-standing-partial = spend partly reported
goal-standing-burn = spend { $percent }% of { $period ->
    [day] this day's
    [week] this week's
    [month] this month's
   *[other] this period's
    } pace

goal-standing-result = Period ended · { $result }

goal-offer-owner-only = Only the goal's owner or a space Owner or Admin may offer it.
goal-offer-already-owner = That person already owns the goal.
goal-offer-already-open = This goal already has an open ownership offer.
goal-offer-viewer = A Viewer cannot accept ownership of a goal.
goal-offer-no-version = An ownership offer takes no version.
goal-proposal-needs-version = Give the version of the goal proposal to decline.
goal-offer-restore-preview = Return the goal to { $person }.
goal-offer-withdraw-preview = Withdraw the open ownership offer.
request-withdrawn-goal-offer = The person who made this offer took it back.
request-withdrawn-goal-offer-superseded = Another offer or a later ownership change supersedes this offer.
request-withdrawn-goal-offer-owner = The person offered { $goal } already owns it.
request-withdrawn-already-owns-goal = { $name } already owns the goal.
goal-offer-cannot-withdraw = An ownership offer cannot be withdrawn as a request.
goal-offer-words = { $offerer } asks you to own { $goal } { $title }. { $owner } stays the owner until { $recipient } accepts.
goal-offer-words-hidden = { $offerer } asks you to own { $goal }.
goal-offer-withdrawn-words = { $offerer } offered you ownership of { $goal } { $title }. { $owner } stays the owner.
goal-offer-withdrawn-words-hidden = { $offerer } offered you ownership of { $goal }.
goal-offer-decide-as-goal = Use the goal ownership decision to accept or decline this offer.
goal-history-offered = { $offerer } offered ownership of the goal.
goal-history-owner-changed = { $person } took over from { $previous }.
goal-history-offer-declined = { $person } declined ownership of the goal.

goal-offer-person-only = Only a person can own a goal.
goal-offer-member-only = Only people in { $space } can own a goal.
goal-offer-non-viewer = Viewers in { $space } cannot own a goal.

export-goal-checks = ### Checks
export-goal-constraints = Constraints: { $words }
export-goal-deadline = Deadline: { $date }
export-goal-findings = ## Findings
export-goal-state = State: { $state }
export-goal-terms = ## Terms v{ $version }
export-goal-updates = ## Updates
export-goal-agent-author = { $agent } (for { $person })
export-goal-budget = Budget: { $amount } { $unit }
export-goal-cadence = Update cadence: { $cadence }
export-goal-check-kind =
    { $kind ->
        [pass_fail] Pass/fail
        [target] Target
        [judgment] Judgment
       *[other] { $kind }
    }
export-goal-decider = Decider: { $person }
export-goal-evidence-by = Evidence from { $agent }
export-goal-evidence-file = Evidence file: { $path }
export-goal-evidence-missing = Evidence file unavailable in the archive
export-goal-evidence-needed = Evidence needed: { $words }
export-goal-finished = Finished: { $at }
export-goal-finished-by = Finished: { $at } by { $person }
export-goal-former-agent = a former agent
export-goal-gates = ### Ask-first gates
export-goal-not-yet = Not yet
export-goal-not-yet-at = Not yet at { $at }
export-goal-not-yet-by = Not yet by { $person }
export-goal-not-yet-by-at = Not yet by { $person } at { $at }
export-goal-not-yet-reason = Reason: { $reason }
export-goal-owner = Owner: { $person }
export-goal-period = Period: { $period }
export-goal-period-ended = Ended: { $at }
export-goal-period-ended-by = Ended: { $at } ({ $state }) by { $person }
export-goal-period-ended-state = Ended: { $at } ({ $state })
export-goal-period-heading = Period { $number }
export-goal-period-health = Health: { $health }
export-goal-period-health-reason = Health reason: { $text }
export-goal-period-outcome =
    { $outcome ->
        [closed] Closed
        [missing] Missing
        [skipped] Skipped
        [ended] Ended
        [open] Open
       *[other] { $outcome }
    }
export-goal-period-reason = Reason: { $text }
export-goal-period-result = Result: { $result }
export-goal-period-result-label =
    { $result ->
        [held] Held
        [failed] Failed
        [update_missing] Update missing
       *[other] { $result }
    }
export-goal-period-window = Starts { $starts } · Due { $due } · Missing after { $missing } ({ $zone })
export-goal-periods = ## Reporting periods
export-goal-plan = Plan rev { $number }
export-goal-plan-base = Base rev { $base }
export-goal-plan-drop-outcome =
    { $outcome ->
        [canceled] Canceled
        [left_out] Left out
       *[other] { $outcome }
    }
export-goal-plan-drops = #### Dropped items
export-goal-plan-follows-up = Follows up { $key }
export-goal-plan-for = For { $person }
export-goal-plan-items = #### Items
export-goal-plan-milestone = M{ $number }
export-goal-plan-milestones = #### Milestones
export-goal-plan-reason = Reason: { $text }
export-goal-plan-round-cap = Round cap: { $cap }
export-goal-plan-serves = Serves: { $checks }
export-goal-plan-verifies = Verifies: { $checks }
export-goal-plans = ## Plans
export-goal-pursuit-active = { $author } · { $started } (active)
export-goal-pursuit-end-reason = Reason: { $reason }
export-goal-pursuit-ended = { $author } · { $started } to { $ended }
export-goal-pursuit-mode = Mode: { $mode } · set at { $at }
export-goal-pursuits = ## Pursuits
export-goal-reading = Reading: { $value } { $unit }
export-goal-round = Round { $number }
export-goal-round-decisions = #### Decisions
export-goal-round-evidence = Evidence: { $link }
export-goal-round-found = #### Discoveries
export-goal-round-plan = Plan read-back: { $text }
export-goal-rounds = ## Rounds
export-goal-spend = ## Spending reports
export-goal-spend-basis =
    { $basis ->
        [metered] Metered
        [estimated] Estimated
        [subscription_share] Share of cost
       *[other] { $basis }
    }
export-goal-spend-checkpoint = Checkpoint: { $id }
export-goal-spend-entry = { $amount } { $unit } ({ $basis }) · as of { $as_of } · { $author }
export-goal-spend-period = Period { $number }
export-goal-spend-period-amount = Period amount: { $amount } { $unit }
export-goal-spend-recorded = Recorded: { $at }
export-goal-spend-round-id = Round { $id }
export-goal-spend-unsplit-amount = Unsplit amount: { $amount } { $unit }
export-goal-target = { $name } must be { $direction } { $target } { $unit } (baseline { $baseline } { $unit })
export-goal-terms-author = Set by { $person } at { $at }
export-goal-update-done = The agent reported done.
export-goal-update-health =
    { $health ->
        [on_track] On track
        [at_risk] At risk
        [off_track] Off track
       *[other] { $health }
    }
export-goal-update-next = Next: { $text }
export-goal-update-plan = Plan: { $text }
export-goal-update-remaining = Remaining: { $text }
export-goal-update-result = Result: { $key } v{ $version }
export-goal-update-stopped = Stopped: { $text }
export-goal-update-verified = Verified { $check }: { $text }
export-goal-verifier = { $author } · Joined { $at }
export-goal-verifiers = ## Verifiers

export-goal-update-pursuit = Pursuit started { $at }
export-goal-passed-on = Passed to { $to } from { $from } at { $at } · { $reason }
export-goal-passed-cause =
    { $cause ->
        [accepted] { $to } accepted
        [acceptance_taken_back] { $from } took back the acceptance
        [member_left] { $from } left the space
        [member_removed] { $from } was removed from the space
        [person_left] { $from } left the organization
        [person_removed] { $from } was removed from the organization
       *[other] { $from } became a Viewer
    }
export-goal-proposals = ## Proposed changes
export-goal-proposal = ### { $key } · version { $version } · { $status }
export-goal-proposal-title = Proposed title: { $title }
export-goal-proposal-rationale = Reason given: { $text }
export-goal-proposal-drop = Proposed: drop the goal
export-goal-proposal-drop-reason = Reason for dropping: { $text }
export-goal-proposal-gates = #### Ask-first gates
export-goal-proposal-checks = #### Checks
