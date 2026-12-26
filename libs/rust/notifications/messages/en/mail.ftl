# The mail lorebay-notifications words.

# The removal email's line about the tasks the removal canceled.
# $tasks holds their keys, such as "T-38 and T-52".
notifications-removed-tasks-canceled = { $count ->
        [one] Your agent's task { $tasks } was canceled.
       *[other] Your agents' tasks { $tasks } were canceled.
    }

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
notifications-always-confirm-links = Lorebay always sends confirm links.
notifications-always-exports = Lorebay always sends emails about your exports. You can't turn them off.
notifications-always-security = Lorebay always sends security emails. You can't turn them off.
# The settings page's entries for mail a person can't turn off.
notifications-listed-access = changes to your access
notifications-listed-exports = your exports
notifications-why-account = You're receiving this email because it's about your Lorebay account.
notifications-why-address = You're receiving this email because this address was entered on Lorebay.
notifications-why-digest = You're receiving this email because Summary email is on for your Lorebay account.
notifications-why-waiting = You're receiving this email because of your Waiting on you setting.
notifications-unsubscribe-digest = Unsubscribe from Summary email
notifications-unsubscribe-waiting = Unsubscribe from Waiting on you email
notifications-manage = Manage email notifications

# Account security notices.
notifications-account-email-changed = Your Lorebay email address changed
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
notifications-your-tool = your tool
# An agent named with its person, for a reader who is someone else.
notifications-agent-of = { $person }'s { $agent }
notifications-agent-of-unnamed = { $person }'s agent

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
notifications-new-sign-in-detail = { $tool } in { $namespace } at { $time }.
notifications-new-sign-in-detail-unverified = { $tool } unverified in { $namespace } at { $time }.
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
notifications-space-removed = You were removed from { $space }
notifications-space-removed-by = You were removed from { $space } by { $actor }
notifications-space-viewer = You were made a Viewer of { $space }
notifications-space-viewer-by = You were made a Viewer of { $space } by { $actor }
notifications-space-joined-by-reach = { $actor } joined { $space } as an Owner through reach into every space
notifications-goal-passed-left = { $person } left { $space }: { $goal } passed to you
notifications-goal-passed-viewer = { $person } became a Viewer of { $space }: { $goal } passed to you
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
notifications-org-deleted = { $org } was deleted by { $actor }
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
notifications-task-failed = { $form ->
        [activity] { $agent }’s task failed · { $space }
       *[sentence] { $agent }'s { $task } failed · { $space }
    }
notifications-task-canceled = { $form ->
        [activity] { $actor } canceled { $agent }’s task · { $space }
       *[sentence] { $actor } canceled { $agent }'s { $task } · { $space }
    }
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
notifications-proposal-erased = A notice about a proposed change was erased · { $space }
notifications-change-approved = { $actor } approved your change to { $title } · { $space }
notifications-change-approved-agent = { $actor } approved { $agent }'s change to { $title } · { $space }
notifications-change-declined = { $actor } declined your change to { $title } · { $space }
notifications-change-declined-why = { $actor } declined your change to { $title }: "{ $why }" · { $space }
notifications-change-declined-agent = { $actor } declined { $agent }'s change to { $title } · { $space }
notifications-change-declined-agent-why = { $actor } declined { $agent }'s change to { $title }: "{ $why }" · { $space }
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
