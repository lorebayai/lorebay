# The refusals lorebay-auth words.

agent-name-other-vendor = { $agent } is { $sponsor }'s { $held_vendor } agent; choose another name for this { $incoming_vendor } agent.
    .title = Agent operation refused
agent-name-taken = That name is already taken. Choose another name.
    .title = Agent operation refused
agent-sign-in-has-agent = This sign-in is an unattended run of { $agent }. Join as { $agent }.
    .title = Agent operation refused
agent-sign-in-only-one = An agent's last non-shared usable connection cannot be disconnected.
    .title = Agent operation refused
agent-sign-in-too-many =
    { $limit ->
        [one] You can have up to { $limit } connected tool in { $namespace } · set by this server. Disconnect a connected tool or agent to connect another.
       *[other] You can have up to { $limit } connected tools in { $namespace } · set by this server. Disconnect a connected tool or agent to connect another.
    }
    .title = Too many connected tools
agent-sign-in-too-many-connects =
    { $limit ->
        [one] You've started { $limit } tool connection this hour. Try again at { $retry_at }.
       *[other] You've started { $limit } tool connections this hour. Try again at { $retry_at }.
    }
    .title = Too many tool connection starts
account-confirm-mismatch = Type { $target } to delete your account.
    .title = Confirmation mismatch
