# lorebay-problem

`lorebay-problem` provides problem details (RFC 9457). `Problem` carries an
`ErrorCode`; `ProblemDocument` is its JSON body and includes the CLI exit
code when the router requests it. Its invalid fields use `detail`. The
existing API routes answer with `ProblemDetails` and `FieldError`, whose
field errors use `message`. The JSON body rejection helpers produce these
field errors.

## Usage

Run from the repository root:

```bash
moon run libs/rust/problem:format libs/rust/problem:lint libs/rust/problem:build libs/rust/problem:integration
```
