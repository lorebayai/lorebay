# lorebay-problem

`lorebay-problem` is the crate for the problem details (RFC 9457) that every
route answers an error with. A `Problem` pairs an `ErrorCode` with
occurrence-specific details and any invalid input fields. Its
`ProblemDocument` is the response body and includes the CLI exit code when
the router requests it. `ProblemDetails`, `FieldError` and JSON body rejection
helpers support each transport's error map; `ProblemDetails` responds as
`application/problem+json`.

## Usage

Run from the repository root:

```bash
moon run libs/rust/problem:format libs/rust/problem:lint libs/rust/problem:build libs/rust/problem:integration
```
