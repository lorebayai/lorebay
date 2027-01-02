# The mail lorebay-notifications words.

# The removal email's line about the tasks the removal canceled.
# $tasks holds their keys, such as "T-38 and T-52".
notifications-removed-tasks-canceled = { $count ->
        [one] Your agent's task { $tasks } was canceled.
       *[other] Your agents' tasks { $tasks } were canceled.
    }
notifications-task-in-space = { $task } in { $space }

# Inbox update kinds.
notifications-kind-answer = Reply
notifications-kind-comment = Comment
notifications-kind-goal = Goal
notifications-kind-knowledge = Knowledge
notifications-kind-org = Org
notifications-kind-relayed = In your name
notifications-kind-result = Result
notifications-kind-security = Security
notifications-kind-space = Space
notifications-kind-task = Task

# Footers.
notifications-always-access = Lorebay always sends emails about changes to your access. You can't turn them off.
notifications-always-answers = Lorebay always sends answers to your requests.
notifications-always-confirm-links = Lorebay always sends confirm links.
notifications-always-exports = Lorebay always sends emails about your exports. You can't turn them off.
notifications-always-security = Lorebay always sends security emails. You can't turn them off.
# The settings page's entries for mail a person can't turn off.
notifications-listed-access = changes to your access
notifications-listed-answers = answers to your requests
notifications-listed-exports = your exports
notifications-why-account = You're receiving this email because it's about your Lorebay account.
notifications-why-address = You're receiving this email because this address was entered on Lorebay.
notifications-why-waiting = Sent because this is waiting on you.
notifications-unsubscribe = Unsubscribe
notifications-manage = Email settings
# The footer of the emails about what an agent did in the reader's name or with their account.
notifications-always-safety = We always send this, for your safety.

# The parts of an email built around one large line.
notifications-card-request-subject = { $asker } asks: { $words }
notifications-card-approval-subject = { $asker } asks you to approve: { $words }
notifications-card-asks = { $asker } asks you
notifications-card-asks-approval = { $asker } asks you to approve
notifications-card-asks-confirm = { $asker } asks you to confirm
notifications-card-place = { $space } · { $org }
notifications-card-org = { $org }
notifications-card-own = Own { $title }?
notifications-card-blocked = { $asker } has been blocked since { $since }.
notifications-card-waited = { $asker } has waited since { $since }.
notifications-card-passed-by = Passed on to you by { $actor }.
notifications-card-your-account = Your Lorebay account
notifications-card-new-sign-in = New sign-in
notifications-card-sign-in-on = New sign-in on { $device }
notifications-card-device = { $system ->
        [android] an Android device
        [chromeos] a Chromebook
        [ios] an iPhone or iPad
        [linux] a Linux computer
        [macos] a Mac
        [windows] a Windows computer
       *[other] a device
    }
notifications-card-browser-on-device = { $browser } on { $device }
notifications-card-browser = { $browser }
notifications-card-on-device = On { $device }
notifications-card-time = { $time }
notifications-card-not-me = Not me
notifications-card-secure = Not you? Secure your account.
notifications-card-was-you = Was it you? Then you are done.
notifications-card-recorded = { $agent } recorded this for you
notifications-card-recorded-several = { $agent } recorded these for you
notifications-card-recorded-at = { $org } · { $time }
notifications-card-recorded-range = { $org } · { $from } to { $to }
notifications-card-recorded-subject = { $agent } recorded “{ $answer }” for you
notifications-card-answers = { $count ->
        [one] answer
       *[other] answers
    }
notifications-card-decisions = { $count ->
        [one] decision
       *[other] decisions
    }
notifications-card-answers-subject = { $count ->
        [one] { $agent } recorded { $count } answer for you
       *[other] { $agent } recorded { $count } answers for you
    }
notifications-card-decisions-subject = { $count ->
        [one] { $agent } recorded { $count } decision for you
       *[other] { $agent } recorded { $count } decisions for you
    }
notifications-card-option = { $option }
notifications-card-quoted = “{ $words }”
notifications-card-answer = { $operation ->
        [ack_goal] Acknowledged
        [offer_goal] Offered
        [accept_goal] Accepted
        [answer_goal] Answered
        [answer_request] Answered
        [decline_request] Declined
        [dismiss_question] Dismissed
        [approve_request] Approved
        [approve_knowledge] Approved
        [decline_knowledge] Declined
        [accept_task] Accepted
        [decline_task] Declined
        [return_task] Returned
        [approve_goal] Approved
        [decline_goal] Declined
        [confirm_goal] Confirmed
        [not_yet_goal] Not yet
        [up_to_date_knowledge] Marked up to date
       *[other] Decided
    }
