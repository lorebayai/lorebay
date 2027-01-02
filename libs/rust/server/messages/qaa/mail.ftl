# The mail lorebay-server words.

# The IDs tests read in the fixture language.
server-confirm-link-reason = [qaa] Lorebay always sends confirm links. You're receiving this email because someone asked to confirm joining an org with this address; ignore it if that wasn't you.

server-digest-question-quoted = [qaa] "{ $words }"
server-digest-question-words = [qaa] { $words }
server-digest-question-join = [qaa] Let { $asker } join { $space }?
server-digest-question-confirm = [qaa] Confirm { $title }
server-digest-question-approve = [qaa] Approve { $title }
server-digest-question-propose = [qaa] Review proposed change to { $title }
server-digest-question-deliver = [qaa] Review result v{ $version } on { $title }
server-digest-question-ownership = [qaa] Take ownership of { $title }?
server-digest-asker = [qaa] { $asker }
server-digest-goals-update = [qaa] "{ $headline }" — { $author }, { $health }.
server-digest-goals-update-derived = [qaa] "{ $headline }" — { $author }. The rules say this goal is { $health }.
server-digest-goals-no-update-since-derived = [qaa] No goal update since { $date }. The rules say this goal is { $health }.
server-digest-goals-no-update-derived = [qaa] No goal update yet. The rules say this goal is { $health }.

server-recovery-subject = [qaa] Reset your Lorebay password
server-recovery-body = [qaa] Someone asked to reset the password of your Lorebay account. This link works once, until { $time }. If it wasn't you, ignore this email; your password stays the same.
server-recovery-action = [qaa] Set a new password
server-confirmation-subject = [qaa] Confirm your email for Lorebay
server-confirmation-body = [qaa] Someone signed up for Lorebay with this address. This link works once, until { $time }. If it wasn't you, ignore this email and don't use the link.
server-confirmation-action = [qaa] Confirm email
server-existing-account-subject = [qaa] You already have a Lorebay account
server-existing-account-title = [qaa] You already have an account
server-existing-account-body = [qaa] Someone tried to sign up for Lorebay with this address, which already has an account. Sign in the way you usually do, or ignore this email if it wasn't you.
server-existing-account-action = [qaa] Sign in
server-email-change-subject = [qaa] Confirm your new email for Lorebay
server-email-change-body = [qaa] Someone asked to use this address for a Lorebay account. This link works once, until { $time }. If it wasn't you, ignore this email.
server-account-close-subject = [qaa] The server's operator started closing your Lorebay account
server-account-close-body = [qaa] The operator gave this reason: { $reason }. Your account will close after { $wait } unless you reply to this email or sign in before then.
server-account-close-action = [qaa] Open Lorebay

# The operator supplies these words; only the footer is translated.
server-operator-message-text = { $text }
server-org-owner-subject = Ownership of { $org }
server-org-owner-target-body = The server's operator will add you to { $org } as an admin after { $wait }. Reason: { $reason }. Reply to this email if you object.
server-org-owner-admin-body = The server's operator will give { $org } a new admin after { $wait }. Reason: { $reason }. Signing in or using your session stops this act. Reply to this email if you object.
server-org-owner-done-body = The server's operator gave { $org } a new admin. Reason: { $reason }.
server-org-delete-subject = Deletion of { $org }
server-org-delete-body = The server's operator will delete { $org } after { $wait }. Reason: { $reason }. You have { $wait } left to export your data. Reply to this email if you object.

server-operator-content-erased = [qaa] The server's operator erased text that you wrote or that belonged to a space you own. Reason: { $reason }
server-operator-home = [qaa] Open the server's home
server-operator-content-erased-subject = [qaa] Text erased by the server's operator

server-email-test-subject = [qaa] Your Lorebay email test arrived
server-email-test-body = [qaa] Your mail provider accepted this message from Lorebay.
server-email-test-reason = [qaa] You're receiving this email because the server's operator asked to test email delivery to this address.
