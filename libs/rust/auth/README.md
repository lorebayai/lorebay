# lorebay-auth

`lorebay-auth` handles accounts, sign-in, OAuth, key rotation, jobs and routes.
`AccountStore` holds Host sign-ins; `UsersFileAccounts` supplies OSS passwords.
`AccountInbound` applies account, email, session, second-step and deletion
writes and events. `default_account_store` supplies database accounts.
`default_sign_in_methods` gives password/device grants; `default_sign_up_policy`
uses `identity.sign_up`. `change_allowlist_in` stores keyed address hashes.
`state(&Parts)` needs `TokenVerifier`, `SignUpPolicy` and `Settings`.

| Entry | Contract |
| --- | --- |
| `openapi()` | Documents contract routes. |
| `routes()` | `GET /namespaces` for people (CLI on Public, browser on Internal; Personal first, then orgs by join time and ID, with Core waiting counts), and `POST /namespaces/{namespace}/people` (direct add, which from an agent asks its person to approve, or `setup_link`+`revision`, `spaces`). |
| `session_routes()` | Internal refresh, username acceptance and sign-in attempts, requiring a key. |
| `setup_link_routes(state)` | Internal reads and confirm requests under `sign_in`. Original codes read signed out. Confirm codes work once for that account within `sign_in.advanced.links.confirm` while the setup link lives. |
| `server_account_routes()` | `POST /server/accounts/{account}/setup-links` resets a sign-in; a Host gates it by `server_settings`. |
| `create_session_route()` | Internal `POST /me/sessions` for `password`/`hosted`/`recovery`/`email_link`. Email-link confirmation verifies the address and starts a browser session. Database recovery consumes its emailed code once and returns the reference and original deadline; it is never a fresh sign-in. Hosted sign-in reuses a live session or records an outside bearer; under `recovery`, `password_route()` (Internal `PATCH /me/password`) takes the reference its first use records. Verification exposes immutable `Verified.qualifying_sign_in` from password sign-in or the issuer's first-use claims. Session and identity routes mount on both listeners (`/me/sessions`, `/me/identities`). |
| `recovery_link_route()` / `recovery_link_state_route()` / `email_change_state_route()` / `confirm_email_change_route()` | Internal `POST /me/recovery-links` sends a one-time link only to a live account's confirmed address, with the same answer and response window of `min(database.write_time, quick_request_timeout / 2)` for every address. `POST /me/recovery-links/state` reports whether a recovery code is `live` (with its address and account ID) or `ended` without consuming it. Database recovery requires an `AccountMail` sender; the server binds it only where the notifier offers Security email. Database email changes from Profile need a browser, a fresh sign-in and an `Idempotency-Key`; signed-out `POST /me/email-changes/state` reads the link's `new_address` without consuming it, and `POST /me/email-changes/confirm` consumes the new address's link before applying it. |
| `create_account_route()` / `delete_account_route()` | Internal `POST /me/account` creates an unconfirmed database account where an email sender and policy allow it; a live setup link starts a session at once. `confirmation_link_route()` resends its confirmation. `BotCheckConfig` selects Turnstile or hCaptcha; `bot_check_route()` verifies tokens for hosted flows. `DELETE /me/account` mounts on both listeners behind `account_deletion` (browser: 422 preview without `confirm`, starts deletion once with `confirm` and fresh sign-in; CLI: 202 `waiting` step-up hand-off). |
| `consent_request_routes()` | Internal browser-only. |
| `link_routes()` | Both Web API listeners under `short_links`. |
| `consent_decision_route()` | Browser-only at `/namespaces/{namespace}/sign-ins`, separately gated. |
| `token_verifier(&Parts)` | `Database`, `DatabaseConnection`, `Arc<Identity>` and `Arc<dyn Clock>`, plus `AgentSignInTimers`, `Released` and `Arc<dyn CallerPolicy>`. It checks local token kinds, audiences and bound tenant. `Identity` matches `identity.issuers` token issuer, subject and session ID to a linked account and live recorded session. |
| Personal tokens | Personal tokens use `POST /namespaces/{namespace}/tokens`, the combined tokens and CLI-sign-ins list, and `POST /namespaces/{namespace}/tokens/{token}/revoke`. Creation needs a fresh person sign-in; secrets are shown once and only their hash is stored. The verifier takes the tenant from the stored row, and pauses tokens while `tokens` is unreleased. Hosts register `personal_token_consumer` to stop scoped tokens on membership departure or space deletion in the same write. |
| `cli_sign_in_routes()` | Internal `GET`/`POST` device approval at `/me/device-requests/{user_code}`. |
| `cli_step_routes()` | `/me/cli-steps` for CLI bearers under `cli_sign_in`. Step decisions use web freshness; polling records confirmation once without issuing credentials. |
| `oauth_routes(state)` | Root OAuth/metadata; reads apps' client metadata documents unless `identity.client_metadata_documents` is off. |
| `change_org_person_in` / `change_org_person_checked_in` | Share PATCH authorization and change name/role in a Host write, retaining its caller channel. The checked form also runs the Host's check under its locks and returns the facts before the change. |
| `create_setup_link` / `setup_link_address` | Give/renew org links, with codes only on creation, and build their URLs. |
| `create_setup_link_in_transaction` / `accept_setup_link_in_transaction` | Run one Core entry on the Host's bounded transaction. Each use calls the Host's `SetupLinkUsedCallback`. |
| `give_setup_link` | Gives a link inside a request kind's people-changing effect, committing with its decision. |
| `read_setup_link_in` / `read_setup_link_by_confirm_code_in` | Read in that transaction. `end_setup_links_in` ends unused address-bound links. A link may add its person to spaces; `accepted_spaces_in` lists those joined. `normalized_address` and `keyed_hash` share the server's address keys. |
| `create_org` / `create_org_in_write` | Own the org/admin/optional-space write; the latter takes a Host's `Write`. Both retain required `NewOrg.channel` on creation events. Commit joint rows through `finish_write`, or roll back on error. |
| `add_org_person` | Adds/restores as admin. |
| `invite_org_person` | Checks admin/policy under lock; adds existing accounts in all modes and provisions new ones without setup links (`closed` refuses). Provider calls run outside transactions. |
| `person_control_operations(&Parts)` | People change/removal approvals. |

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
address rate limit at password/hosted sign-in. Refresh tokens rotate, bar
runs': a retry on its route within `refresh_reuse` returns the successor; later
reuse, or none within `browser_idle` or `cli_idle`, ends the sign-in. CLI
sign-ins record use in steps and retain `ended_at` and `end_reason` (erasures
delete them); writes: `CreateCliSignIn` (device), `DeleteCliSignIn` (by ID).
OAuth exchange creates an unnamed connection, within the `agents` caps.
Verified-caller writes claim and replay `Idempotency-Key`. Sign-in and refresh
check only its format; a sign-in failure report counts once per key in an hour.
`claim_fresh_write` takes IDs from the authenticated caller and claims the account's key first. Return a committed receipt after route authorization, without one-time secrets.
First execution locks the live sign-in through the write; stale refusals roll
back. At zero, a browser signs in with its challenge and same key within
`sign_in.advanced.step`; CLI commands confirm in a browser at any window.
`FreshClaim::Run` records pending provider work in its transaction and settles
it once on retry.
Joins name agents per tenant/sponsor; more agents or connections need sponsor consent. Link and session bindings are independent
of Core membership. Connections keep first/last use, saved after the check at most
every `use_saved_every`; a failed save never fails a call. `AgentSignInTimers`
holds when a sign-in is flagged, disconnected and hidden. Activity resets
inactivity; endings keep first reason/actor/time. Orgs retain departed sponsors'
history, purged with a tenant; expired tokens too answer `agent_sign_in.ended`.
Past `ended_shown_for`: reads/disconnects 404, unexpired tokens 401, no rows.
`retention_rules(&Settings)` deletes ended `agent_sign_in` rows with dependents,
ended or long-unused sessions with history, idle devices, expired setup links
and their confirms at the `history` times, and attempt keys after 1h.
Replaced setup codes answer `setup_link.ended`. `add_run` adds a run's sign-in.
`remove_expired_credentials` / `SignInCleanupJob` skip deleted tenants, end
idle/expired CLI sign-ins and delete expired codes, account links, handoffs,
device requests, history and unused clients via `LibraryState::finish_write`.
`change_profile` writes name, username and time zone. The `account_changes` job syncs active people's names and usernames. `delete_account` refuses sign-ins at commit and, when configured, confirms its start in the erasure journal before returning success. If confirmation fails, a retry of the helper while the local account row exists confirms the same entry; HTTP calls after commit are refused as a deleted account. The purge job retries outstanding appends. Register `account_purge_functions(event_log)` with the server's event consumers and `tenant_purge_functions()` before erasure journal replay. Replay resumes cleanup of restored accounts. `preview_delete_tenant` gives counts and host rules. `delete_org_tenant_in_write` deletes an org inside a Host write and returns its erasure record for journaling after commit.
`previous_account_addresses_in` batch-reads redacted verified predecessors; `notification_accounts_in`, `notification_tenant_links_in`, `deleting_accounts_in`, `account_time_zones_in`, `account_languages_in`, `personal_namespaces_in` and `account_email_states_in` batch-read notification recipients, zones, languages, namespaces and redacted email verification states (`account_ids_page_in` and `lock_live_accounts_key_share_in` support keyset backfill); `account_identities_in` reads linked issuer and subject pairs in the supplied snapshot; `agent_names_in` and `sign_in_names_in` batch-read agent, agent sign-in tool and person sign-in device names.
Notification retention removes fully applied previous addresses; deletion erases them. First assignments set `had_previous_address: false`. Credential checks precede tenant refusals, mapped to 404 `not_found.generic`.


## Usage

```bash
moon run libs/rust/auth:format libs/rust/auth:lint libs/rust/auth:build libs/rust/auth:integration libs/rust/auth:integration-postgres
```