account-delete-step-up-page-unsupported = This Lorebay server doesn't serve the step-up page that deleting an account takes.
auth-access-role-not-allowed-agents = Only Owners and Admins of { $org } read every agent.
auth-agent-join-waiting-space-less = Nothing was connected. A new agent needs an OK first, and only joining a space asks for it.
auth-agent-sign-in-ended = This connection ended. Connect the tool again.
auth-auth-unauthorized = Sign in to continue.
auth-not-found-generic = It doesn't exist or you don't have access.
auth-session-fresh-sign-in-required-recovery = This recovery ended. Ask for a new link.
auth-sponsor-only-agent-disconnect = Only { $sponsor } or a Server admin can disconnect { $agent }.
auth-sponsor-only-agent-disconnect-generic = Only their person or a Server admin can disconnect the agent.
auth-tenant-slug-limit-username = You've changed your username { $max } times. Choose one you had before.
auth-tenant-slug-taken-username = { $host }/{ $username } is taken. Try { $host }/{ $suggestion }.
auth-validation-failed-agent-filter-all-cursor = Send `all=true` with `resolved_requests_cursor`.
auth-validation-failed-agent-filter-all-sponsor = Send `all=true` with `sponsor`.
auth-validation-failed-agent-filter-connection = Choose a valid connection.
auth-validation-failed-agent-filter-cursor = Use the cursor from the previous page.
auth-validation-failed-agent-filter-q-nul = Search text must not contain NUL bytes.
auth-validation-failed-agent-filter-sort = Send `attention` or `name`.
auth-validation-failed-agent-filter-status = Choose a valid status.
auth-validation-failed-agent-filter-vendor = Choose a valid vendor.
auth-validation-failed-agent-name-confusable = Choose a different agent name because this one looks like a person's name in this organization.
auth-validation-failed-agent-name-hidden = An agent's name can't hold hidden characters or line breaks. Send it again without them.
auth-validation-failed-agent-name-id-shape = An agent's name can't look like an ID. Choose another name.
auth-validation-failed-agent-name-reserved = An agent can't be named Lorebay or after a person. Choose a name that says what this agent is for.
auth-validation-failed-agent-name-reserved-tool = An agent can't be named Lorebay or after a person. Choose another name, such as "{ $tool }".
auth-validation-failed-agent-name-too-long = Agent name has { $actual } characters; the limit is { $max }.
auth-validation-failed-agent-reference-nul = Agent reference must not contain NUL bytes.
auth-validation-failed-appearance-motion = Send device or less.
auth-validation-failed-appearance-text = Send standard or larger.
auth-validation-failed-appearance-theme = Send light, dark or device.
auth-validation-failed-authorization-parameter = Invalid authorization parameter.
auth-validation-failed-boolean = Send true or false.
auth-validation-failed-device-code-client = This client signs in with a device code.
auth-validation-failed-device-once = Lorebay-Device must appear once.
auth-validation-failed-device-required = Lorebay-Device header is required.
auth-validation-failed-device-shape = Lorebay-Device must be a 256-bit base64url identifier.
auth-validation-failed-email-alone = Change the email in a call of its own.
auth-validation-failed-email-example = Enter an email address such as maya@example.com.
auth-validation-failed-email-in-use = An account already uses this address.
auth-validation-failed-email-required = Give an email address.
auth-validation-failed-empty = Must not be empty.
auth-validation-failed-field-not-accepted = `{ $field }` is not accepted.
auth-validation-failed-fresh-challenge = Send a fresh sign-in challenge of 1 to { $max } bytes.
auth-validation-failed-idempotency-key = Send an Idempotency-Key to do this.
auth-validation-failed-idempotency-key-header = Idempotency-Key header is required.
auth-validation-failed-idempotency-item = Send each sign-in attempt on its own, without an Idempotency-Item.
auth-validation-failed-login-required = Give a username or email.
auth-validation-failed-name-length = A name has { $actual } characters; the limit is { $max }.
auth-validation-failed-namespace-required = Choose a namespace.
auth-validation-failed-namespace-unexpected = A CLI step takes no namespace.
auth-validation-failed-one-value = Send one `{ $field }` value.
auth-validation-failed-outcome-failed = Send `failed`, or omit it.
auth-validation-failed-password-required = Enter your password.
auth-validation-failed-password-too-long = Use at most { $max } characters.
auth-validation-failed-password-too-short = Use at least { $min } characters.
auth-validation-failed-posts-connection = The posting setting belongs to this tool connection.
auth-validation-failed-posts-fixed = This tool already says whether it posts.
auth-validation-failed-posts-required = Choose whether this agent posts.
auth-validation-failed-profile-field = Unknown profile field.
auth-validation-failed-prompt-kind = Choose stop, follow_up, retry, or rename.
auth-validation-failed-prompt-kind-nul = Prompt kind must not contain NUL bytes.
auth-validation-failed-prompt-name-invalid = Send a valid agent name.
auth-validation-failed-prompt-name-nul = Name must not contain NUL bytes.
auth-validation-failed-prompt-name-required = Give the agent's new name.
auth-validation-failed-prompt-name-too-long = An agent's name has { $actual } characters; the limit is { $max }.
auth-validation-failed-prompt-task-nul = Task must not contain NUL bytes.
auth-validation-failed-prompt-task-required = Give the failed task's key or ID.
auth-validation-failed-provider = Send a listed sign-in provider.
auth-validation-failed-recovery-expiry = Send a time within an hour of the recovery link's sign-in.
auth-validation-failed-recovery-reference = Send the recovery reference.
auth-validation-failed-request-link = Send an eight-character request link token.
auth-validation-failed-resource = The resource must name a namespace MCP address.
auth-validation-failed-run-space-needed = { $agent } works in { $spaces }; name the space the run's sessions start in.
auth-validation-failed-run-space-none = { $agent } isn't in a space yet.
auth-validation-failed-setup-code-or-recovery = Send a setup code or a recovery reference, not both.
auth-validation-failed-sign-in-method = Unsupported sign-in method.
auth-validation-failed-sponsor-nul = Sponsor must not contain NUL bytes.
auth-validation-failed-sponsor-required = Give a sponsor ID or username.
auth-validation-failed-string = Send a string.
auth-validation-failed-time-example = Send a time such as 2026-01-01T00:00:00.000Z.
auth-validation-failed-time-zone = Give an IANA time zone.
auth-validation-failed-username-required = Give a username.
auth-validation-failed-username-reserved = That username is reserved.
bot-check-failed = We couldn't finish the security check. Your details are kept.
    .title = Security check failed
password-unchanged = Choose a password you don't use here already.
    .title = Password unchanged
profile-email-unavailable = That address can't be used. Try another one.
    .title = Email unavailable
profile-username-fixed = Usernames can't be changed on this server.
    .title = Username fixed
session-provider-sign-in-required = Sign in with your identity provider before changing this.
    .title = Provider sign-in required
setup-link-ended = This setup link was used or has expired. Ask for a new one.
    .title = Setup link ended
setup-link-ended-sign-up = This setup link has ended.
sign-in-already-used = This sign-in link was already used.
    .title = Already used
sign-in-app-refused =
    .title = App can't connect
