# lorebay-auth

`lorebay-auth` holds the identity ports, `AccountStore`, `SignInMethod`,
`SignUpPolicy`, `BotCheck` and `TokenVerifier`, with their defaults, the
`AccountInbound` operations, its state, routes, jobs and create migrations.
It also owns the users-file store, token signing, sign-in rules and OAuth.

A host assembles `AuthState` through `state(&Parts)`, which reports missing
parts. `routes()` exports API routes without a prefix; `oauth_routes()`
exports the root OAuth and authorization metadata routes. `ConsentPages`
lets a host supply its authorization and device verification pages. The
default returns 501 when no page is provided. `caller_resolver(&Parts, Surface)`
accepts agent sign-ins for `MCP_SURFACE` and person or agent sign-ins for
`WEB_API_SURFACE`, and rejects unknown surfaces. `sync_people` calls the
host's tenant bootstrap before synchronizing its users snapshot.

## Usage

Run from the repository root:

```bash
moon run libs/rust/auth:format libs/rust/auth:lint libs/rust/auth:build
```