notifications-card-taken-back = { $text } · taken back
notifications-card-answer-on = Your answer on { $target }
notifications-card-decision-on = Your decision on { $target }
notifications-card-about = { $target }
notifications-card-you = You
notifications-card-you-in = You, in { $tool }
notifications-card-undo = Not you? Undo it in Lorebay.
notifications-card-offered = You offered { $name } a goal
notifications-card-offered-subject = You offered { $name } the goal “{ $goal }”
notifications-card-goal = { $title }
notifications-card-offer-note = { $name } is being asked, and you lead it for now.
notifications-card-your-agent = Your agent in { $org }
notifications-card-new-tool = { $agent } signed in from a new tool
notifications-card-tool = It is { $tool }.
notifications-card-tool-said = It says it is { $tool }.
notifications-card-tool-unconfirmed = We can’t confirm that.
notifications-card-disconnect = Disconnect { $agent }
notifications-card-expected = Did you expect this? Then you are done.
notifications-card-checks-figure = { $passed } of { $total }
notifications-card-checks = { $total ->
        [one] check
       *[other] checks
    }

# Account security notices.
notifications-account-email-changed = Your Lorebay email address changed
notifications-account-exported = The server's operator exported a copy of your account. Reason: { $reason }
notifications-account-new-sign-in = New sign-in to your Lorebay account
notifications-account-passkey-added = A passkey was added to your Lorebay account
notifications-account-passkey-removed = A passkey was removed from your Lorebay account
notifications-account-password-changed = Your Lorebay password changed
notifications-account-sign-in-linked = A way to sign in was linked to your Lorebay account
notifications-account-sign-in-unlinked = A way to sign in was unlinked from your Lorebay account
notifications-account-at = { $time }.
notifications-account-from-browser = { $time } from { $browser }.
notifications-account-from-browser-on-system = { $time } from { $browser } on { $system }.
notifications-account-on-system = { $time } on { $system }.
notifications-account-provider = The sign-in provider was { $provider }.
notifications-account-recovery = Every other browser was signed out, and your CLI sign-ins and personal tokens ended.
notifications-account-recovery-webhooks = Every other browser was signed out, your CLI sign-ins and personal tokens ended, and your webhooks were paused.
notifications-account-review = If this wasn't you, review your sign-in and security settings now.
notifications-account-reset = If this wasn't you, reset your password from Forgot password; that signs out every other browser.
notifications-account-ask-admin = If this wasn't you, ask a Server admin for a new setup link.
notifications-account-security-page = Sign-in & security
notifications-account-forgot-password = Forgot password

# The confirm link sent to the address a setup link names.
notifications-confirm-link-subject = Confirm joining { $org } on Lorebay
notifications-confirm-link-asked = Someone signed in to Lorebay with another address asked to join { $org } using this address.
notifications-confirm-link-once = This link works once, until { $until }, for the account that asked for it.
notifications-confirm-link-sign-in = Sign in to Lorebay first.
notifications-confirm-link-join = Join { $org }

# Notices. A name, and a phrase standing in for one that can't be read, is a value.
notifications-someone = someone
notifications-someone-first = Someone
notifications-former-member = A former member
notifications-space-gone = a space you were in
notifications-org-gone = an org you were in
notifications-your-agent = your agent
notifications-your-agent-first = Your agent
notifications-your-organization = your organization
notifications-your-organization-first = Your organization
notifications-your-tool = your tool
# An agent named with its person, for a reader who is someone else.
notifications-agent-of = { $person }'s { $agent }
notifications-agent-of-unnamed = { $person }'s agent
# A person's own org.
notifications-personal-org = { $person }'s org

# Notices' buttons and the sentences beside them.
notifications-open = Open { $name }
notifications-open-in-lorebay = Open { $name } in Lorebay.
notifications-open-lorebay = Open Lorebay.
notifications-open-home = Open Home
notifications-open-inbox = Open Inbox
notifications-open-knowledge = Open Knowledge
notifications-open-agents = Open Agents
notifications-open-tokens = Open Tokens

# Agent notices. A "detail" line is the mail's, under a subject that already says the rest.
notifications-new-sign-in-subject = New sign-in for { $agent }
notifications-new-sign-in-line = New sign-in for { $agent }: { $tool } in { $namespace } at { $time }.
notifications-new-sign-in-line-unverified = New sign-in for { $agent }: { $tool } unverified in { $namespace } at { $time }.
notifications-new-sign-in-sentence = Was this you? If not, disconnect it.
notifications-disconnect-it = Disconnect it
notifications-sign-in-unused-subject = Your sign-in is unused
notifications-sign-in-unused-subject-agents = { $agents }'s sign-in is unused
notifications-sign-in-unused-line = Your sign-in from { $tool } in { $namespace } is unused. It disconnects { $date } unless it makes a call first.
notifications-sign-in-unused-line-agents = { $agents }'s sign-in from { $tool } in { $namespace } is unused. It disconnects { $date } unless it makes a call first.
notifications-sign-in-unused-detail = From { $tool } in { $namespace }. It disconnects { $date } unless it makes a call first.
notifications-sign-in-unused-sentence = Open Agents in Lorebay to check or disconnect it.
notifications-cut-off-subject = Lorebay disconnected { $tool }
notifications-cut-off-subject-agents = Lorebay disconnected { $tool } for { $agents }
notifications-cut-off-line = Lorebay disconnected { $tool } in { $namespace } at { $time }: its credentials were used again after being replaced.
notifications-cut-off-line-agents = Lorebay disconnected { $tool } for { $agents } in { $namespace } at { $time }: its credentials were used again after being replaced.
notifications-cut-off-detail = In { $namespace } at { $time }: its credentials were used again after being replaced.
notifications-cut-off-sentence = If you still use { $tool }, reconnect it.
notifications-review-sign-ins = Review sign-ins
notifications-disconnected = { $actor } disconnected your agent from { $namespace }
notifications-disconnected-named = { $actor } disconnected your agent { $agent } from { $namespace }
notifications-disconnected-space-archived = { $actor } disconnected your agent from { $namespace } · { $space } was archived
notifications-disconnected-named-space-archived = { $actor } disconnected your agent { $agent } from { $namespace } · { $space } was archived
notifications-disconnected-server-limit = { $actor } disconnected your agent from { $namespace } · a server limit refuses it
notifications-disconnected-named-server-limit = { $actor } disconnected your agent { $agent } from { $namespace } · a server limit refuses it
notifications-agent-declined = { $actor } declined { $agent } in { $space }, so { $agent } can't work there.
notifications-agent-removed = { $actor } removed { $agent } from { $space }, so { $agent } can't work there.
notifications-agent-ok-given = { $actor } gave { $agent }'s OK, so { $agent } can work in { $space }.