sign-in-app-refused-address = Lorebay can't use this app's address. Tell the people who make the app.
sign-in-app-refused-client-id-mismatch = The app details at { $host } belong to another address. Tell the people who make the app.
sign-in-app-refused-invalid-document = Lorebay can't use the app details at { $host }. Tell the people who make the app.
sign-in-app-refused-redirect-uri-not-listed = The app details at { $host } don't list where this sign-in would return. Tell the people who make the app.
sign-in-app-refused-response = { $host } didn't answer with the app's details. Tell the people who make the app.
sign-in-app-refused-too-large = The app details at { $host } are too large. Tell the people who make the app.
sign-in-app-refused-unreachable = Lorebay couldn't reach { $host }. Try again in a few minutes, or ask your server's administrator.
sign-in-failed = That username and password don't match.
    .title = Sign-in failed
sign-in-locked = Too many tries. Try again at { $retry_at }.
    .title = Too many tries
sign-in-too-many-app-checks = Lorebay has checked too many apps just now. Try again at { $retry_at }.
    .title = Too many app checks
sign-in-wrong-account = You're signed in as { $account }. This account can't use this connection.
    .title = Wrong account
sign-out-only-browser = This is the only browser signed in.
    .title = Only browser signed in
sign-up-not-allowed = Sign-up on this server is open only to people its admins let in.
    .title = Sign-up not allowed
sign-up-provider-email-unverified = Your sign-in provider didn't share a verified email address, so sign up with your email instead.
    .title = Provider email unverified
step-add-run = { $device } wants to add an unattended run to { $target }
step-add-run-action = Add run
step-add-run-confirmed = { $device } can add an unattended run to { $target } now
step-approve-rule-change = { $device } wants to approve a Rule change
step-approve-rule-change-action = Approve
step-approve-rule-change-confirmed = { $device } can approve a Rule change now
step-change-password = { $device } wants to change your password
step-change-password-action = Change password
step-change-password-confirmed = { $device } can change your password now
step-confirm-goal-achieved = { $device } wants to confirm a goal reached
step-confirm-goal-achieved-action = Confirm
step-confirm-goal-achieved-confirmed = { $device } can confirm a goal reached now
step-create-own-setup-link = { $device } wants to make a setup link for your account
step-create-own-setup-link-action = Make setup link
step-create-own-setup-link-confirmed = { $device } can make a setup link for your account now
step-create-setup-link = { $device } wants to make a setup link for { $target }
step-create-setup-link-action = Make setup link
step-create-setup-link-confirmed = { $device } can make a setup link for { $target } now
step-delete-account = { $device } wants to delete your account
step-delete-account-action = Delete account
step-delete-account-confirmed = { $device } can delete your account now
step-leave-org = { $device } wants to leave { $target }
step-leave-org-action = Leave
step-leave-org-confirmed = { $device } can leave { $target } now
step-remove-person = { $device } wants to remove { $target }
step-remove-person-action = Remove
step-remove-person-confirmed = { $device } can remove { $target } now
step-unnamed-computer = An unnamed computer
step-up-password-mismatch = That password doesn't match. Nothing was recorded.
    .title = Password mismatch

auth-validation-failed-step-up-goal-field = Omit this field when confirming a goal.
auth-validation-failed-step-up-decision = Send `approve` or `confirm`.
auth-validation-failed-delete-account-confirm = Type your confirmation value to delete your account.

auth-validation-failed-appearance-language = Send one of these languages: { $tags }.
auth-validation-failed-appearance-detection = Send the browser language only when choosing Automatic.

auth-validation-failed-step-up-target = Send a request, or a goal with its space.
sign-in-email-unconfirmed = Confirm your email first.

step-create-token = { $device } wants to create the token { $target }
step-create-token-action = Create token
step-create-token-confirmed = { $device } can create the token { $target } now
step-change-email = { $device } wants to change your email address
step-change-email-action = Change email
step-change-email-confirmed = { $device } can change your email address now
session-start-lost-space = To work in another space, ask your person for its join prompt.
session-start-join-first-space = This tool is connected, so ask your person for a space's join prompt and use it to join.
departed-sponsor-no-access =
    { $left ->
        [yes] { $sponsor } left the organization, so { $agent } can't work there now.
       *[no] { $sponsor } was removed from the organization, so { $agent } can't work there now.
    }
