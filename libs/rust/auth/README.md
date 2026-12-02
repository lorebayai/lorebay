# lorebay-auth

`lorebay-auth` holds the identity ports, `AccountStore`, `SignInMethod`,
`SignUpPolicy`, `BotCheck` and `TokenVerifier`, with their defaults, the
`AccountInbound` operations, its state, routes, jobs and create migrations.

## Usage

Run from the repository root:

```bash
moon run libs/rust/auth:format libs/rust/auth:lint libs/rust/auth:build
```
