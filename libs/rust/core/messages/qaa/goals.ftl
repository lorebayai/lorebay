# The refusals lorebay-core words for goals.

goal-token-source = [qaa] { $token } ({ $person }'s token)

goal-mode-no-pursuer = [qaa] Only { $goal }'s pursuer can run a goal mode toward { $goal }. Take up { $goal }'s pursuit first.
goal-mode-other-pursuer = [qaa] Only { $goal }'s pursuer can run a goal mode toward { $goal }. { $agent } has been working on { $goal } since { $date }. Ask { $sponsor }.
goal-mode-one-line = [qaa] Send a nonblank goal mode on one line.
goal-dead-ends-part = [qaa] Choose a part from 1 to { $parts }.

core-feed-removed = [qaa] Removed
core-feed-goal-set = [qaa] Set this goal
core-feed-goal-passed-on = [qaa] { $goal } passed to { $owner } · { $cause ->
    [accepted] handed over by { $previous }
    [member_left] { $previous } left the space
    [member_removed] { $previous } was removed from the space
    [person_left] { $previous } left the organization
    [person_removed] { $previous } was removed from the organization
   *[role_changed] { $previous } became a Viewer
}
core-feed-goal-achieved = [qaa] Achieved
core-feed-goal-dropped = [qaa] Dropped
core-feed-goal-reopened = [qaa] Reopened
core-feed-goal-terms-changed = [qaa] Changed terms to v{ $version }
core-feed-decision-voided = [qaa] Took back { $noun } on { $title } (Not me)
core-feed-decision-voided-plain = [qaa] Took back { $noun } (Not me)
core-feed-decision-voided-removed = [qaa] Took back a decision on a removed request
core-feed-goal-declined-reason = [qaa] Declined { $title } · { $reason }
core-feed-goal-declined = [qaa] Declined { $title }
core-feed-goal-declined-plain = [qaa] Declined a request
core-feed-request-answered = [qaa] { $verb } { $title }
core-feed-request-answered-plain = [qaa] { $verb } a request
core-feed-goal-started = [qaa] Started working on { $goal }
core-feed-goal-ended = [qaa] Stopped working on { $goal }
core-feed-goal-health = [qaa]
    { $direction ->
        [now] Now { $health ->
            [on_track] [qaa] On track
            [update_missing] [qaa] Update missing
            [at_risk] At risk
           *[off_track] Off track
        }
       *[ended] No longer { $health ->
            [on_track] [qaa] On track
            [update_missing] [qaa] Update missing
            [at_risk] At risk
           *[off_track] Off track
        }
    }
core-feed-plan-changed = [qaa] Plan changed · { $diff } · "{ $reason }"
core-feed-readings = [qaa] { $check } · { $count } readings · latest { $reading } · { $day }


goal-spend-not-joined = [qaa] The caller holds no work on { $goal }.
goal-spend-required = [qaa] A spend report needs { $field }.
goal-spend-amount = [qaa] Give a finite amount of at least zero.
goal-spend-basis = [qaa] Give a basis of metered, estimated or subscription_share.
goal-spend-time = [qaa] Give an RFC 3339 time no more than five minutes ahead.
goal-spend-task-no-goal = [qaa] Spend needs a task filed under a goal.
goal-spend-total = [qaa] Spend { $total } of { $budget }
goal-spend-nothing-budget = [qaa] { $budget } budget · nothing reported
goal-spend-nothing = [qaa] No spend reported yet
goal-spend-figure = [qaa] { $amount } · { $basis } · { $age }
agent-spend-series = [qaa] Agent spend · { $agent } · { $days } days · { $amounts } · today incomplete
goal-spend-over-budget = [qaa] Spend { $percent }% of budget
goal-spend-zero-budget = [qaa] Spend { $total } over a { $budget } budget
goal-spend-bounds = [qaa] Each agent's own tool enforces its limits.
goal-spend-stop-own = [qaa] Stopping happens in { $agent }'s own chat{ $vendor }
goal-spend-stop-other = [qaa] { $sponsor } stops { $agent } in its own chat{ $vendor }
goal-spend-vendor = [qaa] , in { $vendor }
goal-spend-stop-task = [qaa] Finish { $task }, then stop.
goal-spend-stop-current = [qaa] Finish your current work, then stop.
goal-spend-passed-budget = [qaa] Spend passed the budget

goal-confirm-claimed-many = [qaa] Only { $count } { $kind ->
    [sources] [qaa] sources
   *[agents] [qaa] agents
} report { $keys } pass
goal-confirm-wait = [qaa] { $statement }, so check { $keys } yourself, then confirm { $goal }.
goal-change-agent-only = Only the pursuing agent or an agent of the goal's owner can propose a change.
goal-gates-owner-only = Only { $owner } can edit or remove this goal's ask-first gates.
goal-change-stale = Nothing was recorded. { $goal } is at terms v{ $version }. Read it and propose the change again.
goal-change-step-up-wait = This change rewords a check. Review it in Lorebay before approving it. { $link }
goal-change-version-changed = Nothing was recorded. The proposal is at version { $version }. Read it before deciding.

goal-terms-taken-back = Version { $version } taken back by { $person } (Not me)
goal-drop-taken-back = [qaa] Drop taken back by { $person } (Not me)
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

core-validation-failed-goal-update-required = [qaa] A goal update needs a headline and a health.

core-validation-failed-goal-update-fields = [qaa] Give on_track, at_risk or off_track health; done and stopped cannot be combined.

core-validation-failed-goal-update-too-long = [qaa] Goal update text is { $count } characters; the limit is { $limit }.

core-validation-failed-goal-update-result = [qaa] Link a delivered result version from a task under this goal in this space.

core-feed-goal-update = [qaa] "{ $headline }" · stated { $stated ->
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

core-feed-goal-update-missing = [qaa] No goal update since { $date }; { $results } results since

goal-health-stated = [qaa] { $agent } says { $health ->
    [at_risk] at risk
    [off_track] off track
   *[on_track] on track
} · { $headline }
goal-health-no-agent = [qaa] No agent yet
goal-health-new-no-agent = [qaa] New · no agent yet
goal-health-first-due = [qaa] New · first update due { $date }
goal-health-update-due = [qaa] Update due { $date }
goal-health-update-missing = [qaa] Update missing
goal-update-done = [qaa] { $agent } reports done · { $passed } of { $total } checked

goal-health-ended = [qaa] { $state ->
    [achieved] Achieved
    [declined] Declined
    [proposed] Returned to proposed
   *[dropped] Dropped
}

goal-health-spend-ahead = [qaa] { $spent }% of budget spent, { $time }% of time gone
goal-health-no-check-passed = [qaa] No check passed at { $share }% of time
goal-health-failed-in-row = [qaa] { $count } tasks in a row failed on { $check }
goal-health-silent-pursuer = [qaa] { $agent } has written nothing for { $days } d
goal-health-question-shared = [qaa] A question waiting { $days } d
goal-health-question-waiter = [qaa] { " " }on { $person }
goal-health-question-waiting = [qaa] { $request } waiting { $days } d{ $waiter }
goal-spend-partly-reported = [qaa] { $total } · spend partly reported
goal-spend-reports-stopped = [qaa] reports stopped { $days } d ago · { $agent }'s last report · { $date } · { $sponsor } runs { $agent }
goal-block-select-request = [qaa] Choose the request to answer: { $requests }. Give its ID or key.
request-withdrawn-goal-ended = [qaa] { $goal } is { $state ->
    [achieved] achieved
    [proposed] returned to proposed
   *[dropped] dropped
}.

goal-block-waiting = [qaa] Waiting on { $person }: '{ $needs }' · { $days } d

goal-not-pursuer-only = [qaa] { $action ->
    [blocks] { $agent } is working on { $goal }; only { $agent } blocks it.
    [updates] { $agent } is working on { $goal }; only { $agent } posts its updates.
    [plan] { $agent } is working on { $goal }; only { $agent } revises its plan.
   *[rounds] { $agent } is working on { $goal }; only { $agent } records its rounds.
}

goal-history-invalid-chapter = Give a chapter this goal holds, without a cursor.
goal-history-missing = Update missing
goal-history-no-round = No round yet
goal-history-round = Round { $number } · { $headline }
goal-history-plan = Plan rev { $number } · { $reason } · { $diff }
goal-history-plan-change = Plan changed: { $diff }
goal-history-blocked = [qaa] Blocked{ $named ->
    [yes] { " on " }{ $person }
   *[no] { "" }
}: { $needs }
goal-history-unblocked = [qaa] Block answered by { $actor }: { $answer }
goal-history-block-withdrawn = [qaa] Block withdrawn{ $present ->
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
core-validation-failed-goal-sponsor-agent = [qaa] Choose the ID of an agent pursuing this goal or holding a Working or Waiting task under it.

goal-ack-future = [qaa] Give an answer time in the future.
goal-block-seen = [qaa] Seen · by { $by }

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

goal-standing-exclusive = [qaa] Give a period instead of a deadline and cadence.
goal-standing-fixed-period = [qaa] A standing goal keeps its period. Drop it and set a new goal to change that period.
goal-standing-finite-only = [qaa] Only an active finite goal can be made standing.
goal-standing-period = [qaa] Give day, week, two_weeks or month.
goal-standing-spend-period = [qaa] Name a period that has begun.
goal-standing-spend-amount = [qaa] Give exactly one of period_amount and unsplit, at least zero.
goal-standing-spend-finite = [qaa] A finite goal does not take period spending.
request-stale-goal-standing = [qaa] { $goal } repeats now

goal-standing-held = [qaa] Held { $held } of { $total }
goal-standing-label = [qaa] { $period ->
    [day] day { $number }
    [week] wk { $number }
    [month] month { $number }
   *[other] period { $number }
    }
goal-standing-no-report = [qaa] { $label } · no report run
goal-standing-dates = [qaa] { $label } · { $from }–{ $to }
goal-standing-unsplit = [qaa] { $amount } reported { $date } not split between { $from } and { $to }
goal-standing-partial = [qaa] spend partly reported
goal-standing-burn = [qaa] spend { $percent }% of { $period ->
    [day] this day's
    [week] this week's
    [month] this month's
   *[other] this period's
    } pace

goal-standing-result = [qaa] Period ended · { $result }

goal-offer-owner-only = [qaa] Only the goal's owner or a space Owner or Admin may offer it.
goal-offer-already-owner = [qaa] That person already owns the goal.
goal-offer-already-open = [qaa] This goal already has an open ownership offer.
goal-offer-viewer = [qaa] A Viewer cannot accept ownership of a goal.
goal-offer-no-version = [qaa] An ownership offer takes no version.
goal-proposal-needs-version = [qaa] Give the version of the goal proposal to decline.
goal-offer-restore-preview = [qaa] Return the goal to { $person }.
goal-offer-withdraw-preview = [qaa] Withdraw the open ownership offer.
request-withdrawn-goal-offer = [qaa] The person who made this offer took it back.
request-withdrawn-goal-offer-superseded = [qaa] Another offer or a later ownership change supersedes this offer.
request-withdrawn-goal-offer-owner = [qaa] The person offered { $goal } already owns it.
request-withdrawn-already-owns-goal = [qaa] { $name } already owns the goal.
goal-offer-cannot-withdraw = [qaa] An ownership offer cannot be withdrawn as a request.
goal-offer-words = [qaa] { $offerer } asks you to own { $goal } { $title }. { $owner } stays the owner until { $recipient } accepts.
goal-offer-words-hidden = [qaa] { $offerer } asks you to own { $goal }.
goal-offer-withdrawn-words = [qaa] { $offerer } offered you ownership of { $goal } { $title }. { $owner } stays the owner.
goal-offer-withdrawn-words-hidden = [qaa] { $offerer } offered you ownership of { $goal }.
goal-offer-decide-as-goal = [qaa] Use the goal ownership decision to accept or decline this offer.
goal-history-offered = [qaa] { $offerer } offered ownership of the goal.
goal-history-owner-changed = [qaa] { $person } took over from { $previous }.
goal-history-offer-declined = [qaa] { $person } declined ownership of the goal.

goal-offer-person-only = [qaa] Only a person can own a goal.
goal-offer-member-only = [qaa] Only people in { $space } can own a goal.
goal-offer-non-viewer = [qaa] Viewers in { $space } cannot own a goal.
