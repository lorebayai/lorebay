# lorebay-problem

`lorebay-problem` provides problem details (RFC 9457). `Problem` carries an
`ErrorCode`; `ProblemDocument` is its JSON body and includes the CLI exit
code when the router requests it. Its invalid fields use `detail`.
`Problem` and `ProblemDocument` support an optional ordered confirmation
preview of text lines or records with operation-defined fields. The JSON body
omits `preview` for `None` and emits `[]` for `Some(vec![])`.

## Usage

Hosts can add their own JSON fields to a problem or refusal with
`.members(ProblemMembers::try_from(map)?)`. A reserved top-level name returns
`ReservedProblemMember` even when the response would omit that field.
`Problem::document` writes the fields beside the standard problem fields.
A confirmation preview nests them in its refusal item's `members` object.

Run from the repository root:

```bash
moon run libs/rust/problem:format libs/rust/problem:lint libs/rust/problem:build libs/rust/problem:integration
```