# Space notices.
notifications-space-added = You were added to { $spaces }
notifications-space-added-by = You were added to { $spaces } by { $actor }
notifications-space-archived = { $actor } archived { $space }
notifications-space-archived-at = The archive took effect at { $time }.
notifications-space-former-owner-returned-subject = { $person } is back
notifications-space-former-owner-returned-line = They owned { $space } before they left.
notifications-open-members = Open Members
notifications-space-removed = You were removed from { $space }
notifications-space-removed-by = You were removed from { $space } by { $actor }
notifications-space-viewer = You were made a Viewer of { $space }
notifications-space-viewer-by = You were made a Viewer of { $space } by { $actor }
notifications-space-owner = You were made an Owner of { $space }
notifications-space-owner-by = You were made an Owner of { $space } by { $actor }
notifications-space-joined-by-reach = { $actor } joined { $space } as an Owner through reach into every space
notifications-goal-passed-left = { $person } left { $space }: { $goal } passed to you
notifications-goal-passed-org-left = { $person } left { $org }: { $goal } in { $space } passed to you
notifications-goal-passed-org-removed = { $person } was removed from { $org }: { $goal } in { $space } passed to you
notifications-goal-passed-viewer = { $person } became a Viewer of { $space }: { $goal } passed to you
notifications-requests-passed-org-left = { $count ->
        [one] { $person } left { $org }: { $count } request in { $space } passed to you
       *[other] { $person } left { $org }: { $count } requests in { $space } passed to you
    }
notifications-requests-passed-org-removed = { $count ->
        [one] { $person } was removed from { $org }: { $count } request in { $space } passed to you
       *[other] { $person } was removed from { $org }: { $count } requests in { $space } passed to you
    }

# Goal notices. $goal is "G-1 Launch plan", or "G-1" when the title cannot be read.
notifications-goal-health-at-risk = At risk
notifications-goal-health-off-track = Off track
notifications-goal-health-changed = { $goal } is { $health } · { $space }
notifications-goal-health-failed = { $goal } is { $health } · { $checks } failed · { $space }
notifications-goal-health-cleared = { $goal } is no longer { $health } · { $space }
notifications-goal-offer-declined = { $actor } declined { $goal } · { $space }
notifications-goal-ready-to-confirm = { $goal }: { $summary } · { $space }
# A removal that canceled tasks names them, or counts them where the reader can't open them.
notifications-space-removed-canceled = { $count ->
        [one] You were removed from { $space } · your agent's { $tasks } canceled
       *[other] You were removed from { $space } · your agents' { $tasks } canceled
    }
notifications-space-removed-canceled-untitled = { $count ->
        [one] You were removed from { $space } · your agent's task canceled
       *[other] You were removed from { $space } · { $count } of your agents' tasks canceled
    }
notifications-space-removed-by-canceled = { $count ->
        [one] You were removed from { $space } by { $actor } · your agent's { $tasks } canceled
       *[other] You were removed from { $space } by { $actor } · your agents' { $tasks } canceled
    }
notifications-space-removed-by-canceled-untitled = { $count ->
        [one] You were removed from { $space } by { $actor } · your agent's task canceled
       *[other] You were removed from { $space } by { $actor } · { $count } of your agents' tasks canceled
    }

# Organization notices.
notifications-org-added = You were added to { $org }
notifications-org-added-by = You were added to { $org } by { $actor }
notifications-org-rejoined-private-spaces = Owned a private space before? Its Owner can add you back.
notifications-org-deleted = { $org } was deleted by { $actor }
notifications-org-deleted-operator = { $org } was deleted by the server's operator
notifications-org-left = You left { $org }
notifications-org-removed = You were removed from { $org } by { $actor }
# A removal that canceled tasks names them, or counts them where the reader can't open them.
notifications-org-left-canceled = { $count ->
        [one] You left { $org } · your agent's { $tasks } canceled
       *[other] You left { $org } · your agents' { $tasks } canceled
    }
