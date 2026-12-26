# The refusals lorebay-core words for goals.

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
