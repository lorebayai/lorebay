# Web API

**Applies to:** Lorebay Cloud and self-hosted.

Every HTTP endpoint for scripts and programs that talk to Lorebay
directly, with authentication, scope, status codes, and header rules.
For error codes, problem fields, and stable IDs, see
[Exact rules, codes and errors](../agent-builders/rules.md).

Check the address in your browser: **lorebay.ai** is Lorebay Cloud;
any other address is a company or self-hosted server.

## On Lorebay Cloud (lorebay.ai)

Call endpoints marked **Public** under your Lorebay Cloud API base
(for example, `/api/v1/openapi.json`). Endpoints marked **Internal**
are for self-hosted server internals and are not exposed on Lorebay
Cloud.

## On a company or self-hosted server

Endpoints marked **Public** are mounted under `bases.api` (which
defaults to `<web>/api`, so `/v1/openapi.json` is served at
`/api/v1/openapi.json`). Endpoints marked **Internal** (such as
`POST /v1/me/sessions` and `/openapi.json`) are mounted directly at
the Internal listener root.

Default endpoints enabled in `lorebayd`: **290** (239 public, 51 internal).
Conditional endpoints (disabled by default): **1** (labeled in Notes with their prerequisite surface or host-provided capability).

Endpoints requiring `Bearer` expect `Authorization: Bearer <token>`.
Most write requests accept optional `Idempotency-Key` (UUIDv7) and
`Idempotency-Item`; operations that require or forbid these headers are
called out in Notes. Errors return `application/problem+json`.

## Sections

