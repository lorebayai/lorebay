# The refusals lorebay-core words.

core-not-found-generic = It doesn't exist or you don't have access.
core-not-found-generic-short = Not found

core-tenant-personal-namespace = { $name }'s org is only for { $name }, so no one else can join it.
core-tenant-personal-namespace-deletion = { $name }'s org is deleted only with { $name }'s account.
core-tenant-slug-limit = { $name } has changed its address { $max } times. Choose one it had before.
core-tenant-slug-taken = Tenant slug is already in use; try { $suggestion }
tenant-id-taken = Tenant ID is already in use

core-person-username-taken = Username is already in use
core-request-invalid-body-person-grants = Grants require an org person and takes_ownerless first, fallback or none.
core-request-invalid-body-person-name = Username and name must be nonempty without NUL bytes or leading or trailing whitespace
core-request-invalid-cursor = Invalid cursor
core-request-invalid-page-size = Invalid pagination parameter.
core-server-feature-unsupported-personal-spaces = Personal spaces are not released on this server.
core-space-slug-taken = { $slug } is taken in this namespace. Try { $suggestion }.
core-validation-failed-empty = Must not be empty.
core-validation-failed-id-shaped-slug = Must not have the shape of an ID.
core-validation-failed-nul-byte = Must not contain NUL bytes.
core-validation-failed-people-filter-ids = Send at most 100 `person_id` values.
core-validation-failed-space-adders = Use leads or contributors.
core-validation-failed-space-agent-role = An agent joins as contributor or viewer.
core-validation-failed-space-archive-confirm = Review the archive before continuing.
core-validation-failed-space-delete-confirm = Review what will be deleted before continuing.
core-validation-failed-space-hold-reason = Use 1 to 100 ASCII letters, digits, periods, underscores or hyphens.
core-validation-failed-space-hold-sentence = Must not contain control characters.
core-validation-failed-space-joining-role = A person joins as admin, contributor or viewer.
core-validation-failed-space-name-mismatch = Type the space's name exactly.
core-validation-failed-space-no-changes = Provide a name, slug, about, visibility, joining_role, adders, agent_ok or agent_role.
core-validation-failed-space-personal-adders = Spaces in a person's own org don't choose who adds people.
core-validation-failed-space-personal-visibility = Spaces in a person's own org don't have visibility.
core-validation-failed-space-slug = Use 1 to { $max } lowercase ASCII letters, digits or hyphens, starting and ending with a letter or digit, other than { $reserved } or the shape of an ID.
core-validation-failed-space-slug-required = Give a slug: the name has no letters or digits to make one.
core-validation-failed-space-visibility = Use open or private.
core-validation-failed-tenant-slug = Use 1 to { $max } lowercase ASCII letters, digits or hyphens, starting and ending with a letter or digit.
core-validation-failed-tenant-slug-reserved = This tenant slug is reserved.
core-validation-failed-too-many-chars = Must be at most { $max } characters.
person-id-taken = Person ID is already in use
person-not-found = Person not found
space-not-archived = Only an archived space can be deleted.
    .title = Space is active
