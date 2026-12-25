# The refusals lorebay-core words for Knowledge.

core-validation-failed-knowledge-display-name = Expected a display name without control characters or surrounding whitespace.
core-validation-failed-knowledge-key-shaped-name = Choose a path whose first level isn't shaped like an entry key, such as K-3, or an ID.
core-validation-failed-knowledge-multiple-lines = Must be one line.
core-validation-failed-knowledge-no-changes = Provide path, name, summary, content or rule.
core-validation-failed-knowledge-not-accepted = This field is not accepted.
core-validation-failed-knowledge-path = Expected nonempty path levels without dot levels, control characters or surrounding whitespace.
core-validation-failed-knowledge-path-change = Move an entry to change its path.
core-validation-failed-knowledge-rollback-version = Choose an existing content version to roll back to.
core-validation-failed-knowledge-target = Provide exactly one of path and key.
core-validation-failed-knowledge-too-many-chars =
    { $field ->
        [path] The path is { $actual } characters; the limit is { $limit }.
        [name] The name is { $actual } characters; the limit is { $limit }.
        [summary] The summary is { $actual } characters; the limit is { $limit }.
        [content] The body is { $actual } characters; the limit is { $limit }.
       *[rationale] The rationale is { $actual } characters; the limit is { $limit }.
    }
core-validation-failed-knowledge-version = Provide a positive version.
knowledge-name-taken = Knowledge name is already in use
knowledge-name-taken-deleted = Knowledge name is already in use by a deleted entry; roll it back instead
knowledge-not-found = Knowledge entry not found
knowledge-rules-limit-reached = This Rule needs { $needed }% of the Rules limit; { $left }% is left.
    .title = Rules limit reached
knowledge-version-changed = Knowledge entry changed since you opened it; version { $current_version } is in force.
    .title = Version changed
knowledge-version-not-found = Knowledge version not found
request-invalid-query-knowledge-filter = Provide either a valid prefix or a keyword of 1 to 200 characters without NUL bytes, not both.
