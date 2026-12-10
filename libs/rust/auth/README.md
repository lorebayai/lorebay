# lorebay-auth

`lorebay-auth` provides identity ports, `AccountInbound`, `UsersFileAccounts`,
auth state, routes, jobs and migrations for hosts. It owns sign-in, OAuth and
ES256 token signing. The database holds the signing key, and
`GET <api base>/oauth/jwks` serves the public key.
`AccountStore` takes each call's optional request credential, reports
`Option<FlowMode>` (`None` when a flow is not offered), `SecondStep`
(`Off`, `Passed`, `Required`), and `AccountFeature::SetupLinks`, and shares
`AccountStoreError::SetupLinksNotOffered` (`409 setup_link.not_offered`).
`default_account_store` returns `NoAccounts` (`check_password` answers
`Ok(None)`, `flow_mode` answers `None`, and `second_step` answers `Off`).
`default_sign_in_methods` returns password and device-code methods.
`default_sign_up_policy` returns `ConfiguredSignUp` using `identity.sign_up`.
`change_allowlist_in` adds/removes Sign-up allowlist addresses as keyed hashes.

`AccountInbound::new(state)` lets an adapter for an outside identity platform
run `ensure_account`, `change_account_email`, `delete_account_sessions`,
`add_account_event` and `get_sign_up_policy` in process as the server.
`state(&Parts)` assembles `AuthState` and requires `Arc<dyn TokenVerifier>`
and `Arc<dyn SignUpPolicy>`, reporting missing parts.
`profile_routes()` exports `GET /me/profile` behind `profile`. `routes()`
exports API routes without a prefix. `session_routes()` exports Internal
`POST /me/username/accept` and `POST /me/sessions`. Session `method` is
`password` or `hosted`. Hosted sign-in returns a live recorded session or
creates one from an outside bearer token. First use needs the earliest timed
`amr` entry or `auth_time` within the past 24 hours or up to 60 seconds ahead.
`consent_routes()` exports Internal-only consent read and decision routes.
`cli_sign_in_routes()` exports Internal device approval (`GET` and `POST`
`/me/device-requests/{user_code}`) behind `cli_sign_in`. `oauth_routes()`
exports root OAuth and authorization metadata routes. Converted auth routes
and `VerifiedCaller` answer contract problems without the `data` envelope.
`ConsentPages` supplies the authorization page and defaults to 501.
`token_verifier(&Parts)` requires `Database`, `DatabaseConnection`,
`Arc<Identity>` and `Arc<dyn Clock>` in `Parts`. It checks local access tokens
of all three kinds and reports their audiences and bound tenant. `Identity`
checks tokens from `identity.issuers`. Their issuer, subject and session ID
must match a linked account and live recorded session.
`caller_resolver(&Parts, Surface)` requires `Arc<dyn TokenVerifier>`, `Bases`,
`DatabaseConnection` and `OrgTenant` (or `Arc<Identity>`) in `Parts`; it takes
a token only when its audiences hold the surface's base (the API base for
`WEB_API_SURFACE`, the MCP base for `MCP_SURFACE`), and takes a browser
session's token on the Internal listener only. `UsersFileAccounts` implements
`AccountStore` (password verification only) and `apply(&state, org_tenant_id)`
syncs users through a Host-supplied `UsersFileAccountMap`. Each new name gets
an account, map row and personal namespace (slug equal to the username), with
its person and account link, in one write before the org join. Each person
change and its membership and credential effects commit together through Core's
`finish_write`, forwarding the complete operation records.

User synchronization joins, restores and removes org people through each
account's link. A first join links a new person as `member` initialized from
the account's current profile values; rejoining keeps the linked person's ID,
name and first-added time, takes the account's current username and restores
no space roles. Removal keeps the account, personal namespace and link.
Join and restoration take `FOR SHARE` on the account. Removal takes
`FOR KEY SHARE`. Both hold it and Core's subsequent tenant lock through commit.
Callers carry the account's linked person in the tenant and a kind derived from
account ownership. Account-bound request processing takes the account's
key-share lock, the live tenant's key-share lock and the caller's
link share lock before credential row locks and mutations, including replay
revocation.
Device requests without an account remain global. Exchange rechecks binding
under the request lock. CLI sign-ins bind their tenant, linked person,
`Lorebay CLI` device name and `last_used_at` across password and device flows.
Agent codes and sign-ins also bind their tenant. Refresh keeps those bindings.
Browser session creation locks the account `FOR NO KEY UPDATE` and writes the
session and device under account-scoped `CreateSession`. Existing sessions
stay live. Password sign-in resets the source address rate limit on commit.
Browser refresh tokens rotate on `/v1/sign-in/refresh`, end the session on
replay across refresh endpoints, and fail after 400 days unused. CLI sign-ins
advance hourly `last_used_at` in bounded writes and fail after 90 days unused.
`retention_rules` deletes sessions unused for 430 days or ended for 30 days
(with their refresh history), devices unused for 400 days, and setup links
30 days after expiry.
`remove_expired_credentials` and `SignInCleanupJob` delete expired codes,
CLI and agent sign-ins, device requests, replaced refresh history and unused
OAuth clients in batches through Core's `finish_write` using the host's
`Clock` and `LibraryState`, locking each live tenant or owning account first
and skipping deleted tenants. `change_profile` updates an account's name and
personal username in one bounded write and records a profile change; the
leased `account_changes` job applies it to each tenant where the account has an
active person, one write per tenant, resuming from the last tenant finished,
and restarts when a newer change commits. `delete_account` ends sessions and
refuses sign-ins at once. The per-org job removes the person from each org,
then deletes the Personal namespace and account, freeing the username and
journaling both scope-key erasures. `delete_org_tenant` deletes the org,
ends its sign-ins and journals its scope-key erasure. Device decisions commit
through `finish_write` as `CreateCliSignIn`. Auth and OAuth map typed tenant
refusals to HTTP 404 `not_found.generic` after checking credentials.

## Usage

Run from the repository root:

```bash
moon run libs/rust/auth:format libs/rust/auth:lint libs/rust/auth:build
moon run libs/rust/auth:integration
moon run libs/rust/auth:integration-postgres  # requires Docker
```
