# The refusals lorebay-auth words.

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
auth-auth-unauthorized = Sign in to continue.
auth-not-found-generic = It doesn't exist or you don't have access.
auth-session-fresh-sign-in-required-recovery = This recovery ended. Ask for a new link.
auth-tenant-slug-limit-username = You've changed your username { $max } times. Choose one you had before.
auth-tenant-slug-taken-username = { $host }/{ $username } is taken. Try { $host }/{ $suggestion }.
auth-validation-failed-appearance-motion = Send device or less.
auth-validation-failed-appearance-text = Send standard or larger.
auth-validation-failed-appearance-theme = Send light, dark or device.
auth-validation-failed-authorization-parameter = Invalid authorization parameter.
auth-validation-failed-boolean = Send true or false.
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
auth-validation-failed-name-length = A name has 1 to { $max } characters.
auth-validation-failed-namespace-required = Choose a namespace.
auth-validation-failed-namespace-unexpected = A CLI step takes no namespace.
auth-validation-failed-outcome-failed = Send `failed`, or omit it.
auth-validation-failed-password-required = Enter your password.
auth-validation-failed-password-too-long = Use at most { $max } characters.
auth-validation-failed-password-too-short = Use at least { $min } characters.
auth-validation-failed-profile-field = Unknown profile field.
auth-validation-failed-provider = Send a listed sign-in provider.
auth-validation-failed-recovery-expiry = Send a time within an hour of the recovery link's sign-in.
auth-validation-failed-recovery-reference = Send the recovery reference.
auth-validation-failed-request-link = Send an eight-character request link token.
auth-validation-failed-resource = The resource must name a namespace MCP address.
auth-validation-failed-setup-code-or-recovery = Send a setup code or a recovery reference, not both.
auth-validation-failed-sign-in-method = Unsupported sign-in method.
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
sign-out-only-browser = This is the only browser signed in.
    .title = Only browser signed in
sign-up-not-allowed = Sign-up on this server is open only to people its admins let in.
    .title = Sign-up not allowed
sign-up-provider-email-unverified = Your sign-in provider didn't share a verified email address, so sign up with your email instead.
    .title = Provider email unverified
step-add-run = Confirm adding an unattended run to { $target } from the Lorebay CLI on { $device }? Code { $code }
step-approve-rule-change = Confirm approving a Rule change from the Lorebay CLI on { $device }? Code { $code }
step-change-password = Confirm changing your password from the Lorebay CLI on { $device }? Code { $code }
step-confirm-goal-achieved = Confirm confirming a goal achieved from the Lorebay CLI on { $device }? Code { $code }
step-create-own-setup-link = Confirm making a setup link for your account from the Lorebay CLI on { $device }? Code { $code }
step-create-setup-link = Confirm making a setup link for { $target } from the Lorebay CLI on { $device }? Code { $code }
step-unnamed-computer = an unnamed computer
step-up-password-mismatch = That password doesn't match. Nothing was recorded.
    .title = Password mismatch

auth-validation-failed-step-up-goal-field = Omit this field when confirming a goal.
auth-validation-failed-step-up-decision = Send `approve` or `confirm`.