notifications-org-left-canceled-untitled = { $count ->
        [one] You left { $org } · your agent's task canceled
       *[other] You left { $org } · { $count } of your agents' tasks canceled
    }
notifications-org-removed-canceled = { $count ->
        [one] You were removed from { $org } by { $actor } · your agent's { $tasks } canceled
       *[other] You were removed from { $org } by { $actor } · your agents' { $tasks } canceled
    }
notifications-org-removed-canceled-untitled = { $count ->
        [one] You were removed from { $org } by { $actor } · your agent's task canceled
       *[other] You were removed from { $org } by { $actor } · { $count } of your agents' tasks canceled
    }

# Task notices. $task is its key, or its title in a digest.
notifications-task-delivered = { $form ->
        [activity] { $agent } delivered a result · { $space }
       *[sentence] { $agent } delivered a result on { $task } · { $space }
    }
notifications-task-taken-over = { $form ->
        [activity] { $agent } took over a task · { $space }
       *[sentence] { $agent } took over { $task } · { $space }
    }
notifications-task-failed = { $form ->
        [activity] { $agent }’s task failed · { $space }
       *[sentence] { $agent }'s { $task } failed · { $space }
    }
notifications-task-canceled = { $form ->
        [activity] { $actor } canceled { $agent }’s task · { $space }
       *[sentence] { $actor } canceled { $agent }'s { $task } · { $space }
    }
notifications-link-cant-open = { $actor } can't open { $agent }'s link { $link } · { $space }
notifications-result-accepted = { $form ->
        [activity] { $decider } accepted { $agent }'s result v{ $version } · { $space }
       *[sentence] { $decider } accepted { $agent }'s result v{ $version } on { $task } · { $space }
    }
notifications-result-accepted-own = { $form ->
        [activity] { $decider } accepted { $agent }'s result v{ $version } · { $decider }'s own agent's work · { $space }
       *[sentence] { $decider } accepted { $agent }'s result v{ $version } on { $task } · { $decider }'s own agent's work · { $space }
    }
notifications-result-changes-requested = { $form ->
        [activity] { $decider } requested changes on { $agent }'s result v{ $version } · { $space }
       *[sentence] { $decider } requested changes on { $agent }'s result v{ $version } on { $task } · { $space }
    }
notifications-result-declined = { $form ->
        [activity] { $decider } declined { $agent }'s result v{ $version } · { $space }
       *[sentence] { $decider } declined { $agent }'s result v{ $version } on { $task } · { $space }
    }

# Knowledge notices, to a proposal's proposer.
notifications-change-taken-back = Approval of { $title } taken back by { $actor } (Not me) · { $space }
notifications-proposal-erased = A notice about a proposed change was erased · { $space }
notifications-change-approved = { $actor } approved your change to { $title } · { $space }
notifications-change-approved-agent = { $actor } approved { $agent }'s change to { $title } · { $space }
notifications-change-declined = { $actor } declined your change to { $title } · { $space }
notifications-change-declined-why = { $actor } declined your change to { $title }: "{ $why }" · { $space }
notifications-change-declined-agent = { $actor } declined { $agent }'s change to { $title } · { $space }
notifications-change-declined-agent-why = { $actor } declined { $agent }'s change to { $title }: "{ $why }" · { $space }
notifications-change-ended = Your change to { $title } ended when { $actor } removed the entry · { $space }
notifications-change-ended-agent = { $actor } removed { $title }, ending { $agent }'s change · { $space }
notifications-proposal-outdated = Your proposal on { $title } needs redoing: another version landed first · { $space }
notifications-proposal-outdated-agent = { $agent }'s proposal on { $title } needs redoing: another version landed first · { $space }
notifications-proposal-outdated-unnamed-agent = Your agent's proposal on { $title } needs redoing: another version landed first · { $space }

# Token notices. $name, in a token's stop, is an organization or a space.
notifications-token-stopped = Your token { $token } stopped.
notifications-token-stopped-unnamed = Your token stopped.
notifications-token-stopped-left = Your token { $token } stopped: you left { $name }
notifications-token-stopped-unnamed-left = Your token stopped: you left { $name }
notifications-token-stopped-space-deleted = Your token { $token } stopped: { $space } was deleted
notifications-token-stopped-unnamed-space-deleted = Your token stopped: { $space } was deleted
notifications-token-stopped-server-rule = Your token { $token } stopped: a server rule stopped it
notifications-token-stopped-unnamed-server-rule = Your token stopped: a server rule stopped it

# Export notices.
notifications-export-ready = Your export of { $name } is ready
notifications-export-kept = Lorebay keeps it until { $until }.
notifications-export-download = Download the export

