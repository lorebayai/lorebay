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
