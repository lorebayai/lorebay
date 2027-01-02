# The mail lorebay-notifications words.
notifications-recorded-answer = [qaa] Answered

# The IDs tests read in the fixture language.
notifications-kind-security = [qaa] Security
notifications-why-waiting = [qaa] Sent because this is waiting on you.
notifications-unsubscribe = [qaa] Unsubscribe
notifications-manage = [qaa] Email settings
notifications-always-safety = [qaa] We always send this, for your safety.
notifications-your-agent-first = [qaa] Your agent
notifications-your-organization-first = [qaa] Your organization
notifications-relay-two = [qaa] { $first } and { $second }
notifications-relay-others = { $count ->
        [one] [qaa] { $first } and 1 other
       *[other] [qaa] { $first } and { $count } others
    }
notifications-digest-for-you = [qaa] For you
notifications-digest-nothing = [qaa] { $org }: nothing new · { $date }
notifications-digest-updates = { $count ->
        [one] [qaa] { $org }: { $count } update · { $date }
       *[other] [qaa] { $org }: { $count } updates · { $date }
    }
notifications-digest-waiting = [qaa] { $org }: { $waiting } waiting on you · { $date }
notifications-digest-waiting-first = { $waiting ->
        [one] [qaa] { $org }: { $waiting } waiting on you: { $first }
       *[other] [qaa] { $org }: { $waiting } waiting on you: { $first }
    }
notifications-digest-clear-subject-results = { $count ->
        [one] [qaa] { $org }: { $count } new result, nothing waiting on you · { $date }
       *[other] [qaa] { $org }: { $count } new results, nothing waiting on you · { $date }
    }
notifications-digest-clear-subject-failed = { $count ->
        [one] [qaa] { $org }: { $count } task failed, nothing waiting on you · { $date }
       *[other] [qaa] { $org }: { $count } tasks failed, nothing waiting on you · { $date }
    }
notifications-digest-clear-subject-goals = { $count ->
        [one] [qaa] { $org }: { $count } goal changed, nothing waiting on you · { $date }
       *[other] [qaa] { $org }: { $count } goals changed, nothing waiting on you · { $date }
    }
notifications-digest-weekly-off-track-subject = { $off ->
        [one] [qaa] { $org }: { $off } goal off track
       *[other] [qaa] { $org }: { $off } goals off track
    }
notifications-digest-weekly-off-and-on-subject = { $off ->
        [one] [qaa] { $org }: { $off } goal is off track, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
       *[other] [qaa] { $org }: { $off } goals are off track, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
    }
notifications-digest-weekly-at-risk-subject = { $risk ->
        [one] [qaa] { $org }: { $risk } goal at risk
       *[other] [qaa] { $org }: { $risk } goals at risk
    }
notifications-digest-weekly-at-risk-and-on-subject = { $risk ->
        [one] [qaa] { $org }: { $risk } goal is at risk, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
       *[other] [qaa] { $org }: { $risk } goals are at risk, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
    }
notifications-digest-weekly-on-track-subject = { $count ->
        [one] [qaa] { $org }: { $count } goal on track
       *[other] [qaa] { $org }: { $count } goals on track
    }
notifications-digest-weekly-changed-subject = { $count ->
        [one] [qaa] { $org }: { $count } goal changed
       *[other] [qaa] { $org }: { $count } goals changed
    }
notifications-digest-nothing-personal = [qaa] For you: nothing new · { $date }
notifications-digest-updates-personal = { $count ->
        [one] [qaa] For you: { $count } update · { $date }
       *[other] [qaa] For you: { $count } updates · { $date }
    }
notifications-digest-waiting-personal = [qaa] For you: { $waiting } waiting on you · { $date }
notifications-digest-waiting-first-personal = { $waiting ->
        [one] [qaa] For you: { $waiting } waiting on you: { $first }
       *[other] [qaa] For you: { $waiting } waiting on you: { $first }
    }
notifications-digest-clear-subject-results-personal = { $count ->
        [one] [qaa] For you: { $count } new result, nothing waiting on you · { $date }
       *[other] [qaa] For you: { $count } new results, nothing waiting on you · { $date }
    }