# Comment mentions. $record is an entry's or a file's key.
notifications-comment-mentioned = { $actor } mentioned you in a comment on { $record } · { $space }
notifications-comment-mentioned-result = { $actor } mentioned you in a comment on { $task }'s result · { $space }
notifications-comment-mentioned-change = { $actor } mentioned you in a comment on a change to { $entry } ({ $request }) · { $space }
notifications-comment-erased = A comment that mentioned you on { $record } was erased · { $space }
notifications-comment-erased-result = A comment that mentioned you on { $task }'s result was erased · { $space }
notifications-comment-erased-change = A comment that mentioned you on a change to { $entry } ({ $request }) was erased · { $space }
notifications-comment-removed = Removed
notifications-comment-removed-on = Removed · { $date }
notifications-comment-removed-by = Removed by { $name } · { $date }
notifications-comment-quote = “{ $quote }”

# Request and reminder mail. $title names what a request is on, and $place its space or org.
notifications-a-space = a space
notifications-your-org = your org
notifications-request-question-place = { $asker } asks you: "{ $words }" · { $place }
notifications-request-question-target = { $asker } asks you: "{ $words }" · { $title } · { $place }
notifications-request-approval-place = { $asker } asks you to approve: { $words } · { $place }
notifications-request-approval-target = { $asker } asks you to approve: { $words } · { $title } · { $place }
notifications-request-unblock-place = { $asker } asks you to unblock { $place }: "{ $words }"
notifications-request-unblock-target-place = { $asker } asks you to unblock { $title }: "{ $words }" · { $place }
notifications-request-ownership-place = { $asker } offered you ownership of a goal · { $place }
notifications-request-ownership-target-place = { $asker } offered you ownership of { $title } · { $place }
notifications-request-ownership-words = { $words }
# $kind is the request's kind, which picks the sentence.
notifications-request-handed-off-place = { $kind ->
        [achievement] { $actor } handed you { $asker }'s achievement on { $place }
        [approval] { $actor } handed you { $asker }'s approval on { $place }
        [blocked_goal] { $actor } handed you { $asker }'s blocked goal on { $place }
        [ownership] { $actor } handed you { $asker }'s ownership on { $place }
        [proposal] { $actor } handed you { $asker }'s proposal on { $place }
        [question] { $actor } handed you { $asker }'s question on { $place }
        [result] { $actor } handed you { $asker }'s result on { $place }
       *[other] { $actor } handed you { $asker }'s request on { $place }
    }
notifications-request-handed-off-target = { $kind ->
        [achievement] { $actor } handed you { $asker }'s achievement on { $title } · { $place }
        [approval] { $actor } handed you { $asker }'s approval on { $title } · { $place }
        [blocked_goal] { $actor } handed you { $asker }'s blocked goal on { $title } · { $place }
        [ownership] { $actor } handed you { $asker }'s ownership on { $title } · { $place }
        [proposal] { $actor } handed you { $asker }'s proposal on { $title } · { $place }
        [question] { $actor } handed you { $asker }'s question on { $title } · { $place }
        [result] { $actor } handed you { $asker }'s result on { $title } · { $place }
       *[other] { $actor } handed you { $asker }'s request on { $title } · { $place }
    }
notifications-request-reassigned-place = { $kind ->
        [achievement] { $actor } reassigned you { $asker }'s achievement on { $place }
        [approval] { $actor } reassigned you { $asker }'s approval on { $place }
        [blocked_goal] { $actor } reassigned you { $asker }'s blocked goal on { $place }
        [ownership] { $actor } reassigned you { $asker }'s ownership on { $place }
        [proposal] { $actor } reassigned you { $asker }'s proposal on { $place }
        [question] { $actor } reassigned you { $asker }'s question on { $place }
        [result] { $actor } reassigned you { $asker }'s result on { $place }
       *[other] { $actor } reassigned you { $asker }'s request on { $place }
    }
notifications-request-reassigned-target = { $kind ->
        [achievement] { $actor } reassigned you { $asker }'s achievement on { $title } · { $place }
        [approval] { $actor } reassigned you { $asker }'s approval on { $title } · { $place }
        [blocked_goal] { $actor } reassigned you { $asker }'s blocked goal on { $title } · { $place }
        [ownership] { $actor } reassigned you { $asker }'s ownership on { $title } · { $place }
        [proposal] { $actor } reassigned you { $asker }'s proposal on { $title } · { $place }
        [question] { $actor } reassigned you { $asker }'s question on { $title } · { $place }
        [result] { $actor } reassigned you { $asker }'s result on { $title } · { $place }
       *[other] { $actor } reassigned you { $asker }'s request on { $title } · { $place }
    }
notifications-request-passed-on-place = { $kind ->
        [achievement] { $asker }'s achievement on { $place } passed to you from { $from }
        [approval] { $asker }'s approval on { $place } passed to you from { $from }
        [blocked_goal] { $asker }'s blocked goal on { $place } passed to you from { $from }
        [ownership] { $asker }'s ownership on { $place } passed to you from { $from }
        [proposal] { $asker }'s proposal on { $place } passed to you from { $from }
        [question] { $asker }'s question on { $place } passed to you from { $from }
        [result] { $asker }'s result on { $place } passed to you from { $from }
       *[other] { $asker }'s request on { $place } passed to you from { $from }
    }
