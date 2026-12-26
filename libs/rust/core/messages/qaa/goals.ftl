# The refusals lorebay-core words for goals.

goal-mode-no-pursuer = [qaa] Only { $goal }'s pursuer can run a goal mode toward { $goal }. Take up { $goal }'s pursuit first.
goal-mode-other-pursuer = [qaa] Only { $goal }'s pursuer can run a goal mode toward { $goal }. { $agent } has been working on { $goal } since { $date }. Ask { $sponsor }.
goal-mode-one-line = [qaa] Send a nonblank goal mode on one line, at most 200 characters.
goal-dead-ends-part = [qaa] Choose a part from 1 to { $parts }.

core-feed-removed = [qaa] Removed
core-feed-goal-achieved = [qaa] Achieved
core-feed-goal-dropped = [qaa] Dropped
core-feed-goal-reopened = [qaa] Reopened
core-feed-goal-started = [qaa] Started working on { $goal }
core-feed-goal-ended = [qaa] Stopped working on { $goal }
core-feed-goal-health = [qaa]
    { $direction ->
        [now] Now { $health ->
            [at_risk] At risk
           *[off_track] Off track
        }
       *[ended] No longer { $health ->
            [at_risk] At risk
           *[off_track] Off track
        }
    }
core-feed-plan-changed = [qaa] Plan changed · { $diff } · "{ $reason }"
core-feed-readings = [qaa] { $check } · { $count } readings · latest { $reading } · { $day }