notifications-digest-clear-subject-failed-personal = { $count ->
        [one] [qaa] For you: { $count } task failed, nothing waiting on you · { $date }
       *[other] [qaa] For you: { $count } tasks failed, nothing waiting on you · { $date }
    }
notifications-digest-clear-subject-goals-personal = { $count ->
        [one] [qaa] For you: { $count } goal changed, nothing waiting on you · { $date }
       *[other] [qaa] For you: { $count } goals changed, nothing waiting on you · { $date }
    }
notifications-digest-weekly-off-track-subject-personal = { $off ->
        [one] [qaa] For you: { $off } goal off track
       *[other] [qaa] For you: { $off } goals off track
    }
notifications-digest-weekly-off-and-on-subject-personal = { $off ->
        [one] [qaa] For you: { $off } goal is off track, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
       *[other] [qaa] For you: { $off } goals are off track, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
    }
notifications-digest-weekly-at-risk-subject-personal = { $risk ->
        [one] [qaa] For you: { $risk } goal at risk
       *[other] [qaa] For you: { $risk } goals at risk
    }
notifications-digest-weekly-at-risk-and-on-subject-personal = { $risk ->
        [one] [qaa] For you: { $risk } goal is at risk, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
       *[other] [qaa] For you: { $risk } goals are at risk, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
    }
notifications-digest-weekly-on-track-subject-personal = { $count ->
        [one] [qaa] For you: { $count } goal on track
       *[other] [qaa] For you: { $count } goals on track
    }
notifications-digest-weekly-changed-subject-personal = { $count ->
        [one] [qaa] For you: { $count } goal changed
       *[other] [qaa] For you: { $count } goals changed
    }
notifications-digest-quiet-daily = [qaa] Nothing new since yesterday
notifications-digest-quiet-weekly = [qaa] Nothing new since last Monday
notifications-digest-waiting-heading = [qaa] Waiting on you
notifications-digest-updates-heading = [qaa] New for you
notifications-digest-space-heading = [qaa] { $space }
notifications-digest-more-updates = { $count ->
        [one] [qaa] { $count } more in your Inbox
       *[other] [qaa] { $count } more in your Inbox
    }
notifications-digest-waiting-words = { $count ->
        [one] [qaa] waiting on you
       *[other] [qaa] waiting on you
    }
notifications-digest-answer-now = [qaa] Answer now
notifications-digest-count-results = { $count ->
        [one] [qaa] { $count } result to see
       *[other] [qaa] { $count } results to see
    }
notifications-digest-count-failed = { $count ->
        [one] [qaa] { $count } task failed
       *[other] [qaa] { $count } tasks failed
    }
notifications-digest-count-goals = { $count ->
        [one] [qaa] { $count } goal changed
       *[other] [qaa] { $count } goals changed
    }
notifications-digest-clear-results = { $count ->
        [one] [qaa] new result
       *[other] [qaa] new results
    }
notifications-digest-clear-failed = { $count ->
        [one] [qaa] task failed
       *[other] [qaa] tasks failed
    }
notifications-digest-clear-goals = { $count ->
        [one] [qaa] goal changed
       *[other] [qaa] goals changed
    }
notifications-digest-clear-updates = { $count ->
        [one] [qaa] new update
       *[other] [qaa] new updates
    }
notifications-digest-see-them = { $count ->
        [one] [qaa] See it
       *[other] [qaa] See them
    }
notifications-digest-nothing-waiting = [qaa] Nothing is waiting on you.
notifications-digest-result-name = [qaa] { $title }
notifications-digest-result-maker = [qaa] { $agent }
notifications-digest-weekly-range = [qaa] Your goals, { $from } to { $to }
notifications-digest-weekly-day = [qaa] Your goals, { $date }
notifications-digest-off-track = { $count ->
        [one] [qaa] goal off track
       *[other] [qaa] goals off track
    }
notifications-digest-at-risk = { $count ->
        [one] [qaa] goal at risk
       *[other] [qaa] goals at risk
    }
notifications-digest-on-track = { $count ->
        [one] [qaa] goal on track
       *[other] [qaa] goals on track
    }
