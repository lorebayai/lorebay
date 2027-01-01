# People and setup-link refusals and notices lorebay-auth words.

auth-access-role-not-allowed-add = Only admins of { $tenant_name } can add people.
auth-access-role-not-allowed-change = Only { $tenant_name }'s admins change its people.
auth-access-role-not-allowed-server-add = Only a Server admin can add people to { $tenant_name }.
auth-not-found-generic-org-or-account = Org or account not found
auth-not-found-generic-person = Person not found
auth-not-found-generic-short = Not found
auth-tenant-personal-namespace-remove = { $name }'s org is only for { $name }, so no one can be removed from it.
auth-tenant-slug-taken-server = The username { $username } is taken on this server.
auth-validation-failed-ambiguous-name = Several people are named { $name }, so add one with --id.
auth-validation-failed-bool = Send `true` or `false`.
auth-validation-failed-confirm-removal = Confirm the removal.
auth-validation-failed-field-once = Send `{ $field }` once.
auth-validation-failed-field-unrecognized = `{ $field }` is not a recognized field.
auth-validation-failed-id-or-username = Send either `id` or `username`, not both.
auth-validation-failed-json-object = Send a JSON object.
auth-validation-failed-name-or-role = Send `name` or `role`.
auth-validation-failed-name-string = Send `name` as a string.
auth-validation-failed-org-role = Send `admin` or `member`.
auth-validation-failed-people-filter-ids = Send at most { $max } `person_id` values.
auth-validation-failed-person-id-uuid = Send each `person_id` as a UUID.
auth-validation-failed-person-name = Name must be nonempty without NUL bytes or leading or trailing whitespace.
auth-validation-failed-personal-namespace-role = A person's own org has no roles.
auth-validation-failed-setup-link-code = Give the setup link's code.
auth-validation-failed-setup-link-email = Give a valid email address.
auth-validation-failed-setup-link-lifetime = The lifetime must be greater than zero and at most { $max }.
auth-validation-failed-setup-link-revision = Give the revision the page showed.
auth-validation-failed-setup-link-spaces = Name each of the organization's spaces once. Use a role ceiling only on an offer without a named giver.
auth-validation-failed-setup-link-too-many-spaces = A setup link can name at most { $limit } spaces.
auth-validation-failed-setup-links-only = Only a setup link adds a person here.
person-already-member = This account already belongs to the org.
person-remove-preview-already-left = { $name } already left { $org }; confirming changes nothing.
person-remove-preview-already-removed = { $name } was already removed from { $org }; confirming changes nothing.
person-membership-changed = This membership changed since you checked it. Check the member again before removing.
    .title = Membership changed
person-remove-preview-other = { $name } loses access to { $org } now; their work stays as a former member's.
person-remove-preview-self = You lose access to { $org } now; your work stays as a former member's.
person-remove-space-owners-label = New owners in { $space }
person-remove-private-owners-label = Private space owners
person-remove-private-owner-self = You become the owner of { $count ->
    [one] 1 private space
   *[other] { $count } private spaces
    }
person-remove-private-owner-other = { $count ->
    [one] 1 private space gets a new owner
   *[other] { $count } private spaces get new owners
    }
person-remove-passing-goal-label = Goal in { $space }
person-remove-passing-goal-value = { $key } ({ $title }) passes to { $name } (@{ $username }).
person-remove-private-handoffs-label = Who takes over
person-remove-private-handoffs-value = private spaces, goals or requests
person-remove-private-goals-label = Private space goals
person-remove-private-goals-value = { $goals ->
    [one] 1 goal
   *[other] { $goals } goals
    } in { $spaces ->
    [one] 1 private space
   *[other] { $spaces } private spaces
    } { $goals ->
    [one] passes
   *[other] pass
    } to each space's Owner.
person-setup-link-changed = This link changed since you opened it. Check it again.
    .title = Setup link changed
person-username-required = { $name } is new to { $org }, so add them with --username.
    .title = Username required