notifications-request-passed-on-target = { $kind ->
        [achievement] { $asker }'s achievement on { $title } passed to you from { $from } · { $place }
        [approval] { $asker }'s approval on { $title } passed to you from { $from } · { $place }
        [blocked_goal] { $asker }'s blocked goal on { $title } passed to you from { $from } · { $place }
        [ownership] { $asker }'s ownership on { $title } passed to you from { $from } · { $place }
        [proposal] { $asker }'s proposal on { $title } passed to you from { $from } · { $place }
        [question] { $asker }'s question on { $title } passed to you from { $from } · { $place }
        [result] { $asker }'s result on { $title } passed to you from { $from } · { $place }
       *[other] { $asker }'s request on { $title } passed to you from { $from } · { $place }
    }
notifications-request-reminder-place = { $kind ->
        [achievement] Still waiting on you since { $since }: { $asker } asks to confirm on { $place }
        [approval] Still waiting on you since { $since }: { $asker }'s approval on { $place }
        [blocked_goal] Still waiting on you since { $since }: { $asker }'s blocked goal on { $place }
        [ownership] Still waiting on you since { $since }: { $asker } offered you ownership on { $place }
        [proposal] Still waiting on you since { $since }: { $asker }'s proposal on { $place }
        [question] Still waiting on you since { $since }: { $asker }'s question on { $place }
        [result] Still waiting on you since { $since }: { $asker }'s result on { $place }
       *[other] Still waiting on you since { $since }: { $asker }'s request on { $place }
    }
notifications-request-reminder-target = { $kind ->
        [achievement] Still waiting on you since { $since }: { $asker } asks to confirm on { $title } · { $place }
        [approval] Still waiting on you since { $since }: { $asker }'s approval on { $title } · { $place }
        [blocked_goal] Still waiting on you since { $since }: { $asker }'s blocked goal on { $title } · { $place }
        [ownership] Still waiting on you since { $since }: { $asker } offered you ownership of { $title } · { $place }
        [proposal] Still waiting on you since { $since }: { $asker }'s proposal on { $title } · { $place }
        [question] Still waiting on you since { $since }: { $asker }'s question on { $title } · { $place }
        [result] Still waiting on you since { $since }: { $asker }'s result on { $title } · { $place }
       *[other] Still waiting on you since { $since }: { $asker }'s request on { $title } · { $place }
    }
notifications-request-header = { $provenance } · { $place }
notifications-request-a-task = a task
notifications-request-a-goal = a goal
notifications-request-a-knowledge-change = a change to Knowledge
notifications-request-blank = A change to Knowledge
notifications-request-header-target = { $provenance } · { $place } · { $title }
notifications-request-header-keyed = { $provenance } · { $place } · { $key } { $title }
notifications-request-words = “{ $words }”
notifications-request-unquoted = { $words }
# The words of an Achievement request are its goal's checks, which the asker didn't write.
notifications-request-confirm-words = { $asker } asks to confirm: "{ $checks }"
notifications-request-options = Options: { $options }, or an answer in your own words.
notifications-offer-options = You can respond with one of these options: { $options }.
# Joins one more option to those before it.
notifications-request-option-next = { $list } · { $next }
notifications-request-blocking = Blocking since { $since }
notifications-request-passed-left = It was waiting on { $from }, who is no longer in { $place }.
notifications-request-passed-role = It was waiting on { $from }, whose role in { $place } no longer allows it.
notifications-request-answer = Answer in Lorebay
notifications-request-open = Open in Lorebay

# Replies to a person's questions and approvals.
notifications-answer-heading = { $kind ->
        [answered] { $decider } answered your question
        [dismissed] { $decider } dismissed your question
        [approved] { $decider } approved your request
       *[declined] { $decider } declined your request
    }
notifications-answer-heading-target = { $kind ->
        [answered] { $decider } answered your question on { $target }
        [dismissed] { $decider } dismissed your question on { $target }
        [approved] { $decider } approved your request on { $target }
       *[declined] { $decider } declined your request on { $target }
    }
notifications-answer-heading-words = { $kind ->
        [answered] { $decider } answered your question: "{ $words }"
        [dismissed] { $decider } dismissed your question: "{ $words }"
        [approved] { $decider } approved your request
       *[declined] { $decider } declined your request: "{ $words }"
    }
notifications-answer-heading-target-words = { $kind ->
        [answered] { $decider } answered your question on { $target }: "{ $words }"
        [dismissed] { $decider } dismissed your question on { $target }: "{ $words }"
        [approved] { $decider } approved your request on { $target }
       *[declined] { $decider } declined your request on { $target }: "{ $words }"
    }
notifications-answer-subject = { $kind ->
        [answered] { $decider } answered your question · { $place }
        [dismissed] { $decider } dismissed your question · { $place }
        [approved] { $decider } approved your request · { $place }
       *[declined] { $decider } declined your request · { $place }
    }
notifications-answer-subject-target = { $kind ->
        [answered] { $decider } answered your question on { $target } · { $place }
        [dismissed] { $decider } dismissed your question on { $target } · { $place }
        [approved] { $decider } approved your request on { $target } · { $place }
       *[declined] { $decider } declined your request on { $target } · { $place }
    }
