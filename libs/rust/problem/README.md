# lorebay-problem

`lorebay-problem` provides problem details (RFC 9457). `Problem` carries an
`ErrorCode`; `ProblemDocument` is its JSON body and includes the CLI exit
code when the router requests it. Its invalid fields use `detail`.
`Problem` and `ProblemDocument` support an optional ordered confirmation
preview of text lines or records with operation-defined fields. The JSON body
omits `preview` for `None` and emits `[]` for `Some(vec![])`.

## Usage

Run from the repository root:

```bash
moon run libs/rust/problem:format libs/rust/problem:lint libs/rust/problem:build libs/rust/problem:integration
```
