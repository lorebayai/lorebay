# lorebay-auth

`lorebay-auth` provides identity ports, `AccountInbound`, `UsersFileAccounts`,
auth state, routes, jobs and migrations for hosts. It owns sign-in, OAuth and
ES256 signing. The database holds the signing key. `GET <api base>/oauth/jwks`
serves the public key. `AccountStore` takes an optional request credential
and reports `Option<FlowMode>` (`None` for an unavailable flow), `SecondStep`
(`Off`, `Passed`, `Required`) and `AccountFeature::SetupLinks`. It shares
`AccountStoreError::SetupLinksNotOffered` (`409 setup_link.not_offered`).
`default_account_store` returns `NoAccounts` with `Ok(None)` for
`check_password`, `None` for `flow_mode` and `Off` for `second_step`.
`default_sign_in_methods` returns password and device-code methods.
`default_sign_up_policy` returns `ConfiguredSignUp` using `identity.sign_up`.
`change_allowlist_in` adds/removes Sign-up allowlist addresses as keyed hashes.
An outside identity adapter uses `AccountInbound::new(state)` to run
`ensure_account`, `change_account_email`, `delete_account_sessions`,
`add_account_event` and `get_sign_up_policy` in-process as the server.
`state(&Parts)` assembles `AuthState` and reports missing parts, including
`Arc<dyn TokenVerifier>` and `Arc<dyn SignUpPolicy>`. `profile_routes()` serves
`GET /me/profile` behind `profile`. `openapi()` documents the contract routes.
Unprefixed `routes()` serves browser
`POST /namespaces/{namespace}/people` with `setup_link` and `revision`.
Addressed links need a verified address match. Addressless links need `code`.
`session_routes()` exports Internal `POST /me/username/accept`,
`POST /me/sessions` and `GET /me/setup-links/by-code` behind `sign_in`.
The by-code read takes `?code=` without a caller. Session `method` is
`password` or `hosted`. Hosted sign-in returns a live recorded session or
creates one from an outside bearer token. First use needs the earliest timed
`amr` entry or `auth_time` within the past 24 hours or up to 60 seconds ahead.
`consent_routes()` exports Internal-only consent read and decision routes.
`cli_sign_in_routes()` serves Internal `GET` and `POST` device approval at
`/me/device-requests/{user_code}` behind `cli_sign_in`. `oauth_routes()` serves
root OAuth and authorization metadata. Converted auth routes and
`VerifiedCaller` answer contract problems without the `data` envelope.
`ConsentPages` supplies the authorization page and defaults to 501.

`create_setup_link` gives or renews a live link by org and address (72 hours
by default) and records `CreateSetupLink`. Only new links return a code.
`setup_link_address` builds the web URL. In one Core write entry, `create_org`
creates the org with its creator as admin and owner of an optional first space.
`token_verifier(&Parts)` needs `Database`, `DatabaseConnection`, `Arc<Identity>`
and `Arc<dyn Clock>`. It checks all three local token kinds and reports their
audiences and bound tenant. `Identity` matches `identity.issuers` token issuer,
subject and session ID to a linked account and live recorded session.
`caller_resolver(&Parts, Surface)` requires `Arc<dyn TokenVerifier>`, `Bases`,
`DatabaseConnection` and `OrgTenant` (or `Arc<Identity>`) in `Parts`. Tokens
need the API base for `WEB_API_SURFACE` or the MCP base for `MCP_SURFACE` in
their audiences. Browser session tokens work on the Internal listener only.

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
CLI password and device sign-ins bind tenant, person, `Lorebay CLI` device
name and `last_used_at`. Agent codes and sign-ins bind tenant. Refresh keeps
the bindings. Browser session creation takes `FOR NO KEY UPDATE` on the
account and writes the session and device as account-scoped `CreateSession`,
keeping existing sessions live. Password sign-in resets the source address
rate limit on commit. Browser refresh tokens rotate on `/v1/sign-in/refresh`,
end sessions on replay across refresh endpoints and fail after 400 days
unused. CLI sign-ins advance `last_used_at` hourly in bounded writes and fail
after 90 days unused. Device decisions use `finish_write` as `CreateCliSignIn`.

`retention_rules` deletes sessions unused for 430 days or ended for 30 days
(with refresh history), devices unused for 400 days and setup links 30 days
after expiry. Replaced codes answer `setup_link.ended` while their rows remain.
`remove_expired_credentials` and `SignInCleanupJob` batch-delete expired codes,
CLI and agent sign-ins, device requests, replaced refresh history and unused
OAuth clients via Core's `finish_write` using host `Clock` and `LibraryState`.
Cleanup locks live tenants or owning accounts first and skips deleted tenants.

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

Run from the repository root.
```bash
moon run libs/rust/auth:format libs/rust/auth:lint libs/rust/auth:build
moon run libs/rust/auth:integration
moon run libs/rust/auth:integration-postgres  # requires Docker
```
