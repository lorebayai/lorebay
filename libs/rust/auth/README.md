# lorebay-auth

`lorebay-auth` holds the identity ports, `AccountStore`, `SignInMethod`,
`SignUpPolicy`, `BotCheck` and `TokenVerifier` (with defaults for the first
four), the `AccountInbound` operations, its state, routes, jobs and create
migrations.
It also owns `UsersFileAccounts`, ES256 token signing with the key stored in
the database and served at `GET <api base>/oauth/jwks`, sign-in rules and
OAuth.
`AccountStore` takes each call's optional request credential, reports
`Option<FlowMode>` (`None` when a flow is not offered), `SecondStep`
(`Off`, `Passed`, `Required`), and `AccountFeature::SetupLinks`, and shares
`AccountStoreError::SetupLinksNotOffered` (`409 setup_link.not_offered`).
`default_account_store` returns `NoAccounts` (`check_password` answers
`Ok(None)`, `flow_mode` answers `None`, `second_step` answers `Off`), and
`default_sign_in_methods` returns password and device-code methods.

A host assembles `AuthState` through `state(&Parts)`, which reports missing
parts. `profile_routes()` exports `GET /me/profile` behind `profile`.
`routes()` exports API routes without a prefix; `session_routes()`
exports browser session routes (`POST /me/sessions`) for the Internal
listener; `cli_sign_in_routes()` exports Internal-only device approval routes
(`GET`/`POST /me/device-requests/{user_code}`) behind the `cli_sign_in`
surface; `oauth_routes()` exports the root OAuth and authorization metadata
routes. Converted auth routes and `VerifiedCaller` answer contract problems
without the `data` envelope. `ConsentPages` supplies the authorization page;
the default returns 501.
`token_verifier(&Parts)` requires `Database`, `DatabaseConnection`,
`Arc<Identity>` and `Arc<dyn Clock>` in `Parts` and checks local access tokens
of all three kinds, reporting each token's audiences and bound tenant.
`state(&Parts)` requires `Arc<dyn TokenVerifier>` in `Parts`.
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
no space roles. Removal keeps the
account, personal namespace and link. Join and restoration selection holds
the account share lock (`FOR SHARE`), and removal holds the account key-share
lock (`FOR KEY SHARE`), before Core's person-write tenant lock through commit.
Callers carry the account's linked person in the tenant and a kind derived from
account ownership. Account-bound request processing takes the account's
key-share lock, the live tenant's key-share lock and the caller's
link share lock before credential row locks and mutations, including replay
revocation.
Device requests without an account remain global; exchange rechecks their
binding under the request lock. CLI sign-ins bind their tenant, linked person,
`Lorebay CLI` device name and `last_used_at` across password and device flows;
agent authorization codes and agent sign-ins also bind their tenant, and refresh
keeps those bindings. Browser session creation locks the
account `FOR NO KEY UPDATE`, inserts a `session` row and upserts the `device`
row under `CreateSession` with `WriteScope::Account`, leaving existing
sessions live and resetting only the source address rate limit on commit.
Browser refresh tokens rotate on `/v1/sign-in/refresh`, end the session on
replay across refresh endpoints, and fail after 400 days unused. CLI sign-ins
advance hourly `last_used_at` in bounded writes and fail after 90 days unused.
`retention_rules` deletes sessions unused for 430 days or ended for 30 days
(with their refresh history) and devices unused for 400 days.
`remove_expired_credentials` and `SignInCleanupJob` delete expired codes,
CLI and agent sign-ins, device requests, replaced refresh history and unused
OAuth clients in batches through Core's `finish_write` using the host's
`Clock` and `LibraryState`, locking each live tenant or owning account first
and skipping deleted tenants. `change_profile` updates an account's name and
personal username in one bounded write and records a profile change; the
leased `account_changes` job applies it to each tenant where the account has an
active person, one write per tenant, resuming from the last tenant finished,
and restarts when a newer change commits. `delete_account` starts a deletion
that ends the account's sessions and refuses its sign-ins at once; the
per-org job removes the person from each org, deletes the Personal namespace
(freeing the username) and then the account, erasing their scope keys and
journaling each erasure. `delete_org_tenant` deletes an org, erases its scope
key, ends its sign-ins and journals the erasure. The device decision commits
through `finish_write` as `CreateCliSignIn`. Auth and OAuth preserve typed
tenant refusals as `not_found.generic` with HTTP 404 after validating
credentials.

## Usage

Run from the repository root:

```bash
moon run libs/rust/auth:format libs/rust/auth:lint libs/rust/auth:build
moon run libs/rust/auth:integration
moon run libs/rust/auth:integration-postgres  # requires Docker
```
