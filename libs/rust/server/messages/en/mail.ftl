# The mail lorebay-server words.

server-confirm-link-reason = Lorebay always sends confirm links. You're receiving this email because someone asked to confirm joining an org with this address; ignore it if that wasn't you.

# A summary email's rows for the requests waiting on the reader.
server-digest-row-title = { $title }
server-digest-question-quoted = "{ $words }"
server-digest-question-words = { $words }
server-digest-asker = { $asker }
server-digest-a-task = a task
server-digest-row-keyed-title = { $key } { $title }
server-digest-row-open = Open { $title }
# A row's line: who asks what, with their words where they wrote any.
server-digest-row-join = { $asker } asks to join
server-digest-row-ask = { $asker } asks
server-digest-row-ask-quoted = { $asker } asks: "{ $words }"
server-digest-row-approve = { $asker } asks to approve
server-digest-row-approve-quoted = { $asker } asks to approve: "{ $words }"
server-digest-row-confirm = { $asker } asks to confirm
server-digest-row-confirm-quoted = { $asker } asks to confirm: "{ $words }"
server-digest-row-propose = { $asker } proposes a change
server-digest-row-propose-quoted = { $asker } proposes: "{ $words }"
server-digest-row-deliver = { $asker } delivered result v{ $version }
server-digest-row-deliver-quoted = { $asker } delivered result v{ $version }: "{ $words }"
# The summary's preview line where its first row has words.
server-digest-row-preview = { $asker }: "{ $words }"

server-recovery-subject = Reset your Lorebay password
server-recovery-body = Someone asked to reset the password of your Lorebay account. This link works once, until { $time }. If it wasn't you, ignore this email; your password stays the same.
server-recovery-action = Set a new password

server-confirmation-subject = Confirm your email for Lorebay
server-confirmation-body = Someone signed up for Lorebay with this address. This link works once, until { $time }. If it wasn't you, ignore this email and don't use the link.
server-confirmation-action = Confirm email
server-existing-account-subject = You already have a Lorebay account
server-existing-account-title = You already have an account
server-existing-account-body = Someone tried to sign up for Lorebay with this address, which already has an account. Sign in the way you usually do, or ignore this email if it wasn't you.
server-existing-account-action = Sign in

server-email-change-subject = Confirm your new email for Lorebay
server-email-change-body = Someone asked to use this address for a Lorebay account. This link works once, until { $time }. If it wasn't you, ignore this email.

server-account-export-subject = The server's operator exported a copy of your Lorebay account
server-account-export-body = The operator gave this reason for the export: { $reason }
server-account-export-action = Open Lorebay

server-account-close-subject = The server's operator started closing your Lorebay account
server-account-close-body = The operator gave this reason: { $reason }. Your account will close after { $wait } unless you reply to this email or sign in before then.
server-account-close-action = Open Lorebay

# Changed goals and work outside goals in a summary email.
server-digest-goals-more = +{ $count } more in { $space }
server-digest-goals-outside = { $space }: { $done ->
    [one] 1 task done
   *[other] { $done } tasks done
    }, { $failed } failed
server-digest-goals-update = { $headline } — { $author }, { $health }.
server-digest-goals-update-derived = { $headline } — { $author }. The rules say this goal is { $health }.
server-digest-goals-derived = The rules say this goal is { $health }.
server-digest-goals-no-update-since-derived = No goal update since { $date }. The rules say this goal is { $health }.
server-digest-goals-no-update-derived = No goal update yet. The rules say this goal is { $health }.
server-digest-goals-no-update-since = { $results ->
    [0] No goal update since { $date }.
    [one] No goal update since { $date }; 1 result in this digest.
   *[other] No goal update since { $date }; { $results } results in this digest.
    }
server-digest-goals-no-update = { $results ->
    [0] No goal update yet.
    [one] No goal update yet; 1 result.
   *[other] No goal update yet; { $results } results.
    }
server-digest-goals-counts = { $counts }.
server-digest-goals-count = { $kind ->
    [results] { $count ->
        [one] 1 result
       *[other] { $count } results
        }
    [answers] { $count ->
        [one] 1 answer
       *[other] { $count } answers
        }
   *[knowledge] { $count ->
        [one] 1 Knowledge change
       *[other] { $count } Knowledge changes
        }
    }
server-digest-goals-spend = Reported spend is { $amount }.
server-digest-goals-health = { $health ->
    [on_track] On track
    [at_risk] At risk
    [off_track] Off track
    [blocked_goal] Blocked by another goal
    [proposed] Proposed
    [update_missing] Update missing
   *[other] New
    }

# The operator supplies these words; only the footer is translated.
server-operator-message-text = { $text }
server-org-owner-subject = Ownership of { $org }
server-org-owner-target-body = The server's operator will add you to { $org } as an admin after { $wait }. Reason: { $reason }. Reply to this email if you object.
server-org-owner-admin-body = The server's operator will give { $org } a new admin after { $wait }. Reason: { $reason }. Signing in or using your session stops this act. Reply to this email if you object.
server-org-owner-done-body = The server's operator gave { $org } a new admin. Reason: { $reason }.
server-org-delete-subject = Deletion of { $org }
server-org-delete-body = The server's operator will delete { $org } after { $wait }. Reason: { $reason }. You have { $wait } left to export your data. Reply to this email if you object.

server-operator-content-erased = The server's operator erased text that you wrote or that belonged to a space you own. Reason: { $reason }
server-operator-home = Open the server's home
server-operator-content-erased-subject = Text erased by the server's operator

server-email-test-subject = Your Lorebay email test arrived
server-email-test-body = Your mail provider accepted this message from Lorebay.
server-email-test-reason = You're receiving this email because the server's operator asked to test email delivery to this address.
