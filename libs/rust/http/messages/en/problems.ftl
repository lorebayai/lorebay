# The refusals lorebay-http answers, and the titles of its codes.

auth-unauthorized =
    .title = Unauthorized
caller-browser-only = This runs only in a browser signed in to { $host }.
    .title = Browser only
idempotency-in-progress = A request with this Idempotency-Key is still running. Try again in a moment.
    .title = Idempotency request in progress
idempotency-key-expired = This Idempotency-Key is more than { $kept } old. Send the request with a new key.
    .title = Idempotency key expired
idempotency-key-reused = This Idempotency-Key was used for a different request. Send the new request with a new key.
    .title = Idempotency key reused
idempotency-not-recorded = This call was not recorded. Send it again with a new key.
    .title = Call not recorded
not-found-generic = This route doesn't exist.
    .title = Not found
# A notice about the caller, then what was refused.
notice-then-refusal = { $notice } { $detail }
request-timeout = The call took too long to arrive. Try again.
    .title = Request timeout
# Both forms keep the English sentence; another language words them apart.
request-too-many-uploads =
    { $count ->
        [one] You have { $count } uploads open. Try again once one ends.
       *[other] You have { $count } uploads open. Try again once one ends.
    }
    .title = Too many uploads
server-feature-unsupported = This Lorebay server doesn't support { $feature }.
    .title = Feature unsupported
server-internal = Something went wrong on { $host }. Try again.
    .title = Internal error
server-timeout = { $host } is busy. Try again in a moment.
    .title = Server busy
validation-failed = Some values in this call aren't valid.
    .title = Validation failed
validation-failed-cursor = Send a cursor this list returned.
validation-failed-idempotency-item = Send the item's index as the Idempotency-Item.
validation-failed-idempotency-key = Send a UUIDv7 as the Idempotency-Key.
validation-failed-limit = Send a limit from 1 to { $largest }.
validation-failed-too-many-items = A bulk run registers at most 1,000 items a call.
validation-malformed = Lorebay couldn't read this call.
    .title = Malformed call
validation-method-not-allowed = { $path } doesn't take { $method }.
    .title = Method not allowed
validation-payload-too-large = This is larger than { $size }, the most this call takes.
    .title = Payload too large
validation-unsupported-media-type = This call doesn't take { $content_type }.
    .title = Unsupported media type
validation-unsupported-media-type-missing = This call doesn't take a body without a Content-Type.
validation-unsupported-media-type-unnamed = This call doesn't take this request's content type.