notifications-answer-subject-words = { $kind ->
        [answered] { $decider } answered your question: "{ $words }" · { $place }
        [dismissed] { $decider } dismissed your question: "{ $words }" · { $place }
        [approved] { $decider } approved your request · { $place }
       *[declined] { $decider } declined your request: "{ $words }" · { $place }
    }
notifications-answer-subject-target-words = { $kind ->
        [answered] { $decider } answered your question on { $target }: "{ $words }" · { $place }
        [dismissed] { $decider } dismissed your question on { $target }: "{ $words }" · { $place }
        [approved] { $decider } approved your request on { $target } · { $place }
       *[declined] { $decider } declined your request on { $target }: "{ $words }" · { $place }
    }
notifications-answer-context = This request is in { $place }.
notifications-answer-context-target = This request is on { $title } in { $place }.
notifications-answer-context-keyed = This request is on { $key } { $title } in { $place }.
notifications-answer-not-sent = Your answer to { $request } wasn't sent: { $reason ->
        [withdrawn] the request was withdrawn
        [task_ended] its task was canceled or deleted
        [space_archived] the space was archived
        [removed] you were removed from the space
       *[no_longer_allowed] you can no longer answer in the space
    }.

# Requests waiting on the reader, gathered in one mail or counted on one.
notifications-batched-subject = More from { $agent } are waiting
notifications-batched-line = They're in { $namespace }.
notifications-open-waiting = Open Waiting on you
notifications-open-waiting-sentence = Open Waiting on you to answer them.
notifications-identical-requests = { $count ->
        [one] { $count } identical request is waiting on you.
       *[other] { $count } identical requests are waiting on you.
    }

# The relay copy of decisions an agent recorded in the reader's name.
# Joins two agents, or the first with a count of the rest.
notifications-relay-two = { $first } and { $second }
notifications-relay-others = { $count ->
        [one] { $first } and 1 other
       *[other] { $first } and { $count } others
    }

# Summary email. $org and $namespace name an org, and $date is the day it covers up to.
notifications-digest-for-you = For you
notifications-digest-nothing = { $org }: nothing new · { $date }
notifications-digest-updates = { $count ->
        [one] { $org }: { $count } update · { $date }
       *[other] { $org }: { $count } updates · { $date }
    }
notifications-digest-waiting = { $org }: { $waiting } waiting on you · { $date }
notifications-digest-waiting-first = { $waiting ->
        [one] { $org }: { $waiting } waiting on you: { $first }
       *[other] { $org }: { $waiting } waiting on you: { $first }
    }
notifications-digest-clear-subject-results = { $count ->
        [one] { $org }: { $count } new result, nothing waiting on you · { $date }
       *[other] { $org }: { $count } new results, nothing waiting on you · { $date }
    }
notifications-digest-clear-subject-failed = { $count ->
        [one] { $org }: { $count } task failed, nothing waiting on you · { $date }
       *[other] { $org }: { $count } tasks failed, nothing waiting on you · { $date }
    }
notifications-digest-clear-subject-goals = { $count ->
        [one] { $org }: { $count } goal changed, nothing waiting on you · { $date }
       *[other] { $org }: { $count } goals changed, nothing waiting on you · { $date }
    }
notifications-digest-weekly-off-track-subject = { $off ->
        [one] { $org }: { $off } goal off track
       *[other] { $org }: { $off } goals off track
    }
notifications-digest-weekly-off-and-on-subject = { $off ->
        [one] { $org }: { $off } goal is off track, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
       *[other] { $org }: { $off } goals are off track, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
    }
notifications-digest-weekly-at-risk-subject = { $risk ->
        [one] { $org }: { $risk } goal at risk
       *[other] { $org }: { $risk } goals at risk
    }
notifications-digest-weekly-at-risk-and-on-subject = { $risk ->
        [one] { $org }: { $risk } goal is at risk, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
       *[other] { $org }: { $risk } goals are at risk, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
    }
notifications-digest-weekly-on-track-subject = { $count ->
        [one] { $org }: { $count } goal on track
       *[other] { $org }: { $count } goals on track
    }
notifications-digest-weekly-changed-subject = { $count ->
        [one] { $org }: { $count } goal changed
       *[other] { $org }: { $count } goals changed
    }
notifications-digest-nothing-personal = For you: nothing new · { $date }
notifications-digest-updates-personal = { $count ->
        [one] For you: { $count } update · { $date }
       *[other] For you: { $count } updates · { $date }
    }
notifications-digest-waiting-personal = For you: { $waiting } waiting on you · { $date }
notifications-digest-waiting-first-personal = { $waiting ->
        [one] For you: { $waiting } waiting on you: { $first }
       *[other] For you: { $waiting } waiting on you: { $first }
    }
notifications-digest-clear-subject-results-personal = { $count ->
        [one] For you: { $count } new result, nothing waiting on you · { $date }
       *[other] For you: { $count } new results, nothing waiting on you · { $date }
    }
notifications-digest-clear-subject-failed-personal = { $count ->
        [one] For you: { $count } task failed, nothing waiting on you · { $date }
       *[other] For you: { $count } tasks failed, nothing waiting on you · { $date }
    }
