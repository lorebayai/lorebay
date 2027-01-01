# People and setup-link refusals lorebay-auth words.
setup-link-account-reset = [qaa] { $name }'s sign-in is reset: the password, every browser and CLI sign-in and every token stopped; agents stay connected.
setup-link-admin-only = [qaa] Only a Server admin can give a setup link for { $name }.
    .title = [qaa] Server admins only
setup-link-cli-only = [qaa] Give the setup link from your Lorebay CLI sign-in and confirm the action on the CLI code page in your browser.
setup-link-not-offered = [qaa] { $org }'s people come from its Users file, so Lorebay gives no setup links here.
    .title = [qaa] Setup links not offered
setup-link-not-offered-provider = [qaa] { $org } signs in with { $provider }, so Lorebay gives no setup links here.
setup-link-not-offered-server = [qaa] This server has no organization configured for giving account setup links.
setup-link-not-offered-store = [qaa] The account store for { $org } doesn't support setup links.
setup-link-not-shown-again = [qaa] The setup link for { $username } can't be shown again, so make another.
setup-link-own-next-cli = [qaa] Open it to set your new password. Your CLI sign-in ended; run lorebay login once it is set.
setup-link-pass-on = [qaa] Pass it to { $name } yourself.
setup-link-person-only = [qaa] A setup link is printed only to a person's own CLI sign-in, so { $sponsor } runs it there.
    .title = [qaa] Person required
person-users-file-self = [qaa] Your account comes from this server's users file, so it can't be deleted here.

personal-token-invalid = Send a valid token { $field }.
personal-token-name-taken = That token name is already in use.
personal-token-viewer-read-only = You can only read here, so your token can only read.

personal-token-expiry-too-long = The requested token life exceeds this server’s longest token life.
personal-token-waiting = waiting for an OK from { $whom }
control-approval-label-where = [qaa] Where
control-approval-label-can = [qaa] Can
control-approval-label-expires = [qaa] Expires
control-approval-can-read = [qaa] Read
control-approval-can-read-write = [qaa] Read and write
control-approval-expires-days = [qaa] { $days } days
control-approval-step-up-create-token = [qaa] creates the token { $name }
control-approval-step-up-revoke-token = [qaa] revokes the token { $name }
control-approval-step-up-revoke-token-unknown = [qaa] revokes a token
control-approval-create-token-prompt = [qaa] Create token { $name }
control-approval-revoke-token-prompt = [qaa] Revoke token { $name }
control-approval-label-outside-requests = [qaa] Outside requests
control-approval-outside-requests = [qaa] { $count ->
    [one] 1 request
   *[other] { $count } requests
    } outside spaces { $count ->
    [one] goes
   *[other] go
    } to the person the server names next, or { $count ->
    [one] is
   *[other] are
    } withdrawn.