person-users-file =
    .title = Users file
person-users-file-add = { $org }'s people come from its Users file, so add them there.
person-users-file-remove = { $name }'s people come from its Users file, so remove them there.
person-users-file-self = Your account comes from this server's users file, so it can't be deleted here.
setup-link-account-reset = { $name }'s sign-in is reset: the password, every browser and CLI sign-in and every token stopped; agents stay connected.
setup-link-admin-only = Only a Server admin can give a setup link for { $name }.
    .title = Server admins only
setup-link-ended-link = This setup link was used or has expired. Ask for a new one.
setup-link-not-offered = { $org }'s people come from its Users file, so Lorebay gives no setup links here.
    .title = Setup links not offered
setup-link-not-offered-server = This server has no organization configured for giving account setup links.
setup-link-not-offered-provider = { $org } signs in with { $provider }, so Lorebay gives no setup links here.
setup-link-not-offered-store = The account store for { $org } doesn't support setup links.
setup-link-not-shown-again = The setup link for { $username } can't be shown again, so make another.
setup-link-own-next-cli = Open it to set your new password. Your CLI sign-in ended; run lorebay login once it is set.
setup-link-pass-on = Pass it to { $name } yourself.
setup-link-cli-only = Give the setup link from your Lorebay CLI sign-in and confirm the action on the CLI code page in your browser.
setup-link-person-only = A setup link is printed only to a person's own CLI sign-in, so { $sponsor } runs it there.
    .title = Person required

personal-token-invalid = Send a valid token { $field }.
personal-token-name-taken = That token name is already in use.
personal-token-viewer-read-only = You can only read here, so your token can only read.

personal-token-expiry-too-long = The requested token life exceeds this server’s longest token life.
personal-token-waiting = waiting for an OK from { $whom }
control-approval-label-target = Target
control-approval-label-person = Person
control-approval-person = { $name } (@{ $username })
control-approval-label-name = Name
control-approval-label-role = Role
control-approval-role = { $role ->
    [admin] admin
   *[member] member
    }
control-approval-label-access = Access
control-approval-label-agent = Agent { $name }{ $has_vendor ->
    [true] { " " }({ $vendor })
   *[false] { "" }
}
control-approval-agent-effects = { $goals } goals released, { $tasks } tasks canceled, { $planned } planned tasks returned, { $requests } requests withdrawn.
control-approval-label-private-spaces = Private spaces
control-approval-private-effects = { $spaces } spaces: { $goals } goals released, { $tasks } tasks canceled, { $planned } planned tasks returned, { $requests } requests withdrawn.
control-approval-label-org-requests = Organization requests
control-approval-label-requests = Requests in { $space }
control-approval-withdrawn = { $count } withdrawn.
control-approval-unassigned = { $count } left unassigned.
control-approval-passed = { $count } pass to { $name } (@{ $username }).
control-approval-label-private-requests = Private requests
control-approval-private-requests = { $count } pass on and { $unassigned } are left unassigned in { $spaces } private spaces.
control-approval-label-outside-requests = Outside requests
control-approval-outside-requests = { $count ->
    [one] 1 request
   *[other] { $count } requests
    } outside spaces { $count ->
    [one] goes
   *[other] go
    } to the person the server names next, or { $count ->
    [one] is
   *[other] are
    } withdrawn.
control-approval-label-cli = CLI sign-ins
control-approval-ended = { $count } ended.
control-approval-label-server = Server
control-approval-label-where = Where
control-approval-label-can = Can
control-approval-label-expires = Expires
control-approval-can-read = Read
control-approval-can-read-write = Read and write
control-approval-expires-days = { $days } days
control-approval-step-up-create-token = creates the token { $name }
control-approval-step-up-revoke-token = revokes the token { $name }
control-approval-step-up-revoke-token-unknown = revokes a token
control-approval-create-token-prompt = Create token { $name }
control-approval-revoke-token-prompt = Revoke token { $name }
