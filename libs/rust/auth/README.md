# lorebay-auth

`lorebay-auth` provides identity ports, `AccountInbound`, `UsersFileAccounts`,
auth state, routes, jobs and migrations. It owns sign-in, OAuth and ES256
signing (keys stored in DB, public key at `GET <api base>/oauth/jwks`).
`AccountStore` takes an optional request credential and reports
`Option<FlowMode>`, `SecondStep` (`Off`, `Passed`, `Required`) and
`AccountFeature::SetupLinks`, sharing `AccountStoreError::SetupLinksNotOffered`
(`409 setup_link.not_offered`). `default_account_store` returns `NoAccounts`
with `Ok(None)` for `check_password`, `None` for `flow_mode` and `Off` for
`second_step`. `default_sign_in_methods` returns password and device-code
methods; `default_sign_up_policy` uses `identity.sign_up`; `change_allowlist_in`
stores allowlist addresses as keyed hashes. `AccountInbound::new(state)` runs
`ensure_account`, `change_account_email`, `delete_account_sessions`,
`add_account_event` and `get_sign_up_policy` in-process as the server.
`state(&Parts)` needs `TokenVerifier` and `SignUpPolicy` for `AuthState`.
`profile_routes()` serves `GET /me/profile` behind `profile`. `openapi()`
documents contract routes. `routes()` serves `GET /namespaces` for people (CLI
on Public, browser on Internal; Personal first, then orgs by join time and ID,
with Core waiting counts) and `POST /namespaces/{namespace}/people`
(`setup_link`+`revision`; email/code). `session_routes()` exports Internal
`POST /me/username/accept`, `POST /me/sessions`, `GET /me/setup-links/by-code`
behind `sign_in` (`?code=` needs no caller). Session `method` is `password` or
`hosted`. Hosted sign-in returns a live recorded session or creates one from an
outside bearer token. First use needs the earliest timed `amr` entry or
`auth_time` within the past 24 hours or up to 60 seconds ahead.
`consent_routes()` exports Internal-only consent read and decision routes.
`cli_sign_in_routes()` serves Internal `GET`/`POST` device approval at
`/me/device-requests/{user_code}` behind `cli_sign_in`. `oauth_routes()` serves
root OAuth/metadata. Converted auth routes and `VerifiedCaller` answer contract
problems without `data`. Web serves consent at `<web base>/oauth/authorize`.

`create_setup_link` gives or renews a live link by org and address (72 hours
by default) and records `CreateSetupLink`. Only new links return a code.
`setup_link_address` builds the web URL. In one Core write entry, `create_org`
creates the org with its creator as admin and owner of an optional first space.

`token_verifier(&Parts)` needs `Database`, `DatabaseConnection`, `Arc<Identity>`
and `Arc<dyn Clock>`. It checks all three local token kinds and reports their
audiences and bound tenant. `Identity` matches `identity.issuers` token issuer,
subject and session ID to a linked account and live recorded session.
`caller_resolver(&Parts, Surface)` needs `TokenVerifier`, `Bases`,
`DatabaseConnection` and `OrgTenant` (or `Identity`); `verify_web_api_bearer`
checks Web API tokens without a tenant. Tokens need the API base for
`WEB_API_SURFACE` or MCP base for `MCP_SURFACE` (agents only). Browser tokens
are Internal-only.

`UsersFileAccounts` implements `AccountStore` for password verification only.
`apply(&state, org_tenant_id)` syncs users via the Host's `UsersFileAccountMap`.
A new username gets an account, map row and personal namespace (username as
slug), person and link in one write before joining.
First joins use the current profile as `member`. Rejoins keep person ID,
name and first-added time, take the current username and restore no space
roles. Removal keeps account, personal namespace and link. Joins and rejoins
take `FOR SHARE` on the account, removal takes `FOR KEY SHARE`, and both hold
that and the subsequent Core tenant lock through commit. Core's `finish_write`
commits person, membership and credential effects with all operation records.

Callers carry their linked tenant person and a kind from account ownership.
Account-bound calls take account and live-tenant key-share locks and a link
share lock before credential locks and writes, including replay revocation.
Unbound device requests are global. Exchange rechecks binding under their lock.
Only the device grant issues CLI sign-ins, binding tenant, person,
`Lorebay CLI` and `last_used_at` (with bound `namespace` slug). Agent OAuth
registration keeps `software_id`, `software_version`, `software_statement` and
`posts`, derives a vendor mark (`verified` by `redirect_origins`, `declared` by
`software_id`, or `self_described`), exposes them on consent and
`GET /v1/namespaces/{namespace}/agents`, and snapshots them with `posts_source`
(`tool` or `person`) onto `agent_sign_in` at exchange. Agent sign-ins keep
their bindings on refresh. Browser session creation takes `FOR NO KEY UPDATE`
on the account, writes the session and device as account-scoped
`CreateSession`, keeping existing sessions live, and resets the address rate
limit on password sign-in commit. Browser, CLI and agent refresh tokens rotate:
a 10 s retry across refresh endpoints returns the successor; later reuse ends
the sign-in (400 d browser, 90 d CLI unused). CLI sign-ins record
`last_used_at` hourly and retain `ended_at` and `end_reason` (erasures delete
them); device decisions write via `CreateCliSignIn`.

`retention_rules` deletes sessions unused for 430 days or ended for 30 days
with history, devices unused for 400 days and setup links 30 days past expiry.
Replaced codes answer `setup_link.ended`. `remove_expired_credentials` and
`SignInCleanupJob` end idle/expired CLI sign-ins (retaining rows) and delete
expired codes, agents, device requests, history and unused clients via
`finish_write` using host `Clock` and `LibraryState`, skipping deleted tenants.

`change_profile` records a name and personal username change in one bounded
write. Leased `account_changes` applies it to active people, one write per
tenant, resuming after the last finished one or restarting on a newer change.
`delete_account` ends sessions and refuses sign-ins at once. The per-org job
removes the person from each org, then deletes the Personal namespace and
account, freeing the username and journaling both scope-key erasures.
`delete_org_tenant` deletes the org, ends sign-ins and journals its scope-key
erasure. Auth and OAuth check credentials before mapping typed tenant
refusals to HTTP 404 `not_found.generic`.

## Usage

```bash
moon run libs/rust/auth:format libs/rust/auth:lint libs/rust/auth:build
moon run libs/rust/auth:integration
moon run libs/rust/auth:integration-postgres  # requires Docker
```