- [Server metadata](#server-metadata) (3)
- [Account and sign-in](#account-and-sign-in) (36)
- [People and namespace administration](#people-and-namespace-administration) (6)
- [Agents and sign-ins](#agents-and-sign-ins) (24)
- [Namespaces and spaces](#namespaces-and-spaces) (45)
- [Goals](#goals) (37)
- [Tasks](#tasks) (25)
- [Files and previews](#files-and-previews) (20)
- [Knowledge](#knowledge) (25)
- [Personal context](#personal-context) (7)
- [Requests](#requests) (21)
- [Comments](#comments) (21)
- [Pins](#pins) (5)
- [Inbox and notifications](#inbox-and-notifications) (5)
- [Audit](#audit) (1)
- [Exports](#exports) (4)
- [Live updates](#live-updates) (4)
- [Other](#other) (2)

## Server metadata

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/discovery` | `get_discovery` | None | Public | 200 | — |
| `GET` | `/v1/openapi.json` | `get_openapi` | None | Public | 200, 501 | — |
| `GET` | `/v1/skill` | `get_skill` | None | Public | 200 | — |

## Account and sign-in

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `POST` | `/v1/me/account` | `create_account` | None | Internal | 201, 400, 403, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `DELETE` | `/v1/me/account` | `delete_account` | Bearer | Public | 200, 202, 400, 401, 402, 403, 409, 413, 415, 422, 500, 501, 503 | `Idempotency-Key` required when confirming deletion |
| `POST` | `/v1/me/account/confirmation-links` | `resend_confirmation` | None | Internal | 200, 400, 413, 415, 422, 429, 500, 501, 503 | — |
| `GET` | `/v1/me/appearance` | `get_appearance` | Bearer | Internal | 200, 401, 403, 404, 500, 503 | — |
| `PATCH` | `/v1/me/appearance` | `change_appearance` | Bearer | Internal | 200, 400, 401, 402, 403, 404, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/me/bot-checks` | `verify_bot_check` | None | Internal | 200, 400, 413, 415, 422, 501, 503 | — |
| `POST` | `/v1/me/cli-steps` | `start_cli_step` | Bearer | Public | 200, 400, 401, 403, 404, 413, 415, 422, 429 | — |
| `GET` | `/v1/me/cli-steps/{id}` | `poll_cli_step` | Bearer | Public | 200, 401, 403, 404 | — |
| `GET` | `/v1/me/device-requests/{user_code}` | `create_cli_sign_in` | Bearer | Internal | 200, 401, 402, 403, 404, 409, 429, 500, 501, 503 | — |
| `POST` | `/v1/me/device-requests/{user_code}` | `create_cli_sign_in_decide` | Bearer | Internal | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/me/email-changes/confirm` | `confirm_email_change` | None | Internal | 200, 400, 404, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/me/email-changes/state` | `read_email_change_state` | None | Internal | 200, 400, 404, 413, 415, 422, 500, 501, 503 | — |
| `GET` | `/v1/me/identities` | `list_identities` | Bearer | Public | 200, 401, 403, 500, 501, 503 | — |
| `POST` | `/v1/me/identities` | `add_identity` | Bearer | Public | 401, 403, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/me/identities/{identity}` | `remove_identity` | Bearer | Public | 401, 403, 422, 500, 501, 503 | — |
| `GET` | `/v1/me/notification-settings` | `get_notification_settings` | Bearer | Public | 200, 401, 403, 404, 500, 501, 503 | — |
| `PATCH` | `/v1/me/notification-settings` | `change_notification_settings` | Bearer or none (`unsubscribe_token` only) | Public | 200, 400, 401, 402, 403, 404, 413, 415, 422, 500, 501, 503 | — |
| `PATCH` | `/v1/me/password` | `change_password` | Bearer or setup code in body | Internal | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | Required `Idempotency-Key` |
| `GET` | `/v1/me/profile` | `get_profile` | Bearer | Public | 200, 401, 403, 404, 500, 501, 503 | — |
| `PATCH` | `/v1/me/profile` | `change_profile` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | `Idempotency-Key` required when changing email (with database accounts and email changes enabled) |
| `POST` | `/v1/me/recovery-links` | `create_recovery_link` | None | Internal | 200, 400, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/me/recovery-links/state` | `read_recovery_link_state` | None | Internal | 200, 400, 413, 415, 422, 500, 501, 503 | — |
| `GET` | `/v1/me/sessions` | `list_sessions` | Bearer | Public | 200, 401, 403, 422, 500, 501, 503 | — |
| `POST` | `/v1/me/sessions` | `create_session` | None (password/email_link/recovery) or Bearer (hosted) | Internal | 200, 201, 400, 401, 403, 404, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/me/sessions/refresh` | `refresh_session` | None | Internal | 200, 400, 401, 413, 415, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/me/sessions/{session}` | `delete_session` | Bearer | Public | 200, 401, 402, 403, 404, 409, 422, 500, 501, 503 | — |
| `GET` | `/v1/me/setup-links/by-code` | `get_setup_link_by_code` | None (original code) or Bearer (confirm code) | Internal | 200, 401, 402, 403, 404, 409, 422, 500, 501, 503 | — |
| `POST` | `/v1/me/setup-links/{link}/confirm-links` | `create_confirm_link` | Bearer | Internal | 200, 400, 401, 402, 403, 404, 408, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/me/sign-in-attempts` | `record_sign_in_attempt` | None | Internal | 200, 400, 413, 415, 422, 429, 500, 501, 503 | Required `Idempotency-Key`; forbids `Idempotency-Item` |
| `GET` | `/v1/me/sign-in-requests/authorize` | `get_sign_in_request` | Bearer | Internal | 200, 401, 403, 404, 422, 429, 500, 501, 503 | — |
| `GET` | `/v1/me/sign-in-requests/{request}` | `get_hand_off_request` | Bearer | Internal | 200, 403, 409 | — |
| `POST` | `/v1/me/username/accept` | `accept_username` | Bearer | Internal | 200, 400, 401, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/step-ups` | `create_step_up` | Bearer | Internal | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | Accepts recent browser proof under `sign_in.fresh_for` (default `1h`). `Idempotency-Key` required for accounts without a password. |
| `GET` | `/v1/namespaces/{namespace}/tokens` | `list_tokens` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/tokens` | `create_token` | Bearer | Public | 201, 202, 401, 403, 409, 422, 501 | — |
| `DELETE` | `/v1/sign-in` | `log_out` | Bearer | Public | 200, 401, 422, 503 | — |

## People and namespace administration

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `DELETE` | `/v1/namespaces/{namespace}/cli-sign-ins/{cli_sign_in}` | `delete_cli_sign_in` | Bearer | Public | 200, 401, 402, 403, 404, 409, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/people` | `list_people` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/people` | `add_person` | Bearer | Public | 200, 201, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `PATCH` | `/v1/namespaces/{namespace}/people/{person}` | `change_person` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/people/{person}` | `remove_person` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | `Idempotency-Key` required when a fresh sign-in is required |
| `POST` | `/v1/server/accounts/{account}/setup-links` | `create_setup_link` | Bearer | Public | 201, 401, 403, 404, 409, 422, 501, 503 | Required `Idempotency-Key` |

## Agents and sign-ins

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/agents` | `list_agents` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/agents/{agent}` | `get_agent` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/agents/{agent}/arrivals` | `list_arrivals` | Bearer | Public | 200, 401, 403, 404, 422 | — |
| `POST` | `/v1/namespaces/{namespace}/agents/{agent}/decline` | `decline_agent` | Bearer | Public | 200, 403, 404, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/agents/{agent}/disconnect` | `disconnect_agent` | Bearer | Public | 200, 202, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/agents/{agent}/ok` | `ok_agent` | Bearer | Public | 200, 202, 403, 404, 409, 422, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/agents/{agent}/prompt` | `get_agent_prompt` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/agents/{agent}/runs` | `add_run` | Bearer | Public | 201, 401, 402, 403, 404, 422, 429, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/agents/{agent}/session-start` | `get_agent_session_start` | Bearer | Public | 200, 403, 404, 422 | — |
| `GET` | `/v1/namespaces/{namespace}/agents/{agent}/sign-ins` | `list_agent_sign_ins` | Bearer | Public | 200, 403, 404, 422 | — |
| `POST` | `/v1/namespaces/{namespace}/join` | `join_org` | Bearer | Public | 200, 201, 202, 403, 404, 422, 501 | Conditional (`web_api`, host-provided `AccountJoinPrompt`) |
| `GET` | `/v1/namespaces/{namespace}/join-prompt` | `get_account_join_prompt` | Bearer | Public | 200, 403, 422 | — |
| `GET` | `/v1/namespaces/{namespace}/links/{token}` | `get_link` | Bearer | Public | 200, 404 | — |
| `GET` | `/v1/namespaces/{namespace}/session-start` | `get_session_start` | Bearer | Public | 200, 403, 404, 422 | — |
| `GET` | `/v1/namespaces/{namespace}/sign-ins` | `list_sign_ins` | Bearer | Public | 200 | — |
| `POST` | `/v1/namespaces/{namespace}/sign-ins` | `create_sign_in` | Bearer | Internal | 200, 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/sign-ins/current/claim-renewals` | `renew_claim` | Bearer | Public | 200, 400, 401, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/sign-ins/current/renewal-token` | `mint_renewal_token` | Bearer | Public | 200, 400, 401, 403, 404, 413, 415, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/sign-ins/{sign_in}` | `get_agent_sign_in` | Bearer | Public | 200 | — |
| `POST` | `/v1/namespaces/{namespace}/sign-ins/{sign_in}/disconnect` | `disconnect_sign_in` | Bearer | Public | 200, 202, 404, 409, 422, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/agents/{agent}` | `remove_agent` | Bearer | Public | 200, 202, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/join` | `join_space` | Bearer | Public | 200, 202, 400, 402, 403, 404, 409, 422, 429, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/join-as-owner` | `join_space_as_owner` | Bearer | Public | 200, 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/join-prompt` | `get_join_prompt` | Bearer | Public | 200, 403, 422 | — |

## Namespaces and spaces

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces` | `list_namespaces` | Bearer | Public | 200, 400, 401, 402, 403, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}` | `get_namespace` | Bearer | Public | 200, 401, 402, 403, 404, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/feed` | `list_feed` | Bearer | Public | 200, 400, 401, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/feed/mutes` | `list_mutes` | Bearer | Public | 200, 400, 401, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/feed/mutes` | `add_mute` | Bearer | Public | 200, 201, 400, 401, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/feed/mutes/{mute}` | `remove_mute` | Bearer | Public | 200, 401, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/figures/agent-spend` | `get_agent_spend_figure` | Bearer | Public | 200, 400, 401, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/figures/returned-failed` | `get_returned_failed_figure` | Bearer | Public | 200, 400, 401, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/figures/{figure}` | `get_figure` | Bearer | Public | 200, 401, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/home/layout` | `get_home_layout` | Bearer | Internal | 200, 403, 404, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/home/layout` | `create_home_layout` | Bearer | Internal | 200, 201, 403, 404, 501 | — |
| `PATCH` | `/v1/namespaces/{namespace}/home/layout` | `change_home_layout` | Bearer | Internal | 200, 403, 404, 409, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/home/layout/restore` | `restore_home_layout` | Bearer | Internal | 200, 403, 404, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/home/opens` | `add_home_open` | Bearer | Internal | 200, 403, 404, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/home/suggestions/{suggestion}/hide` | `hide_home_suggestion` | Bearer | Internal | 200, 403, 404, 422, 501 | — |
| `PATCH` | `/v1/namespaces/{namespace}/home/template` | `change_home_template` | Bearer | Internal | 200, 403, 404, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/mark-seen` | `mark_seen` | Bearer | Internal | 200, 403, 404, 422, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/search` | `search_records` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces` | `list_spaces` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces` | `create_space` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}` | `get_space` | Bearer | Public | 200, 401, 402, 403, 404, 500, 501, 503 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}` | `change_space` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}` | `delete_space` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/archive` | `archive_space` | Bearer | Public | 200, 202, 403, 404, 409, 422, 429, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/layout` | `get_space_layout` | Bearer | Internal | 200, 403, 404, 422, 501 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/layout` | `change_space_layout` | Bearer | Internal | 200, 403, 404, 409, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/layout/restore` | `restore_space_layout` | Bearer | Internal | 200, 403, 404, 409, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/leave` | `leave_space` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/mark-seen` | `mark_space_seen` | Bearer | Internal | 200, 403, 404, 422, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/members` | `list_members` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/members` | `add_member` | Bearer | Public | 200, 201, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/members/{member}` | `change_member` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/members/{member}` | `remove_member` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/restore` | `restore_space` | Bearer | Public | 200, 403, 404, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/rotate-join-code` | `rotate_join_code` | Bearer | Public | 200, 202, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/setup-card/hide` | `hide_setup_card` | Bearer | Internal | 200, 403, 404, 409, 422, 501 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}` | `get_suggestion` | Bearer | Public | 200, 404, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/address` | `address_suggestion` | Bearer | Public | 200, 403, 404, 409, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/correct` | `correct_suggestion` | Bearer | Public | 201, 403, 404, 409, 422, 429, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/decline` | `decline_suggestion` | Bearer | Public | 200, 403, 404, 409, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/read-back` | `read_back_suggestion` | Bearer | Public | 200, 403, 404, 409, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/withdraw` | `withdraw_suggestion` | Bearer | Public | 200, 403, 404, 409, 501 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/template` | `change_space_template` | Bearer | Internal | 200, 403, 404, 409, 422, 501 | — |
| `GET` | `/v1/namespaces/{namespace}/views/{view}` | `get_view_choice` | Bearer | Internal | 200, 403, 404, 422, 501 | — |
| `PATCH` | `/v1/namespaces/{namespace}/views/{view}` | `change_view_choice` | Bearer | Internal | 200, 403, 404, 422, 501 | — |

## Goals

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/goals` | `list_namespace_goals` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/goals` | `list_goals` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals` | `set_goal` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/propose` | `propose_goal` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}` | `get_goal` | Bearer | Public | 200, 400, 401, 402, 403, 404, 500, 501, 503 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}` | `change_goal` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/accept` | `accept_goal` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/ack` | `ack_goal` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/answer` | `answer_goal` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/approve` | `approve_goal` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/ask-sponsor` | `ask_goal_sponsor` | Bearer | Public | 201, 400, 401, 403, 404, 409, 413, 415, 422, 500, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/bearings` | `get_goal_bearings` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/bind` | `bind_goal` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/block` | `block_goal` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/changes` | `propose_goal_change` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/checks/{check}/findings` | `add_finding` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/confirm` | `confirm_goal` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/dead-ends` | `get_goal_dead_ends` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/decline` | `decline_goal` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/done-condition` | `get_goal_done_condition` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/drop` | `drop_goal` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/edit-review` | `review_goal_edits` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/gates` | `change_goal_gates` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/history` | `get_goal_history` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/join` | `join_goal` | Bearer | Public | 200, 401, 402, 403, 404, 409, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/make-standing` | `make_goal_standing` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/not-yet` | `not_yet_goal` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/offer` | `offer_goal` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/outline` | `get_goal_outline` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/plan/revisions` | `revise_plan` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/pursue` | `pursue_goal` | Bearer | Public | 200, 401, 402, 403, 404, 409, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/release` | `release_goal` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/reopen` | `reopen_goal` | Bearer | Public | 200, 401, 402, 403, 404, 409, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/rounds` | `add_round` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/spend-reports` | `add_spend_report` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/suggestions` | `suggest_goal` | Bearer | Public | 201, 403, 404, 409, 422, 429, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/updates` | `add_goal_update` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |

## Tasks

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/tasks` | `list_tasks` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks` | `create_task` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/outcomes` | `list_task_outcomes` | Bearer | Public | 200, 400, 401, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}` | `get_task` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | `stepped_in` beside `result`: addressed suggestions and person-decided answers; shared-channel sign-ins receive generic notices |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}` | `change_task` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/accept` | `accept_task` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/ask-sponsor` | `ask_sponsor` | Bearer | Public | 201, 400, 401, 403, 404, 409, 413, 415, 422, 500, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/blockers/{blocker}` | `remove_task_blocker` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel` | `cancel_task` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/checkpoints` | `add_checkpoint` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim` | `claim_task` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/decline` | `decline_task` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish` | `finish_task` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/history` | `get_task_history` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/link` | `link_file` | Bearer | Public | 200, 201, 400, 401, 402, 403, 404, 408, 409, 413, 415, 422, 429, 500, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/not-me` | `not_me_task` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/offer` | `offer_task` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline` | `get_task_outline` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/return` | `return_task` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/review` | `review_task` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/suggestions` | `suggest_task` | Bearer | Public | 201, 403, 409, 422, 429, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/upload` | `upload_file` | Bearer | Public | 201, 400, 401, 402, 403, 404, 408, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/verified/{item}/verify` | `verify_task` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/tasks` | `list_namespace_tasks` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/tasks/{task}` | `get_namespace_task` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | `stepped_in` beside `result`: addressed suggestions and person-decided answers; shared-channel sign-ins receive generic notices |

## Files and previews

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/files` | `list_namespace_files` | Bearer | Public | 200, 400, 401, 403, 404, 422, 500, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/preview-grants` | `issue_preview_grants` | Bearer | Internal | 200, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/preview-grants/renewals` | `renew_preview_grants` | Bearer | Internal | 200, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files` | `list_space_files` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files/storage` | `get_file_storage` | Bearer | Public | 200, 401, 402, 403, 404, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files/tasks` | `list_space_file_tasks` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/files/versions` | `trim_file_versions` | Bearer | Public | 200, 202, 403, 404, 409, 422, 501 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files/versions/trim` | `read_file_trim` | Bearer | Public | 200, 401, 403, 404, 409, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}` | `get_space_file` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}` | `remove_file` | Bearer | Public | 200, 400, 401, 403, 404, 409, 422, 500 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/compare` | `get_file_compare` | Bearer | Public | 200, 400, 401, 403, 404, 422, 500, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/content` | `get_file_url` | Bearer | Public | 200, 206, 400, 401, 402, 403, 404, 408, 409, 413, 415, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/report` | `report_file` | Bearer | Public | 200, 400, 401, 403, 404, 409, 422, 500 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/restore` | `restore_file` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 422, 500, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload` | `upload_file_content` | Bearer (for a person's store, from the sign-in that started it); an agent's upload address key also works for parts and progress | Public | 200, 201, 400, 401, 402, 403, 404, 408, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}` | `delete_file_version` | Bearer | Public | 200, 202, 403, 404, 409, 422, 501 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview` | `get_file_preview` | Bearer | Internal | 200, 401, 402, 403, 404, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/listing` | `get_file_preview_listing` | Bearer | Internal | 200, 401, 402, 403, 404, 409, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/text` | `get_file_preview_text` | Bearer | Internal | 200, 401, 402, 403, 404, 409, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/withdraw-report` | `withdraw_report` | Bearer | Public | 200, 400, 401, 403, 404, 409, 422, 500 | — |

## Knowledge

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge` | `list_knowledge` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge` | `write_knowledge` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/health` | `get_knowledge_health` | Bearer | Public | 200, 400, 401, 402, 403, 404, 405, 409, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/health/reads` | `get_knowledge_reads` | Bearer | Public | 200, 400, 401, 402, 403, 404, 405, 409, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals` | `list_knowledge_proposals` | Bearer | Public | 200, 400, 401, 402, 403, 404, 405, 409, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve` | `approve_knowledge` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline` | `decline_knowledge` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/dismiss` | `dismiss_knowledge` | Bearer | Public | 200, 202, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/text` | `erase_knowledge_proposal` | Bearer | Public | 200, 202, 403, 404, 409, 422 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/view` | `view_knowledge` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/propose` | `propose_knowledge` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/rules` | `list_knowledge_rules` | Bearer | Public | 200, 400, 401, 402, 403, 404, 405, 409, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}` | `get_knowledge` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}` | `edit_knowledge` | Bearer | Public | 200, 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}` | `remove_knowledge` | Bearer | Public | 200, 201, 400, 401, 402, 403, 404, 409, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/attach` | `attach_knowledge` | Bearer | Public | 201, 403, 404, 409, 413, 422 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history` | `get_knowledge_history` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history` | `erase_knowledge` | Bearer | Public | 200, 202, 403, 404, 422 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/move` | `move_knowledge` | Bearer | Public | 200, 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/not-me` | `not_me_knowledge` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/restore` | `restore_knowledge` | Bearer | Public | 200, 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/review-date` | `review_date_knowledge` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/rule` | `rule_knowledge` | Bearer | Public | 200, 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/up-to-date` | `up_to_date_knowledge` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/versions/{version}` | `erase_knowledge_version` | Bearer | Public | 200, 202, 403, 404, 422 | — |

## Personal context

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/personal-context` | `get_personal_context` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/personal-context` | `set_personal_context` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | Forbids `Idempotency-Item` |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/personal-context` | `delete_personal_context` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | Forbids `Idempotency-Item` |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals` | `propose_personal_context` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | Forbids `Idempotency-Item` |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/approve` | `approve_personal_context_proposal` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | Forbids `Idempotency-Item` |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/decline` | `decline_personal_context_proposal` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | Forbids `Idempotency-Item` |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/personal-context/propose` | `propose_knowledge_from_personal_context` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | Forbids `Idempotency-Item` |

## Requests

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/requests` | `list_waiting_requests` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/requests/ask-approval` | `ask_approval_in_namespace` | Bearer | Public | 202 | — |
| `GET` | `/v1/namespaces/{namespace}/requests/{request}` | `get_namespace_request` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/requests/{request}/answer` | `answer_namespace_request` | Bearer | Public | 200, 202, 400, 401, 403, 404, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/requests/{request}/approve` | `approve_namespace_request` | Bearer | Public | 200, 202, 400, 401, 403, 404, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/requests/{request}/decline` | `decline_namespace_request` | Bearer | Public | 200, 202, 400, 401, 403, 404, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/requests/{request}/hand-off` | `hand_off_namespace_request` | Bearer | Public | 200, 400, 401, 403, 404, 409, 413, 415, 422, 500, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/requests/{request}/withdraw` | `withdraw_namespace_request` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/requests` | `list_requests` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/ask` | `ask_question` | Bearer | Public | 201, 400, 401, 403, 404, 409, 422, 429, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/ask-approval` | `ask_approval` | Bearer | Public | 201, 202, 400, 401, 403, 404, 409, 422, 429, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}` | `get_request` | Bearer | Public | 200, 400, 401, 402, 403, 404, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/answer` | `answer_request` | Bearer | Public | 200, 202, 400, 401, 403, 404, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/approve` | `approve_request` | Bearer | Public | 200, 202, 400, 401, 403, 404, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/decline` | `decline_request` | Bearer | Public | 200, 202, 400, 401, 403, 404, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/hand-off` | `hand_off_request` | Bearer | Public | 200, 400, 401, 403, 404, 409, 413, 415, 422, 500, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/not-me` | `not_me_request` | Bearer | Public | 200, 400, 401, 403, 404, 409, 422, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/reassign` | `reassign_request` | Bearer | Public | 200, 400, 401, 403, 404, 409, 413, 415, 422, 500, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions` | `list_request_revisions` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions` | `revise_request` | Bearer | Public | 201, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/withdraw` | `withdraw_request` | Bearer | Public | 200, 400, 401, 402, 403, 404, 409, 413, 415, 422, 429, 500, 501, 503 | — |

## Comments

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments` | `list_file_comments` | Bearer | Public | 200, 401, 403, 404, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments` | `add_file_comment` | Bearer | Public | 201, 401, 403, 404, 409, 422, 501 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}` | `edit_file_comment` | Bearer | Public | 200, 401, 403, 404, 409, 422, 501 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}` | `delete_file_comment` | Bearer | Public | 200, 401, 403, 404, 409, 422, 501 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}/text` | `remove_file_comment` | Bearer | Public | 200, 401, 403, 404, 422, 501 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments` | `list_proposal_comments` | Bearer | Public | 200, 401, 403, 404, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments` | `add_proposal_comment` | Bearer | Public | 201, 401, 403, 404, 409, 422, 501 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}` | `edit_proposal_comment` | Bearer | Public | 200, 401, 403, 404, 409, 422, 501 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}` | `delete_proposal_comment` | Bearer | Public | 200, 401, 403, 404, 409, 422, 501 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}/text` | `remove_proposal_comment` | Bearer | Public | 200, 401, 403, 404, 422, 501 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments` | `list_entry_comments` | Bearer | Public | 200, 401, 403, 404, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments` | `add_entry_comment` | Bearer | Public | 201, 401, 403, 404, 409, 422, 501 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}` | `edit_entry_comment` | Bearer | Public | 200, 401, 403, 404, 409, 422, 501 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}` | `delete_entry_comment` | Bearer | Public | 200, 401, 403, 404, 409, 422, 501 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}/text` | `remove_entry_comment` | Bearer | Public | 200, 401, 403, 404, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/comments` | `refuse_request_comments` | Bearer | Public | 401, 403, 404, 422, 501 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments` | `list_result_comments` | Bearer | Public | 200, 401, 403, 404, 422, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments` | `add_result_comment` | Bearer | Public | 201, 401, 403, 404, 409, 422, 501 | — |
| `PATCH` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}` | `edit_result_comment` | Bearer | Public | 200, 401, 403, 404, 409, 422, 501 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}` | `delete_result_comment` | Bearer | Public | 200, 401, 403, 404, 409, 422, 501 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}/text` | `remove_result_comment` | Bearer | Public | 200, 401, 403, 404, 422, 501 | — |

## Pins

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `PATCH` | `/v1/namespaces/{namespace}/home/pins` | `change_home_pins` | Bearer | Internal | 200, 403, 404, 409, 422, 501 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/pins` | `list_pins` | Bearer | Public | 200, 400, 401, 403, 404, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/pins` | `add_pin` | Bearer | Public | 201, 400, 401, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |
| `DELETE` | `/v1/namespaces/{namespace}/spaces/{space}/pins/{record}` | `remove_pin` | Bearer | Public | 200, 401, 403, 404, 409, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/spaces/{space}/pins/{record}/move` | `move_pin` | Bearer | Public | 200, 400, 401, 403, 404, 409, 413, 415, 422, 500, 501, 503 | — |

## Inbox and notifications

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/inbox` | `list_inbox` | Bearer | Public | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/inbox/counts` | `get_inbox_counts` | Bearer | Internal | 200, 401, 402, 403, 404, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/inbox/mark-read` | `mark_inbox_read` | Bearer | Internal | 200, 400, 401, 402, 403, 404, 413, 415, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/inbox/{update}` | `get_inbox_update` | Bearer | Public | 200, 401, 402, 403, 404, 422, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/since-you-looked` | `get_since_you_looked` | Bearer | Internal | 200, 401, 403, 404, 422, 501 | — |

## Audit

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/audit-events` | `list_audit_events` | Bearer | Public | 200, 400, 401, 402, 403, 404, 405, 422, 500, 501, 503 | — |

## Exports

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/exports` | `get_export_by_scope` | Bearer | Public | 200, 400, 401, 402, 403, 404, 408, 413, 415, 422, 500, 501, 503 | — |
| `POST` | `/v1/namespaces/{namespace}/exports` | `create_export` | Bearer | Public | 201, 400, 401, 402, 403, 404, 408, 409, 413, 415, 422, 500, 501, 503 | Required `Idempotency-Key` |
| `GET` | `/v1/namespaces/{namespace}/exports/{export}` | `get_export` | Bearer | Public | 200, 400, 401, 402, 403, 404, 408, 413, 415, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/exports/{export}/content` | `get_export_content` | Bearer | Public | 200, 206, 400, 401, 402, 403, 404, 408, 409, 410, 413, 415, 500, 501, 503 | — |

## Live updates

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/v1/namespaces/{namespace}/changes` | `namespace_changes` | Bearer | Internal | 200, 400, 401, 402, 403, 404, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/changes` | `space_changes` | Bearer | Internal | 200, 400, 401, 402, 403, 404, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/viewers` | `task_viewers` | Bearer | Internal | 200, 401, 402, 403, 404, 500, 501, 503 | — |
| `GET` | `/v1/namespaces/{namespace}/spaces/{space}/viewers` | `space_viewers` | Bearer | Internal | 200, 400, 401, 402, 403, 404, 422, 500, 501, 503 | — |

## Other

| Method | Path | Operation | Auth | Scope | Statuses | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `POST` | `/v1/namespaces/{namespace}/tokens/{token}/revoke` | `revoke_token` | Bearer | Public | 200, 202, 401, 403, 404, 409, 501 | — |
| `POST` | `/v1/namespaces/{namespace}/write-keys/{write_key}/outcome` | `write_key_outcome` | Bearer | Public | 200, 401, 403, 404, 422, 500, 503 | — |
