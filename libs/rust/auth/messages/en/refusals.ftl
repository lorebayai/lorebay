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
auth-validation-failed-authorization-parameter = Invalid authorization parameter.
auth-validation-failed-empty = Must not be empty.
auth-validation-failed-field-not-accepted = `{ $field }` is not accepted.
auth-validation-failed-name-length = A name has 1 to { $max } characters.
auth-validation-failed-namespace-required = Choose a namespace.
auth-validation-failed-namespace-unexpected = A CLI step takes no namespace.
auth-validation-failed-password-required = Enter your password.
auth-validation-failed-password-too-long = Use at most { $max } characters.
auth-validation-failed-password-too-short = Use at least { $min } characters.
auth-validation-failed-recovery-expiry = Send a time within an hour of the recovery link's sign-in.
auth-validation-failed-resource = The resource must name a namespace MCP address.
auth-validation-failed-string = Send a string.
auth-validation-failed-time-zone = Give an IANA time zone.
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
setup-link-ended =
    .title = Setup link ended
sign-in-app-refused =
    .title = App can't connect
sign-in-app-refused-address = Lorebay can't use this app's address. Tell the people who make the app.
sign-in-app-refused-client-id-mismatch = The app details at { $host } belong to another address. Tell the people who make the app.
sign-in-app-refused-client-id-mismatch-no-host = The app details at the app's site belong to another address. Tell the people who make the app.
sign-in-app-refused-invalid-document = Lorebay can't use the app details at { $host }. Tell the people who make the app.
sign-in-app-refused-invalid-document-no-host = Lorebay can't use the app details at the app's site. Tell the people who make the app.
sign-in-app-refused-redirect-uri-not-listed = The app details at { $host } don't list where this sign-in would return. Tell the people who make the app.
sign-in-app-refused-redirect-uri-not-listed-no-host = The app details at the app's site don't list where this sign-in would return. Tell the people who make the app.
sign-in-app-refused-response = { $host } didn't answer with the app's details. Tell the people who make the app.
sign-in-app-refused-response-no-host = the app's site didn't answer with the app's details. Tell the people who make the app.
sign-in-app-refused-too-large = The app details at { $host } are too large. Tell the people who make the app.
sign-in-app-refused-too-large-no-host = The app details at the app's site are too large. Tell the people who make the app.
sign-in-app-refused-unreachable = Lorebay couldn't reach { $host }. Try again in a few minutes, or ask your server's administrator.
sign-in-app-refused-unreachable-no-host = Lorebay couldn't reach the app's site. Try again in a few minutes, or ask your server's administrator.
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
step-up-password-mismatch = That password doesn't match. Nothing was recorded.
    .title = Password mismatch