notifications-digest-changed-goals = { $count ->
        [one] [qaa] goal changed
       *[other] [qaa] goals changed
    }
notifications-digest-see-wrong = [qaa] See what's wrong
notifications-digest-see-goals = [qaa] See your goals
notifications-open-your-inbox = [qaa] Open your Inbox
notifications-digest-daily-morning = [qaa] Every morning at { $time } { $zone }.
notifications-digest-daily-morning-news = [qaa] Every morning at { $time } { $zone }, if something is new.
notifications-digest-daily = [qaa] Every day at { $time } { $zone }.
notifications-digest-daily-news = [qaa] Every day at { $time } { $zone }, if something is new.
notifications-digest-weekly = [qaa] Every Monday at { $time } { $zone }.
notifications-digest-weekly-news = [qaa] Every Monday at { $time } { $zone }, if something is new.
notifications-card-request-subject = [qaa] { $asker } asks: { $words }
notifications-card-approval-subject = [qaa] { $asker } asks you to approve: { $words }
notifications-card-asks = [qaa] { $asker } asks you
notifications-card-asks-approval = [qaa] { $asker } asks you to approve
notifications-card-asks-confirm = [qaa] { $asker } asks you to confirm
notifications-card-place = [qaa] { $space } · { $org }
notifications-card-org = [qaa] { $org }
notifications-card-own = [qaa] Own { $title }?
notifications-card-blocked = [qaa] { $asker } has been blocked since { $since }.
notifications-card-waited = [qaa] { $asker } has waited since { $since }.
notifications-card-passed-by = [qaa] Passed on to you by { $actor }.
notifications-card-your-account = [qaa] Your Lorebay account
notifications-card-new-sign-in = [qaa] New sign-in
notifications-card-sign-in-on = [qaa] New sign-in on { $device }
notifications-card-device = { $system ->
        [android] [qaa] an Android device
        [chromeos] [qaa] a Chromebook
        [ios] [qaa] an iPhone or iPad
        [linux] [qaa] a Linux computer
        [macos] [qaa] a Mac
        [windows] [qaa] a Windows computer
       *[other] [qaa] a device
    }
notifications-card-browser-on-device = [qaa] { $browser } on { $device }
notifications-card-browser = [qaa] { $browser }
notifications-card-on-device = [qaa] On { $device }
notifications-card-time = [qaa] { $time }
notifications-card-not-me = [qaa] Not me
notifications-card-secure = [qaa] Not you? Secure your account.
notifications-card-was-you = [qaa] Was it you? Then you are done.
notifications-card-recorded = [qaa] { $agent } recorded this for you
notifications-card-recorded-several = [qaa] { $agent } recorded these for you
notifications-card-recorded-at = [qaa] { $org } · { $time }
notifications-card-recorded-range = [qaa] { $org } · { $from } to { $to }
notifications-card-recorded-subject = [qaa] { $agent } recorded “{ $answer }” for you
notifications-card-answers = { $count ->
        [one] [qaa] answer
       *[other] [qaa] answers
    }
notifications-card-decisions = { $count ->
        [one] [qaa] decision
       *[other] [qaa] decisions
    }
notifications-card-answers-subject = { $count ->
        [one] [qaa] { $agent } recorded { $count } answer for you
       *[other] [qaa] { $agent } recorded { $count } answers for you
    }
notifications-card-decisions-subject = { $count ->
        [one] [qaa] { $agent } recorded { $count } decision for you
       *[other] [qaa] { $agent } recorded { $count } decisions for you
    }
notifications-card-option = [qaa] { $option }
notifications-card-quoted = [qaa] “{ $words }”
notifications-card-answer = { $operation ->
        [ack_goal] [qaa] Acknowledged
        [offer_goal] [qaa] Offered
        [accept_goal] [qaa] Accepted
        [answer_goal] [qaa] Answered
        [answer_request] [qaa] Answered
        [decline_request] [qaa] Declined
        [dismiss_question] [qaa] Dismissed
        [approve_request] [qaa] Approved
        [approve_knowledge] [qaa] Approved
        [decline_knowledge] [qaa] Declined
        [accept_task] [qaa] Accepted
        [decline_task] [qaa] Declined
        [return_task] [qaa] Returned
        [approve_goal] [qaa] Approved
        [decline_goal] [qaa] Declined
        [confirm_goal] [qaa] Confirmed
        [not_yet_goal] [qaa] Not yet
        [up_to_date_knowledge] [qaa] Marked up to date
       *[other] [qaa] Decided
    }
