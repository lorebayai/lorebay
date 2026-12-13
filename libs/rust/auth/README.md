# lorebay-auth

`lorebay-auth` provides account ports, sign-in, OAuth, ES256 signing, routes,
jobs and migrations. `AccountStore` implements the Host's sign-in methods;
`UsersFileAccounts` supplies the OSS password adapter. `AccountInbound` handles
account creation, email, deletion and events in-process. `default_account_store`
offers no sign-in; `default_sign_in_methods` exports password and device grants.
`default_sign_up_policy` uses `identity.sign_up`, and `change_allowlist_in`
stores keyed address hashes. `state(&Parts)` needs `TokenVerifier` and
`SignUpPolicy`. `profile_routes()` serves `GET /me/profile` behind `profile`.
`openapi()` documents contract routes. `routes()` serves `GET /namespaces` for
people (CLI on Public, browser on Internal; Personal first, then orgs by join
time and ID, with Core waiting counts) and `POST /namespaces/{namespace}/people`
(`setup_link`+`revision`; email/code). `session_routes()` exports Internal `POST
/me/username/accept`, `POST /me/sessions`, `GET /me/setup-links/by-code` behind
`sign_in` (`?code=` needs no caller). Session `method` is `password` or
`hosted`. Hosted sign-in returns a live recorded session or creates one from an
outside bearer token. First use needs the earliest timed `amr` entry or
`auth_time` within the past 24 hours or up to 60 seconds ahead.
`consent_request_routes()` exports Internal-only consent reads;
`consent_decision_route()` supplies their POST at
`/namespaces/{namespace}/sign-ins`, separately gated from connection reads.
`cli_sign_in_routes()` serves Internal `GET`/`POST` device approval at
`/me/device-requests/{user_code}` behind `cli_sign_in`. `oauth_routes()` serves
root OAuth/metadata. Converted auth routes and `VerifiedCaller` answer contract
problems without `data`. Web serves consent at `<web base>/oauth/authorize`.

`create_setup_link` renews 72h org links, records `CreateSetupLink` and gives a
code only for new links; `setup_link_address` builds their URL. `create_org`
makes an org, admin and optional first space in one write. `add_org_person` adds
or restores accounts as an admin. `invite_org_person` checks admin and policy
under lock, adds existing accounts in all modes and provisions new ones without
setup links (`closed` refuses); provider calls run outside transactions.
`token_verifier(&Parts)` needs `Database`, `DatabaseConnection`, `Arc<Identity>`
and `Arc<dyn Clock>`, plus `AgentSignInTimers`. It checks local token kinds,
audiences and bound tenant. `Identity` matches `identity.issuers` token issuer,
subject and session ID to a linked account and live recorded session.
`caller_resolver(&Parts, Surface)` needs `TokenVerifier`, `Bases`, `AgentSignInTimers`,
`DatabaseConnection` and `OrgTenant` (or `Identity`); `verify_web_api_bearer`
checks Web API tokens without a tenant. Tokens need the API base for
`WEB_API_SURFACE` or MCP base for `MCP_SURFACE` (agents only). Browser tokens
are Internal-only.

`UsersFileAccounts` implements `AccountStore` password checks; `apply` syncs
users via `UsersFileAccountMap`, creating account, map row, Personal namespace,
person and link in one write. First joins use the current profile as `member`;
rejoins keep ID, name and first-added time, update username and restore no space
roles; removal keeps account, namespace and link. Joins/rejoins take account
`FOR SHARE`, removal `FOR KEY SHARE`, holding it and Core's tenant lock through
`finish_write`. Callers carry their linked tenant person and a kind from account
ownership. Account-bound calls take account and live-tenant key-share locks and
a link share lock before credential locks and writes, including replay
revocation. Unbound device requests are global. Exchange rechecks binding under
their lock. Only the device grant issues CLI sign-ins, binding tenant, person,
`Lorebay CLI` and `last_used_at` (with bound `namespace` slug). Agent OAuth
registration keeps `software_id`, `software_version`, `software_statement` and
`posts`, derives a vendor mark (`verified` by `redirect_origins`, `declared` by
`software_id`, or `self_described`), exposes them on consent and connection
history under `GET /v1/namespaces/{namespace}/sign-ins`, and snapshots them with
`posts_source` (`tool` or `person`) onto `agent_sign_in` at exchange. Agent
sign-ins keep their bindings on refresh. Browser session creation takes `FOR NO
KEY UPDATE` on the account, writes the session and device as account-scoped
`CreateSession`, keeping existing sessions live, and resets the address rate
limit on password sign-in commit. Browser, CLI and agent refresh tokens rotate:
a 10 s retry across refresh endpoints returns the successor; later reuse ends
the sign-in (400 d browser, 90 d CLI unused). CLI sign-ins record `last_used_at`
hourly and retain `ended_at` and `end_reason` (erasures delete them); device
decisions write via `CreateCliSignIn`.

OAuth exchange creates an unnamed tool connection. Agent joins name an identity
within its tenant and sponsor; additional agents or connections need sponsor
consent. Confirmed links and session bindings are independent of Core
memberships. Connections record exact first/last use; configured unused and
ending intervals default to 45/90 days. Activity resets the cycle. Endings keep
their first reason, actor and time; retries never revive them. Surviving orgs
retain departed sponsors' history; tenant deletion purges it.

`retention_rules` deletes sessions unused for 430 days or ended for 30 days with
history, devices unused for 400 days and setup links 30 days past expiry.
Replaced codes answer `setup_link.ended`. `remove_expired_credentials` and
`SignInCleanupJob` end idle/expired CLI sign-ins (retaining rows) and delete
expired codes, consent handoffs, device requests, history and unused clients via
`finish_write` using host `Clock` and `LibraryState`, skipping deleted tenants.

`change_profile` records name/personal username in one bounded write. Leased
`account_changes` propagates it to active people per tenant, resuming after the
last finished tenant or restarting on a newer change. `delete_account` ends
sessions and refuses sign-ins at once. Its per-org job removes each org
membership, deletes the Personal namespace and account, frees the username and
journals both scope-key erasures. `delete_org_tenant` deletes the org, ends
sign-ins and journals scope-key erasure. Auth and OAuth check credentials before
mapping tenant refusals to HTTP 404 `not_found.generic`.

## Usage

```bash
moon run libs/rust/auth:format libs/rust/auth:lint libs/rust/auth:build
moon run libs/rust/auth:integration
moon run libs/rust/auth:integration-postgres  # requires Docker
```