notifications-digest-clear-subject-goals-personal = { $count ->
        [one] For you: { $count } goal changed, nothing waiting on you · { $date }
       *[other] For you: { $count } goals changed, nothing waiting on you · { $date }
    }
notifications-digest-weekly-off-track-subject-personal = { $off ->
        [one] For you: { $off } goal off track
       *[other] For you: { $off } goals off track
    }
notifications-digest-weekly-off-and-on-subject-personal = { $off ->
        [one] For you: { $off } goal is off track, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
       *[other] For you: { $off } goals are off track, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
    }
notifications-digest-weekly-at-risk-subject-personal = { $risk ->
        [one] For you: { $risk } goal at risk
       *[other] For you: { $risk } goals at risk
    }
notifications-digest-weekly-at-risk-and-on-subject-personal = { $risk ->
        [one] For you: { $risk } goal is at risk, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
       *[other] For you: { $risk } goals are at risk, { $on ->
            [one] { $on } is on track
           *[other] { $on } are on track
        }
    }
notifications-digest-weekly-on-track-subject-personal = { $count ->
        [one] For you: { $count } goal on track
       *[other] For you: { $count } goals on track
    }
notifications-digest-weekly-changed-subject-personal = { $count ->
        [one] For you: { $count } goal changed
       *[other] For you: { $count } goals changed
    }
notifications-digest-quiet-daily = Nothing new since yesterday
notifications-digest-quiet-weekly = Nothing new since last Monday
notifications-digest-waiting-heading = Waiting on you
notifications-digest-updates-heading = New for you
# The heading over a space's changed goals.
notifications-digest-space-heading = { $space }
notifications-digest-more-updates = { $count ->
        [one] { $count } more in your Inbox
       *[other] { $count } more in your Inbox
    }
notifications-digest-waiting-words = { $count ->
        [one] waiting on you
       *[other] waiting on you
    }
notifications-digest-answer-now = Answer now
notifications-digest-count-results = { $count ->
        [one] { $count } result to see
       *[other] { $count } results to see
    }
notifications-digest-count-failed = { $count ->
        [one] { $count } task failed
       *[other] { $count } tasks failed
    }
notifications-digest-count-goals = { $count ->
        [one] { $count } goal changed
       *[other] { $count } goals changed
    }
notifications-digest-clear-results = { $count ->
        [one] new result
       *[other] new results
    }
notifications-digest-clear-failed = { $count ->
        [one] task failed
       *[other] tasks failed
    }
notifications-digest-clear-goals = { $count ->
        [one] goal changed
       *[other] goals changed
    }
notifications-digest-clear-updates = { $count ->
        [one] new update
       *[other] new updates
    }
notifications-digest-see-them = { $count ->
        [one] See it
       *[other] See them
    }
notifications-digest-nothing-waiting = Nothing is waiting on you.
notifications-digest-result-name = { $title }
notifications-digest-result-maker = { $agent }
notifications-digest-weekly-range = Your goals, { $from } to { $to }
notifications-digest-weekly-day = Your goals, { $date }
notifications-digest-off-track = { $count ->
        [one] goal off track
       *[other] goals off track
    }
notifications-digest-at-risk = { $count ->
        [one] goal at risk
       *[other] goals at risk
    }
notifications-digest-on-track = { $count ->
        [one] goal on track
       *[other] goals on track
    }
notifications-digest-changed-goals = { $count ->
        [one] goal changed
       *[other] goals changed
    }
notifications-digest-see-wrong = See what's wrong
notifications-digest-see-goals = See your goals
notifications-open-your-inbox = Open your Inbox
# When a summary comes. $time is the chosen hour and $zone the reader's, such as "Berlin time".
notifications-digest-daily-morning = Every morning at { $time } { $zone }.
notifications-digest-daily-morning-news = Every morning at { $time } { $zone }, if something is new.
notifications-digest-daily = Every day at { $time } { $zone }.
notifications-digest-daily-news = Every day at { $time } { $zone }, if something is new.
notifications-digest-weekly = Every Monday at { $time } { $zone }.
notifications-digest-weekly-news = Every Monday at { $time } { $zone }, if something is new.

notifications-relayed-agent = { $agent } ({ $vendor })
notifications-relayed-target = { $place } · { $target }
notifications-relayed-decision =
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
notifications-relayed-words = "{ $words }"
notifications-recorded-answer = Answered
notifications-named-take-back = { $text } · taken back by { $name } (Not me)
notifications-relayed-option-words = "{ $option }": "{ $words }"
notifications-relayed-place = { $place }

notifications-relay-entry-record =
    { $kind ->
        [question] this question
        [approval] this request
       *[other] this decision
    }

notifications-request-passed-goal-owner = It was waiting on { $from }: the goal changed owners.
notifications-always-operator-message = Lorebay always sends messages from the server's operator.
notifications-why-operator-message = You're receiving this email because you have an account with a verified address on this server.


notifications-account-content-erased = The server's operator erased text that you wrote or that belonged to a space you own. Reason: { $reason }
notifications-always-operator-erasure = Lorebay always sends notices about text erased by the server's operator.
notifications-why-operator-erasure = You receive this because you wrote the text or own the space it belonged to.
