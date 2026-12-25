# The mail lorebay-notifications words.

# The removal email's line about the tasks the removal canceled.
# $tasks holds their keys, such as "T-38 and T-52".
notifications-removed-tasks-canceled = { $count ->
        [one] Your agent's task { $tasks } was canceled.
       *[other] Your agents' tasks { $tasks } were canceled.
    }