notifications-card-taken-back = [qaa] { $text } · taken back
notifications-card-answer-on = [qaa] Your answer on { $target }
notifications-card-decision-on = [qaa] Your decision on { $target }
notifications-card-about = [qaa] { $target }
notifications-card-you = [qaa] You
notifications-card-you-in = [qaa] You, in { $tool }
notifications-card-undo = [qaa] Not you? Undo it in Lorebay.
notifications-card-offered = [qaa] You offered { $name } a goal
notifications-card-offered-subject = [qaa] You offered { $name } the goal “{ $goal }”
notifications-card-goal = [qaa] { $title }
notifications-card-offer-note = [qaa] { $name } is being asked, and you lead it for now.
notifications-card-your-agent = [qaa] Your agent in { $org }
notifications-card-new-tool = [qaa] { $agent } signed in from a new tool
notifications-card-tool = [qaa] It is { $tool }.
notifications-card-tool-said = [qaa] It says it is { $tool }.
notifications-card-tool-unconfirmed = [qaa] We can’t confirm that.
notifications-card-disconnect = [qaa] Disconnect { $agent }
notifications-card-expected = [qaa] Did you expect this? Then you are done.
notifications-card-checks-figure = [qaa] { $passed } of { $total }
notifications-card-checks = { $total ->
        [one] [qaa] check
       *[other] [qaa] checks
    }
notifications-account-new-sign-in = [qaa] New sign-in to your Lorebay account
notifications-account-at = [qaa] { $time }.
notifications-account-from-browser = [qaa] { $time } from { $browser }.
notifications-account-from-browser-on-system = [qaa] { $time } from { $browser } on { $system }.
notifications-account-on-system = [qaa] { $time } on { $system }.
notifications-account-security-page = [qaa] Sign-in & security
notifications-account-forgot-password = [qaa] Forgot password
notifications-confirm-link-subject = [qaa] Confirm joining { $org } on Lorebay
notifications-confirm-link-asked = [qaa] Someone signed in to Lorebay with another address asked to join { $org } using this address.
notifications-confirm-link-once = [qaa] This link works once, until { $until }, for the account that asked for it.
notifications-confirm-link-sign-in = [qaa] Sign in to Lorebay first.
notifications-confirm-link-join = [qaa] Join { $org }

notifications-relayed-decision = [qaa]
    { $agent } recorded your { $operation ->
        [ack_goal] acknowledgment
        [offer_goal] offer
        [accept_goal] acceptance
        [answer_goal] answer
        [answer_request] answer
        [decline_request] decline
        [dismiss_question] dismissal
        [approve_request] approval
        [approve_knowledge] approval
        [decline_knowledge] decline
        [accept_task] acceptance
        [decline_task] decline
        [return_task] return
        [approve_goal] approval
        [decline_goal] decline
        [confirm_goal] confirmation
        [not_yet_goal] Not yet
        [up_to_date_knowledge] mark
       *[other] decision
    }: { $words }{ $voided ->
        [true] { " " }(taken back)
       *[false] { "" }
    }

notifications-request-passed-goal-owner = [qaa] It was waiting on { $from }: the goal changed owners.
notifications-always-operator-message = [qaa] Lorebay always sends messages from the server's operator.
notifications-why-operator-message = [qaa] You're receiving this email because you have an account with a verified address on this server.
notifications-org-deleted-operator = [qaa] { $org } was deleted by the server's operator


notifications-account-content-erased = [qaa] The server's operator erased text that you wrote or that belonged to a space you own. Reason: { $reason }
notifications-always-operator-erasure = [qaa] Lorebay always sends notices about text erased by the server's operator.
notifications-why-operator-erasure = [qaa] You receive this because you wrote the text or own the space it belonged to.
