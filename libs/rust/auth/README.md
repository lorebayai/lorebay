# lorebay-auth

`lorebay-auth` handles accounts, sign-in, OAuth, ES256 (`rotate_signing_key`),
`signing_keys` job, routes and migrations. `AccountStore` holds Host sign-ins;
`UsersFileAccounts` supplies the OSS password adapter. `AccountInbound` handles
account creation, email, session ends, second-step passes, deletion and events in-process, with Host write forms for email, session ends, passes and events.
`default_account_store` provides database accounts; `default_sign_in_methods` exports password and device grants.
`default_sign_up_policy` uses `identity.sign_up`, and `change_allowlist_in`
stores keyed address hashes. `state(&Parts)` needs `TokenVerifier`,
`SignUpPolicy` and `Settings`. `profile_routes()` serves `profile` GET/PATCH; `appearance_routes()` serves `appearance` GET/PATCH.
`openapi()` documents contract routes. `routes()` serves `GET /namespaces` for
people (CLI on Public, browser on Internal; Personal first, then orgs by join
time and ID, with Core waiting counts) and `POST /namespaces/{namespace}/people`
(direct add, or `setup_link`+`revision`, `spaces`). `session_routes()` serves
Internal refresh, username acceptance and sign-in attempts, which require a key.
`setup_link_routes(state)` serves Internal reads and confirm requests under `sign_in`. Original codes read signed out.
Confirm codes work once for that account within 24h while the setup link lives. `server_account_routes()` serves `POST /server/accounts/{account}/setup-links`, which resets a sign-in; a Host gates it by `server_settings`. `create_session_route()` serves Internal `POST /me/sessions` for `password`/`hosted`.
`create_account_route()` serves Internal `POST /me/account`, which creates a database account and session from a live setup link. `BotCheckConfig` selects Turnstile or hCaptcha. `bot_check_route()` verifies tokens for hosted flows.
Hosted sign-in reuses a live session or records an outside bearer. First use needs timed `amr` or `auth_time` within 24h past or 60s ahead. Under `recovery`, a first use with `recovery_expires_at` records a recovery, whose reference `password_route()` (Internal `PATCH /me/password`) takes.
Session verification exposes the immutable `Verified.qualifying_sign_in` recorded at password sign-in or mapped from the issuer's first-use claims. Session and identity routes mount on both listeners (`/me/sessions`, `/me/identities`).
`consent_request_routes()` is Internal browser-only; `link_routes()` mounts
on both Web API listeners under `short_links`. `consent_decision_route()`
is browser-only at `/namespaces/{namespace}/sign-ins`, separately gated.
`cli_sign_in_routes()` serves Internal `GET`/`POST` device approval at
`/me/device-requests/{user_code}`. `cli_step_routes()` serves `/me/cli-steps` for CLI bearers under `cli_sign_in`. Step decisions use the web's freshness rule, and polling records the confirmation once without issuing credentials. `oauth_routes(state)` serves
root OAuth/metadata. An `https` client ID names the app's metadata document, read through `ClientDocumentSource` (`default_client_document_source` reaches public addresses only). Consent reads it again once it is 5 minutes old, the last good copy serves for up to a day while reads fail, and the first code exchange checks the redirect address against it. `identity.client_metadata_documents` switches this off.
Converted auth routes and `VerifiedCaller` answer contract
problems without `data`. Web serves consent at `<web base>/oauth/authorize`.
`org_role_in` and `org_members_in` read tenant roles and member address/deletion
state; `tenant_kind_in`, `account_people_in`, `person_identities_in` and
`account_address_in` read tenant kind, links, identities and verified emails; `account_language_in` reads what `Catalogs::pick` chooses from.
`change_org_person_in` shares PATCH authorization and changes name/role in a Host write, retaining its caller channel; `change_org_person_checked_in` also runs the Host's check under its locks and returns the facts before the change.
`create_setup_link` gives/renews 72h org links with codes only on creation; `setup_link_address` builds their URL.
`create_setup_link_in_transaction` and `accept_setup_link_in_transaction` run one Core entry on the Host's bounded transaction. Each use calls the Host's `SetupLinkUsedCallback`. `give_setup_link` gives one inside the effect of a request kind that changes people, to commit with the decision.
`read_setup_link_in` and `read_setup_link_by_confirm_code_in` read in that transaction. A link may add its person to spaces; `accepted_spaces_in` lists those joined. `normalized_address` and `keyed_hash` share the server's address keys.
`create_org` owns the org/admin/optional-space write and `create_org_in_write` takes a Host's `Write`. Both retain the required `NewOrg.channel` on creation events. Commit joint rows through `finish_write`, or roll back on error.
`add_org_person` adds/restores as admin. `invite_org_person` checks admin/policy
under lock, adds existing accounts in all modes, and provisions new ones without
setup links (`closed` refuses); provider calls run outside transactions.
`token_verifier(&Parts)` needs `Database`, `DatabaseConnection`, `Arc<Identity>`
and `Arc<dyn Clock>`, plus `AgentSignInTimers`. It checks local token kinds,
audiences and bound tenant. `Identity` matches `identity.issuers` token issuer, subject and session ID to a linked account and live recorded session.
`caller_resolver(&Parts, Surface)` needs `TokenVerifier`, `Bases`, `AgentSignInTimers`,
`DatabaseConnection`, `Arc<dyn Clock>` and `Identity`; `verify_web_api_bearer` checks Web API tokens without a tenant. Tokens need the API base for `WEB_API_SURFACE` or MCP base for `MCP_SURFACE` (agents only).
Browser tokens are Internal-only; where the store offers `second_step`, an unpassed one reaches only `SecondStepRoute` routes.

