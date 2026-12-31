# The mail lorebay-notifications words.
notifications-recorded-answer = [qaa] Answered

# The IDs tests read in the fixture language.
notifications-kind-security = [qaa] Security
notifications-why-waiting = [qaa] You're receiving this email because of your Waiting on you setting.
notifications-unsubscribe-waiting = [qaa] Unsubscribe from Waiting on you email
notifications-manage = [qaa] Manage email notifications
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

notifications-relay-entry-decision = [qaa]
    Your { $operation ->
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
    } was recorded{ $voided ->
        [true] { " " }(taken back)
       *[false] { "" }
    }.

notifications-request-passed-goal-owner = [qaa] It was waiting on { $from }, who no longer owns the goal.
notifications-always-operator-message = [qaa] Lorebay always sends messages from the server's operator.
notifications-why-operator-message = [qaa] You're receiving this email because you have an account with a verified address on this server.
notifications-org-deleted-operator = [qaa] { $org } was deleted by the server's operator


notifications-account-content-erased = [qaa] The server's operator erased text that you wrote or that belonged to a space you own. Reason: { $reason }
notifications-always-operator-erasure = [qaa] Lorebay always sends notices about text erased by the server's operator.
notifications-why-operator-erasure = [qaa] You receive this because you wrote the text or own the space it belonged to.