`UsersFileAccounts` implements `AccountStore` password checks; `apply` syncs
users via `UsersFileAccountMap`, creating account, map row, Personal namespace,
person and link in one write. First joins and rejoins take `admin` for an `add_admin` name, else `member`; each start promotes an active `add_admin` name through `change_person_with_role` and demotes no one;
rejoins keep ID and name, reset added time, update username and restore no space
roles; removal keeps account, namespace and link. Joins/rejoins take account
`FOR NO KEY UPDATE`, removal `FOR KEY SHARE`, holding account and tenant locks
through `finish_write`. Callers carry their tenant person and kind from account
ownership. Account-bound calls take account and live-tenant key-share locks and
a link share lock before credential locks and writes, including replay
revocation. Unbound device requests are global. Exchange rechecks binding under
their lock. Only the device grant issues CLI sign-ins, binding tenant, person,
trimmed `device_name` (1–100 characters, default
`Command line on an unnamed computer`), `last_used_at` and `namespace` slug. Agent OAuth keeps `software_id`, `software_version`, `software_statement` and
`posts`, derives a vendor mark (`verified` by `redirect_origins`, `declared` by
`software_id`, or `self_described`; a document's address counts as one more origin), exposes them on consent and connection
history under `GET /v1/namespaces/{namespace}/sign-ins`, and snapshots them with
`posts_source` (`tool` or `person`) onto `agent_sign_in` at exchange. Consent asks
for `posts` unless the tool declares `true`, or is `verified` and declares
`false`. Agent sign-ins keep their bindings on refresh. Browser session creation
takes `FOR NO KEY UPDATE` on the account, writes the session and device as
account-scoped `CreateSession`, keeping existing sessions live, and resets the
address rate limit at password/hosted sign-in. Refresh tokens rotate, bar runs':
a 10 s retry on the token's own route returns the successor; later reuse on any
refresh route ends the sign-in (400 d browser, 90 d CLI unused). CLI sign-ins
record `last_used_at` hourly and retain `ended_at` and `end_reason` (erasures
delete them); writes: `CreateCliSignIn` (device), `DeleteCliSignIn` (by ID).
OAuth exchange creates an unnamed connection with live per-account/tenant and hourly cross-tenant caps (`agent_sign_in_limit`: 25, `agent_sign_in_rate_limit`: 20).
Verified-caller writes claim and replay `Idempotency-Key`. Sign-in and refresh
check only its format; a sign-in failure report counts once per key in an hour.
`claim_fresh_write` takes IDs from the authenticated caller and claims the account's key first. Return a committed receipt after route authorization, without one-time secrets.
A first execution locks the live sign-in through the write. A stale refusal rolls back. At zero, a browser signs in with its challenge to take that action under the same key within 10 minutes. A CLI sign-in confirms the command in the browser at any window. A `FreshClaim::Run` that calls a provider records a pending operation in its transaction and settles it once on retry.
Joins name agents per tenant/sponsor; more agents or connections need sponsor consent. Link and session bindings are independent
of Core membership. Connections keep first/last use, saved after the check at most
every `agent_use_saved_every`; a failed save never fails a call. `AgentSignInTimers`
defaults unused, disconnect and retention to 45/90/30 days. Activity resets
inactivity; endings keep first reason/actor/time. Orgs retain departed sponsors'
history, purged with a tenant; expired tokens too answer `agent_sign_in.ended`.
Past `retention`: reads/disconnects 404, unexpired tokens 401, lists omit rows.
`retention_rules(&Settings)` deletes ended `agent_sign_in` rows with dependents,
ended or long-unused sessions with history, idle devices, expired setup links
and their confirms at the `history` times, and attempt keys after 1h.
Replaced setup codes answer `setup_link.ended`. `add_run` adds a run's sign-in.
`remove_expired_credentials` / `SignInCleanupJob` end idle/expired CLI sign-ins
and delete expired codes, handoffs, device requests, history and unused clients
via `finish_write` using `Clock` and `LibraryState`, skipping deleted tenants.
`change_profile` writes name, username and time zone. The `account_changes` job syncs active people's names and usernames. `delete_account` refuses sign-ins at commit and, when configured, confirms its start in the erasure journal before returning success. If confirmation fails, a retry while the local account row exists confirms the same entry. The purge job retries outstanding appends. Register `account_purge_functions(event_log)` with the server's event consumers and `tenant_purge_functions()` before erasure journal replay. Replay resumes cleanup of restored accounts. `preview_delete_tenant` gives counts and host rules. `delete_org_tenant_in_write` deletes an org inside a Host write and returns its erasure record for journaling after commit.
`previous_account_addresses_in` batch-reads redacted verified predecessors; `notification_accounts_in`, `notification_tenant_links_in`, `deleting_accounts_in`, `account_time_zones_in`, `account_languages_in`, `personal_namespaces_in` and `account_email_states_in` batch-read notification recipients, zones, languages, namespaces and redacted email verification states (`account_ids_page_in` and `lock_live_accounts_key_share_in` support keyset backfill); `account_identities_in` reads linked issuer and subject pairs in the supplied snapshot; `agent_names_in` and `sign_in_names_in` batch-read agent, agent sign-in tool and person sign-in device names.
Notification retention removes fully applied previous addresses; deletion erases them. First assignments set `had_previous_address: false`. Credential checks precede tenant refusals, mapped to 404 `not_found.generic`.

## Usage

```bash
moon run libs/rust/auth:format libs/rust/auth:lint libs/rust/auth:build libs/rust/auth:integration libs/rust/auth:integration-postgres
```
