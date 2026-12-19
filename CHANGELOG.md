# Changelog

Lorebay's releases: the `lorebayd` server, the `lorebay` CLI and the agent
skill, tagged `v<version>`. The Library sections list the changes a Host
that depends on a crate under `libs/rust/` can observe.

## Unreleased

### Added

- Claude Code and Codex plugins add `/lorebay:status` / `$lorebay:status` to
  print the active session's agent, space, organization, server authority,
  applicable saved choice, and last Lorebay contact time without network calls
  or local state writes (also listed in `lorebay space join-prompt` connect
  steps), caching space and organization display names in `sessions.json`.
- Core Personal context read, direct save, and deletion operations
  (`lorebay_core::{get_personal_context, get_personal_context_with_selectors,
  set_personal_context, delete_personal_context,
  validate_personal_context_selectors}`), full-document multi-line secret and
  hidden-text sanitization (`lorebay_core::{sanitize_personal_context,
  RemovedTextKind, RemovedTextItem, SanitizedPersonalContext,
  PersonalContextTextError}`), `lorebay_core::PersonalContextError` problem
  mapping, synchronous post-commit erasure journaling via
  `lorebay_core::{PersonalContextJournal, LibraryState::finish_write_with_erasures}`
  (wired by `lorebay_server` and forwarded by `lorebay_auth`), and
  `lorebay_core::spaces::authorize_repeat` Personal context routing (enforcing
  caller access, caller kind, and Viewer read-only checks while allowing retries
  in archived or held spaces). **Breaking (Library):**
  `lorebay_core::WriteOperation` adds `ApprovePersonalContextProposal`,
  `DeclinePersonalContextProposal`, `DeletePersonalContext`,
  `ProposePersonalContext`, and `SetPersonalContext` (exhaustive enum, emitting
  zero events); `lorebay_core::WriteOutcome` adds `erasure_records:
  Vec<ErasureRecord>`; and `lorebay_core::LibraryInterfaces` adds
  `personal_context_erasure: Option<Arc<dyn PersonalContextJournal>>`.
- Core Personal context private proposal workflow, chat-agreement `proposal_id`
  matching, departure erasure, and backup-restore re-isolation
  (`lorebay_core::{propose_personal_context, approve_personal_context_proposal,
  decline_personal_context_proposal, ProposePersonalContextInput,
  ProposePersonalContextResult, DecidePersonalContextProposalInput,
  ApprovePersonalContextProposalResult, DeclinePersonalContextProposalResult,
  unjournaled_person_personal_context_erasures}`), pending-proposal hydration
  on human `get_personal_context` reads, O(1) owner and single-space revision
  erasures with `context_owner`/`context_revision` rotation on member removal,
  person departure, and restoration, unjournaled-entry lookup via
  `lorebay_storage::unjournaled_entries_for_tenant`, and commit-before-progress
  organization deletion journaling with pending-erasure retry in `lorebay_auth`.
- Internal `POST /v1/namespaces/{namespace}/inbox/mark-read`
  (`lorebay_notifications::inbox_routes()`, behind `inbox`) toggles single
  updates (`{ "update", "read" }`) or marks visible unread updates through an
  anchor in list order (`{ "through" }`) with idempotent replay (`marked` count)
  and `account.display_revision` bumps inside one transaction; exports
  `lorebay_auth::raise_display_revision_in` and `lorebay_core::inbox_scope_in`
  and adds transaction-aware defaults on `RecipientDirectory` (`release.inbox`
  remains off by default).
- **Breaking (schema & Library):** `account` adds
  `display_revision BIGINT NOT NULL DEFAULT 0` (recreate development databases
  when applying the create migration) and `lorebay_core::WriteOperation` adds
  `MarkInboxRead`.
- Stored files opened from a space's Files page, All files, or a task's Files
  tab, and recorded links opened from All files or sibling stepping, open in
  the space side panel at their file address (with Expand to the full page and
  Back / ✕ / Escape returning to the underlying page).
- Claude Code and Codex plugins add `/lorebay:choose [--agent <agent>]
  [--space <space>] [--folder]` / `$lorebay:choose` and
  `/lorebay:clear-choice [--folder]` / `$lorebay:clear-choice` to change or
  clear saved repository/folder choices (also listed in `lorebay space
  join-prompt` connect steps), verify choices read-only via `GET
  /v1/namespaces/{namespace}/session-start?check=true` before saving, honor
  manual `choices.json` edits, and ask which agent a multi-agent sign-in uses
  once two agents have worked in a repository until the user sets or confirms
  the covering choice.
- Claude Code and Codex plugins hold a session `Stop` once per uncheckpointed
  working task every 30 minutes (passing immediately when Lorebay is
  unreachable), and add a per-repository `/lorebay:stop-reminder [on|off]` /
  `$lorebay:stop-reminder [on|off]` command (also listed in `lorebay space
  join-prompt` connect steps).
- Serves `/[namespace]/settings/agents` for administrators (`manage_agents`),
  showing organization agents, live status and connection filters, disconnection
  reviews (naming sponsors and keeping the runtime line without a stop prompt
  for multi-agent or another sponsor's disconnection), and past resolved
  approval requests, and serves `/auth/connector/claude-app` and
  `/auth/connector/chatgpt` for any visitor with copyable setup values and
  instructions.
- **Breaking (schema):** `space_person` adds `context_owner`, `member` adds
  human-only `context_revision`, `idempotency_run` adds `erasure_entry_id`,
  storage `erasure_tombstones` and `purge_rows` checks allow
  `personal_context`, and `m20261201_06_create_knowledge` adds
  `space_personal_context` and `space_personal_context_proposal`. Recreate
  development databases.
- **Breaking (Library):** `lorebay_storage::ScopeKind` adds `PersonalContext`,
  `PurgeRequest` adds `part`, `ErasureRegistry::new` refuses
  `PersonalContext`, `RecordedOutcome` adds `erasure_entry_id`, and
  `FreshItem::record` refuses an erasure entry ID. Adds
  `ErasureRegistry::with_personal_context`,
  `lorebay_core::personal_context_purge_function`, and `PersonalContextScope`.
- A space's Files page now shows its latest results, opens All files
  (`?view=all`, `?task=`, and `?name=`) grouped by task with Download on
  stored file pages, renders recorded link cards at `.../files/F-<n>`, and
  serves signed-in file downloads through `/web/downloads/<id>`.
- Notification settings and signed-out unsubscribe over HTTP:
  `lorebay_notifications::settings_routes()` serves `GET` and `PATCH`
  `/v1/me/notification-settings` across both listeners (checking bearer
  authentication before `501 server.feature_unsupported` when email is not
  configured), supports idempotent atomic updates (`waiting_on_you`,
  `digest.frequency`, `digest.hour`, `digest.skip_quiet_days`), reflects
  configured `always_sent` categories, and accepts signed-out
  `{ "unsubscribe_token" }` requests (`422 notifications.unsubscribe_token_invalid`
  when unaccepted or when the server does not offer `Activity` email); exports
  `lorebay_auth::{PersonAccount, LiveAccountStatus, lock_notification_account_in,
  read_notification_account_in}` and `lorebay_notifications::DigestTimer`.
- **Breaking (Library):** `lorebay_notifications::state` now takes required
  `Parts` (`Config`, `Clock`, `Database`, `DigestTimer`, `LibraryState`,
  `Notifier`, `TypeRegistry`, `Released`) and returns `Result<NotificationsState>`,
  `NotificationsState` drops `Default` and adds required public fields (`clock`,
  `database`, `digest_timer`, `library`, `notifier`, `registry`, `released`,
  `unsubscribe_keys`), `lorebay_core::WriteOperation` adds
  `ChangeNotificationSettings` (exhaustive enum), `lorebay-server` enables
  the `notifications` and `unsubscribe` release surfaces by default, and
  `lorebay-server` reserves the `"notifications"` problem category for Core.
- Inbox read routes (`GET /v1/namespaces/{namespace}/inbox` and `GET
  /v1/namespaces/{namespace}/inbox/{update}`) and visibility-filtered
  `inbox/counts` over the 90-day retention window (`release.inbox` remains off
  by default; Public `/inbox/counts` and `/inbox/mark-read` return `404`).
- **Breaking (Library):** `lorebay_notifications::NotificationsState` adds
  required `bus` (`Arc<dyn LiveBus>`) and `directory` (`Arc<dyn
  RecipientDirectory>`) fields plus optional `web_base`, `state(parts)` loads
  `LiveBus`, `RecipientDirectory`, and `Bases`,
  `lorebay_notifications::routes` requires `AuthState: FromRef<S>` and serves
  Inbox list and show under `Surface("inbox")` + `WEB_API_SURFACE` across both
  listeners, `lorebay-server` reserves `"inbox"` in `CORE_PROBLEM_CATEGORIES`,
  and `lorebay-core` exports `InboxScope`, `InboxSpace`, `InboxRecordFact`,
  `InboxRecordRef`, `inbox_scope`, and `read_inbox_record`.
- Serve a space's Knowledge pages on the web, including landing and folder
  navigation, entry reading with `?r=<version>` revision notices, version
  history with diffs, and role-based entry creation and editing (queuing
  Contributor changes as approval requests).
- Serves `/agents/<name>` both directly as a full page and in an overlay side
  panel from in-app agent links, showing waiting entries, connected and
  private spaces, live and disconnected sign-ins (with unverified mark and
  shared-tool details), on-demand copy prompts (`stop`, `follow_up`, `retry`,
  and `rename`), and single or shared sign-in disconnection.
- Notification log consumption and email delivery in `lorebay-server`:
  `Server::builder` now constructs the configured `Notifier` (`NoNotifier`
  or `MailgunNotifier` when `notifier.adapter` is `"mailgun"`, falling back to
  `NoNotifier` and logging errors on invalid credentials or keys without key
  material), while `ServerBuilder::run` runs one `NotificationConsumer` per
  active or building generation instance over Core and Auth stores and
  `DeliveryWorker`, `RelayCopyJob`, `DigestJob` and `NotificationRetentionJob`
  (`ServerBuilder::build` wires and registers consumers and jobs without
  starting them) while keeping the `notifications`, `unsubscribe` and `inbox`
  release surfaces off by default; adds `lorebay_core::{active_tenant_links_in,
  read_notifications_in, notification_names_in, namespace_slugs_in,
  NotificationReadCandidate, NotificationObjectKind, NotificationReadDecision,
  RelayDecisionRead}`, `lorebay_auth::{agent_names_in, sign_in_names_in}` and
  `lorebay_testkit::MailStub`.
- **Breaking (Library):** `lorebay_notifications::consumers` now takes
  `(registry, settings, instances)` and `lorebay_notifications::jobs` now takes
  `(registry, settings, bus, digest_timer)`.
- The Tasks list shows the `To review` and `Returned` groups from live task
  summaries, displaying each review request's wait age, longest group wait,
  returned reasons, and paginated disclosure beyond two rows.
- Task pages and side panels show attempt and result version selection across
  `To review`, `Delivered`, `No reviewer yet`, `Accepted`, `Returned`,
  `Declined`, and rework states, preserve all check outcomes and prior
  verdicts in history, and record reader verification checks on the latest
  saved result via `POST .../verified/{item}/verify`.
- Live task pages and side panels record review verdicts (`Accept`, `Request
  changes`, and `Decline`) against the reviewed result version and review
  request via `POST .../tasks/{task}/accept`, `return`, and `decline`, enforce
  space acceptance authority, show version-changed and already-decided
  conflicts without silently mutating stale forms, and keep `Earlier verdicts`
  and return context across attempts.
- Agent sign-ins mint renewal-only bearer credentials (`POST
  /v1/namespaces/{namespace}/sign-ins/current/renewal-token`) restricted to
  extending held task claims (`POST
  /v1/namespaces/{namespace}/sign-ins/current/claim-renewals`). Claude Code and
  Codex plugins keep held task leases alive across long local work after their
  15-minute access tokens expire without modifying harness OAuth credentials,
  and stop immediately when the agent, space membership, sign-in, or sponsor is
  revoked.
- **Breaking (schema):** Adds `renewal_token_hash` (unique index
  `agent_sign_in_renewal_token_hash_key`) and `renewal_token_generation`
  (default `0`) columns to `agent_sign_in` in migration
  `m20261201_04_create_agents`. Recreate development databases.
- **Breaking (Web API, OpenAPI, MCP):** Removes `renew` from MCP `claim_task`
  and removes `renew` and `session_id` from Web API `POST
  /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim`; session lease
  renewal uses `POST
  /v1/namespaces/{namespace}/sign-ins/current/claim-renewals`.
- Task lists (`GET /v1/namespaces/{namespace}/spaces/{space}/tasks`,
  `GET /v1/namespaces/{namespace}/tasks`, and MCP `list_tasks`) include
  `waiting_request` (`TaskWaitingRequest` / `TaskWaitingRequestResponse`,
  omitted when absent) on `waiting` tasks with an active review request;
  OpenAPI `TaskSummaryResponse` and `TaskResponse` expose optional
  `waiting_request`. **Breaking (Library):** `lorebay_core::Task` and
  `lorebay_core::TaskSummary` add the public field `waiting_request:
  Option<TaskWaitingRequest>`.
- **Breaking (schema):** Adds `tenant_id`, parent composite unique keys, and
  `ON DELETE NO ACTION` composite foreign keys across `member`,
  `space_knowledge`, `space_person_request`, `space_request_hold`,
  `space_knowledge_proposal`, `space_knowledge_version`,
  `space_agent_approval`, `space_request_assignment`, `space_request_rotation`,
  and `agent_arrival.request_id`, replacing
  `space_person_request.from_task_id`'s `ON DELETE SET NULL` with explicit
  clearing in `delete_task`. Recreate development databases.
- Claude Code and Codex plugins deliver unread session arrivals (`Arrived`) on
  `UserPromptSubmit` within 3 seconds, advance per-session `seen` watermarks
  after flush and on MCP `list_arrivals` responses, and back off for 60 seconds
  after timeouts.
- **Breaking (Web API, OpenAPI, MCP, CLI, Library):**
  `lorebay_core::ResultDeliverableTombstone` adds `name: String` and
  `role: lorebay_core::TombstoneDeliverableRole` (`Link`, `Requested`,
  `Supporting`) so deleted-file deliverables preserve their display name and
  role (`"link"`, `"requested"`, or `"supporting"`). Web API/OpenAPI
  `DeliverableTombstoneResponse` (in task and task-result reads) and MCP
  `get_task` serialize `name` and `role`, and `lorebay task show` renders
  deleted deliverables as `<key> <name> — <tombstone>`.
- **Breaking (schema):** `space_task_result_deliverable` in migration
  `m20261201_08_create_files` adds nullable `deleted_name` (checked
  `1..=2048` chars) and `deleted_role` (`"requested"`, `"supporting"`, or
  `"link"`) columns paired with `file_id` and `tombstone_line` by
  `space_task_result_deliverable_tombstone_pair_check`. Recreate development
  databases.
- Serves `/agents` ("My agents") from the merged web host, listing the signed-in
  person's sponsored agents with server-backed status, space, tool, connection,
  search, and sort controls, cursor paging, multi-namespace agent counts, and
  single or bulk agent disconnection, alongside the 4-group status model
  (`Waiting on you`, `Quiet`, `Working`, `Idle`) and the plain `SetupCard`
  empty state.
- Move, restore, and remove Knowledge entries, review and decide open Knowledge
  proposals at `?view=review` and `?request=<key>`, and route
  `/[namespace]/[space]/requests/[key]` across single-entry proposals,
  multi-proposal batches, and tasks.

- **Breaking (Web API, OpenAPI, MCP, Library):**
  `lorebay_core::AgentFileCompleted`, Web API/OpenAPI `FileAnswer`, and MCP
  `upload_file` completion responses include `task_id` so `PostToolUse` tracks
  and renews leases across session-completed multipart uploads.
- **Breaking (configuration):** `server_admins` names an org's Server admins by
  `name` and `username`. `lorebayd` with a `users_file` refuses to start without
  one ("This Lorebay server needs at least one Server admin in its
  configuration."), with one the users file doesn't hold, or with one whose
  username another account holds. Each start joins a new or returning named
  person as `admin` and every other as `member`. It promotes an active named
  person, recording `person.changed` with no actor, and demotes no one. Docker
  points `CONFIG_FILE` at a copy of `deploy/docker/lorebayd.json` with
  `server_admins`, and the native installer takes `--admin <username>`.
- Session arrivals through Web API `GET
  /v1/namespaces/{namespace}/agents/{agent}/arrivals` and MCP `list_arrivals`,
  ordered by commit and replayed until `seen`. Answers and handoffs follow the
  holding session; a claim or holder write moves its unacknowledged arrivals.
  Person cancellations reach the former holding session, requests outside
  readable spaces appear as a count, and accepting an agent's result emits
  one acceptance even when a Result request also resolves.
- **Breaking (MCP):** Ordinary responses' Arrived items have arrival `id` and
  RFC 3339 `at` fields and are acknowledged on delivery.
- **Breaking (schema):** The requests create migration adds
  `agent_arrival_counter`, `agent_arrival` with a persisted recipient route,
  and `agent_arrival_ack`. Recreate development databases.
- **Breaking (Library):** Core removes `request_arrivals` and `RequestArrival`,
  and adds `list_arrivals`, `deliver_ordinary_arrivals`, `open_session_cursor`,
  `record_session_start_floor`, `ArrivalItem`, and `ArrivalsList`;
  `AgentWaiting` adds `arrival_floor_seq`. Auth adds `list_agent_arrivals` and
  `NamedAgentError::Validation`.
- Task result verdicts (`accept`, `return`, and `decline`) across the Web API,
  MCP (`accept_task`, `return_task`, and `decline_task` refusing agents on
  reachable spaces with `caller.person_only`), and CLI
  (`lorebay task accept|return|decline --version <n|vN> [--after <rev>]`), with
  own-party Contributor accept refusal, owner/admin own-party acceptance notes,
  optimistic `review_revision` concurrency and supersede transitions,
  Result-request resolution (`resolution.outcome` and `decisions`), the
  `returned` task group exempt from the 7-day Done window, same-sponsor
  next-attempt `claim_task` (`attempt >= 2` and `return_reason`), isolated
  attempt-2 drafts and Verified items, and `task.accepted`, `task.returned`, and
  `task.declined` v1 events.
- **Breaking (schema):** `space_task_result` adds `review_state` and
  `review_changed_at`, new table `space_task_verdict` stores ordered verdicts
  per result version, and `space_person_request` admits `"accept_task"`,
  `"return_task"`, and `"decline_task"` resolution decisions. Recreate
  development databases.
- **Breaking (Web API, OpenAPI, MCP):** `TaskSummaryResponse`, `TaskResponse`,
  `TaskResultVersionResponse`, and MCP task responses add `attempt`,
  `review_revision`, `verdicts`, `return_reason`, and `return_tag`;
  `TaskGroup::ORDER`, `list_tasks`, and `@lorebay/web`'s `taskGroupNames` insert
  `returned` after `failed_or_quiet`; `requests.ts` widens `bound.task` to
  `z.string()`; `claim_task` adds `403 task.other_sponsor`; `review_task` adds
  `409 request.already_decided`.
- **Breaking (Library):** `lorebay-core` changes `DecisionRequiredParts` from
  struct `{ one_of: Vec<String> }` to enum `{ Name(String), OneOf { one_of:
  Vec<String> } }`, extends `DecisionBound` with `Task { task: String, version:
  i64 }`, extends `TaskReviewState` with `Accepted`, `ChangesRequested`, and
  `Declined`, extends `TaskGroup` with `Returned` (`TaskGroup::ORDER` changes
  from `[Self; 7]` to `[Self; 8]`), adds public fields on `Task`, `TaskSummary`,
  and `TaskResultVersion` (`attempt`, `review_revision`, `verdicts`,
  `return_reason`, `return_tag`; plus `review`, `review_words`,
  `review_revision`, and `verdicts` on `TaskResultVersion`), and adds
  `WriteOperation::{AcceptTask, DeclineTask, ReturnTask}`, `TASK_ACCEPTED`,
  `TASK_DECLINED`, `TASK_RETURNED`, `TaskError::{AlreadyDecided, OtherSponsor,
  OwnPartyAccept, VersionChanged}`, `TaskReturnTag`, `TaskDeclineReason`,
  `TaskVerdictPerson`, `TaskVerdict`, `TaskVerdictOutcome`, `AcceptTaskInput`,
  `ReturnTaskInput`, `DeclineTaskInput`, `accept_task`, `return_task`,
  `decline_task`, and `read_task_verdict`.
- Delivering a space's Rules and Knowledge map (Part 5) is now tracked per
  session, agent, space, and admission epoch across stateless MCP and HTTP
  requests: the first space-targeted Core MCP tool response after a pending
  join's last OK or when a session first works in an unreceived space attaches
  `rules`, `map`, and Part 5 text once (excluding `claim_task` with `renew`,
  `list_spaces`, `list_people`, third-party Host extension tools, and error
  responses), while `get_session_start`, `create_space`, and admitted
  `join_space` record receipts for their session.
- **Breaking (schema):** The agents create migration adds `agent_session_space`
  with composite tenant-scoped `ON DELETE NO ACTION` foreign keys to
  `agent_sign_in`, `agent`, and `space`, keeping receipts for the newest 128
  distinct `session_key` values per sign-in and sweeping ended sign-in
  receipts with sign-in retention and tenant purge. Recreate development
  databases.
- **Breaking (Library):** `lorebay_core::CallerResolver` adds
  `has_session_space_received_in_transaction` and
  `record_session_space_received_in_transaction`, `lorebay_core::LibraryState`
  adds `has_session_space_received` and `mark_session_space_received`,
  `lorebay_core` adds `check_unreceived_agent_target_space`,
  `lorebay_core::SpacePart5` adds `admitted_at`, and
  `lorebay_auth::JoinSpaceInput` adds `session`.
- Agent sign-ins answer `receives_personal_context` to their sponsor, on
  `GET /v1/namespaces/{namespace}/sign-ins`, `.../sign-ins/{sign_in}` and
  each agent's `sign_ins`: `true` for a live sign-in that posts only to its
  person, else `false`. Other readers get no field.
- Single-task reads
  (`GET /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}` and MCP
  `get_task`) derive an `agent_silent` flag (`"agent silent for <age>"`) at
  read time for Waiting tasks whose holding agent's last recorded call was at
  least 24 hours ago; task lists never include it, and OpenAPI documents the
  flag kinds via `TaskFlagKind` (`agent_silent`, `claim_lapsed`, `not_started`,
  `quiet`).
- **Breaking (Library):** `lorebay_core::TaskFlag.kind` changes from
  `&'static str` to `lorebay_core::TaskFlagKind` (`shown_in_list()`).
- **Breaking (schema):** Adds `tenant_id`, parent composite `UNIQUE` keys, and
  `ON DELETE NO ACTION` composite foreign keys across `space_task`,
  `space_checkpoint`, `space_task_result`, `space_task_verified_item`,
  `space_task_verified_outcome`, `space_task_result_decision`,
  `space_task_result_open_note`, `space_agent_file`, and
  `space_task_result_deliverable`, replacing `ON DELETE CASCADE` on task
  children. Recreate development databases.
- **Breaking (schema):** Reorders `create_spaces` (`03`) before `create_agents`
  (`04`), enforces tenant-scoped composite foreign keys and parent `UNIQUE`
  keys across `space`, `space_slug`, `agent_departure_notice`,
  `person_sign_in`, `agent`, `agent_sign_in`, `agent_sign_in_agent`,
  `agent_session`, `consent_hand_off` (including `space_id`), `oauth_code`,
  `setup_link`, `notification_batch_window`, `notification_relay_item`,
  `notification`, and `notification_delivery`, adds
  `notification_delivery_person_id_tenant_id_check`
  (`person_id IS NULL OR tenant_id IS NOT NULL`), and changes
  `oauth_code.agent_sign_in_id` from `ON DELETE SET NULL` to
  `ON DELETE NO ACTION`. Recreate development databases.
- Claude Code and Codex plugins ship a `PreToolUse` hook that injects the
  harness `session_id` (and bound `agent_id` when unset) into Lorebay MCP tool
  calls while keeping user approval prompts intact (and setting
  `permissionDecision: "allow"` in Claude Code `auto` mode so modified calls are
  not rejected), and broaden `PostToolUse` to renew each session's held task
  leases in the background at most once every 5 minutes without waiting on
  Lorebay, preserving session isolation, following lease transfers on writes,
  and backing off for 60 seconds on timeouts.
- Claude Code and Codex plugins ship `SessionStart` (`startup|resume|compact`)
  and `PostToolUse` hooks that deliver fresh `get_session_start` briefings,
  isolate live sessions by `session_id`, save per-repository, worktree and
  folder agent/space choices, and time out within 3 seconds with a 60-second
  backoff when Lorebay is unreachable.
- `skill/README.md` documents the Python 3.11+ requirement for plugin hooks and
  the updated connect commands; `.moon/check-skill-plugin.sh` verifies hooks,
  placeholder-only `mcpServers`, and bans embedded server addresses or `/mcp`
  paths across the skill and plugins.
- Tasks finished as `done` support `review` and `reviewer` arguments to open a
  non-blocking `"result"` request (routed to an eligible named reviewer, rotated
  among space leads outside the making party, or answered as `"No reviewer yet"`
  with the reason), notify the person the task is for on `task.finished` when a
  Result request opens (including planned tasks), return agent delivery guidance
  in `say`, and surface scalar `review`, `review_words`, `review_reason`,
  `review_request`, and the `to_review` task group across the Web API, MCP, CLI,
  and `@lorebay/web` group schema.
- Added `review_task` across the Web API
  (`POST /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/review`), MCP
  (`review_task`), and CLI (`lorebay task review <task> --reviewer <person>`),
  recording `task.review_asked` and refusing non-Done tasks with
  `task.state_invalid`, duplicate open Result requests with `task.review_open`
  (`409`), and Result request withdrawals with `validation.failed`.
- **Breaking (schema):** `space_person_request` adds the `"result"` kind, a
  partial unique index `space_person_request_from_task_id_key` on open Result
  requests per task, and `space_person_request_result_check`;
  `space_task_result` adds `no_reviewer_yet` and `updated_at`. Recreate
  development databases.
- **Breaking (Web API, OpenAPI, MCP):** `TaskSummaryResponse`, `TaskResponse`,
  and MCP task responses add `review`, `review_words`, `review_reason`, and
  `review_request`; `TaskGroup::ORDER` and `list_tasks` include `to_review` in
  second position; `RequestWords` adds `ResultWords` (`{ version, headline }`).
- **Breaking (Library):** `lorebay-core` adds `WriteOperation::ReviewTask`,
  `TASK_REVIEW_ASKED`, `TaskError::ReviewOpen`, `TaskGroup::ToReview`,
  `TaskReviewState`, `ReviewerRef`, `ReviewTaskInput`, `ReviewTaskResult`,
  `TaskWrite.say`, `review_task`, and `read_review_outcome`.
- Finishing a direct task `Done` delivers one `Result`-kind Activity Inbox
  update (with no email) naming the agent, task and space; finishing a planned
  task `Done` without review notifies no one; `Failed` continues to deliver a
  `Task`-kind Activity update to the sponsor.
- **Breaking (Library):** `lorebay-notifications` adds `EventPolicy`,
  `NotificationType::extra_policies`, `NotificationType::default_policy`,
  `NotificationType::all_policies`, `NotificationType::policy_for` and
  `TypeHandler::policy`; renames the `task.finished` v1 type key from
  `"tasks.failed"` to `"tasks.finished"`; and raises
  `NOTIFICATIONS_HANDLER_VERSION` from `9` to `10`.
- Task results replace free-form `body` with seven ordered structured
  sections (`headline`, `deliverables`, `decisions`, `verified`, `open`, `next`,
  and `confidence`), `empty_sections`, server-derived `checkpoint` provenance
  carried forward across whole-result replaces, completed deliverable snapshots
  with `"deleted by <person> · <date>"` tombstones, draft `verified` items, and
  read-only partial results retained on `failed` and `canceled` tasks.
  `lorebay task show` renders all seven sections (`"None stated."` when empty)
  plus `Result version`.
- **Breaking (Web API, OpenAPI, MCP, CLI, Agent Skill):** Removed `result.body`
  across `PATCH .../tasks/{task}`, `POST .../tasks/{task}/finish`,
  `update_task`, `TaskResponse`, `TaskResultVersion`, `lorebay task show`, and
  `skill/lorebay/SKILL.md`, and replaced `RESULT_BODY_MAX_CHARACTERS` with
  structured per-section bounds (`RESULT_SECTION_MAX_CHARACTERS`).
- **Breaking (Library):** `lorebay_core::TaskResult` and
  `lorebay_core::TaskResultInput` replace `body` with structured section
  fields (`deliverables`, `decisions`, `verified`, `verified_count`, `open`,
  `next`, `confidence`, `empty_sections`), `VerifiedItem` adds `checkpoint`,
  and `space_task.result` / `space_task_result.result` columns are dropped.
- Agents list and agent detail (`GET /v1/namespaces/{namespace}/agents` and
  `GET /v1/namespaces/{namespace}/agents/{agent}`) derive `quiet` from
  Working tasks (with `last_write_at` when visible), set `waiting_on_you` from
  open in-space Questions, Approvals, and pending `agent_join` requests waiting
  on the reader, include open requests waiting on the agent's sponsor in
  `waiting` (`kind`: `proposal`, `question`, `approval`, `agent_join`), expose
  `waiting_on` and `waiting_on_name` when `status` is `waiting_on` (redacted
  when the source space is a Private space the reader cannot find), and sort
  `attention` bands as `waiting_on_you`, `quiet`, `waiting_on`/`working`,
  `idle`, then disconnected.
- Agents registry reads (`GET /v1/namespaces/{namespace}/agents?all=true`)
  include `resolved_requests` (`items` of resolved `approval` requests about
  agents ordered newest `decided_at` first, `next_cursor`, and first-page
  `private_spaces` count for spaces the reader is not in), paged 100 at a time
  via `resolved_requests_cursor`.
- **Breaking (Library):** `lorebay_core::AgentListFactsRequest` adds
  `include_resolved_requests` and `resolved_requests_after`,
  `lorebay_core::AgentListFacts` adds `resolved_requests`, and `lorebay_core`
  adds `RESOLVED_AGENT_REQUESTS_PAGE_SIZE`, `ResolvedAgentRequestsFacts`,
  `ResolvedAgentRequest`, `ResolvedRequestSpace`, `ResolvedRequestAsker`, and
  `ResolvedRequestTarget`.
- **Breaking (schema):** The request create migration adds the nullable
  `space_person_request.host_target_kind` column with
  `space_person_request_host_target_kind_check`. Recreate development
  databases.
- **Breaking (Web API, OpenAPI):** Removed unserved `failed` and `blocked`
  from `AgentStatus`, `AgentStatusCounts`, `ListAgentsQuery.status` (requests
  with `?status=failed` or `?status=blocked` answer `422 validation.failed`),
  and bumped `list_agents` cursor binding version to 5.
- **Breaking (Library):** `lorebay_core::AgentTaskSummary` replaces
  `latest_failed` with `quiet` and `last_write_at`,
  `lorebay_core::AgentListItemFacts` adds `waiting_on_id` and
  `waiting_on_name`, and `lorebay_core::WaitingProposal` widens `kind` beyond
  `proposal`.
- Tasks finished as `done` store structured `result.verified` items (`V-1`
  onward, with `what`, agent `outcome`, and optional plain-text `evidence`,
  subject to a 20,000-character section cap), return `verified` and
  `verified_count` on Done task and result-history reads, and support
  `verify_task` across the Web API (`POST .../verified/{item}/verify` under a
  space task), MCP (`verify_task`), and CLI (`lorebay task verify`), recording
  `task.item_verified` events and per-version independence and state precedence
  (`failed` > `checked` > `claimed_pass` > `not_run`).
- **Breaking (schema):** The task create migration adds
  `space_task_verified_item` and `space_task_verified_outcome` with
  `ON DELETE NO ACTION` foreign keys. Recreate development databases.
- **Breaking (Web API, OpenAPI, MCP):** Done task `result` objects include
  `verified` (always an array on Done results) and `verified_count` (when at
  least one Verified item exists); `update_task` accepts `result.verified` when
  `state` is `done`.
- **Breaking (Library):** `lorebay-core` adds `WriteOperation::VerifyTask`,
  `TASK_ITEM_VERIFIED`, `VERIFIED_SECTION_MAX_CHARACTERS`,
  `TaskError::{ResultChanged, VerifiedItemNotFound, VerifiedSectionTooLong}`,
  `TaskFinishInput.verified`, `verify_task`, `read_verified_item`, and Verified
  item/outcome types.
- `claim_task` (`POST .../tasks/{task}/claim` with optional
  `{renew, session_id}` and MCP `claim_task` with optional `renew`) renews only
  a Working lease held by the calling session, leaves `quiet` and
  `last_holder_write_at` untouched, records no `task.claimed` event, omits
  arrivals, leaves any pending once-only departure notice unconsumed, and
  returns another session's, Waiting, or Planned task unchanged (`lorebay_core`
  adds `renew_task_claim`).
- Periodic leased Core job `core.add_request_reminders` (`RequestRemindersJob`,
  `add_request_reminders`, `REQUEST_REMINDERS_LEASE`) records at most one
  `request.reminder_due` event (`REQUEST_REMINDER_DUE`) with its kept moment
  facts for each open waiting request once elapsed time exceeds twice its
  kind's 90-day median wait (or 2 hours while fewer than 10 resolved requests
  exist in that space or org-wide space-less scope) and
  `timers.request_reminder` (4 hours by default).
- **Breaking (schema):** The requests create migration adds nullable
  `reminded_at` and partial index `space_person_request_status_reminded_at_idx`
  on `space_person_request`. Recreate development databases.
- **Breaking (Library):** `lorebay_core::LibrarySettings` adds
  `request_reminder: Duration`, and `WriteOperation` adds
  `AddRequestReminders`.
- **Breaking (Web API, MCP, OpenAPI):** `get_session_start`
  (`GET /v1/namespaces/{namespace}/session-start`,
  `GET /v1/namespaces/{namespace}/agents/{agent}/session-start`, MCP
  `get_session_start`, OpenAPI, and `create_space`'s `session_start`) drops
  `work` (including `work[].tasks.next_cursor`, checkpoint pages, files, and
  `claimable`) and returns Part 2 top-level `tasks` (in `NamespaceTaskSummary`
  shape, with RFC 3339 timestamps on HTTP and epoch millis on MCP) and `more`
  (`{ "tasks": n }`) under 2,000 characters, with Part 2 lines in `text` ahead
  of Part 5.
- **Breaking (Host policy):** `get_session_start` no longer consults the
  Host's `list_tasks` space policy or per-task `get_task` policy; Part 2 asks
  `get_session_start` per space and filters refused spaces.
- **Breaking (Library):** `lorebay-core` adds
  `read_agent_session_start_tasks`, `AgentSessionTasks`, and
  `SessionStartMore`, and removes `lorebay_core::list_tasks` and
  `lorebay_core::read_tasks_by_id` (callers use `list_task_groups` and
  `read_task_by_id`).
- `lorebay agent ok <agent> [--space <space>] [--no-wait]` and
  `lorebay request approve <request> [--no-wait]` open the namespace's Inbox in
  the browser for pending lead agent-join OKs and poll until decided, or print
  the Inbox destination and exit 5 with `--no-wait` or when no browser is
  available.
- **Breaking (Web API, OpenAPI):** `ok_agent`
  (`POST /v1/namespaces/{namespace}/agents/{agent}/ok`) is public in OpenAPI,
  accepts agent names and optional space slugs or IDs, refuses agents with
  `403 caller.person_only` and non-leads with `403 access.role_not_allowed`, and
  answers `202` `waiting` with `waiting_on`, Inbox `destination`, `request_id`,
  `key`, `space` and `agent` for non-web person callers without recording a
  decision or claiming an idempotency key.
- Pending `join_space` `202` `waiting` responses (Web API and MCP) include
  `waiting_on`, canonical web `destination` and `request_id`. Resolved
  `agent_join` requests carry `resolution` with `ok_agent` or `decline_agent`
  and `bound: { agent, space }`.
- **Breaking (schema):** `space_person_request_resolution_decision_check` allows
  `ok_agent` and `decline_agent`. Recreate development databases.
- **Breaking (Library):** `lorebay_core` adds `agent_join_destination`,
  `read_pending_join_handoff` and `PendingJoinHandoff`; `NamedJoin` adds
  `waiting_on`, `destination` and `request_id`.
- Tasks record the holding agent session (`agent_sign_in_id` and `session_id`,
  defaulting to the sign-in when `session_id` is omitted), move that hold on
  claims and holder writes by another session of the same agent, emit
  `task.claimed` when the holding session changes, and scope task-linked
  hand-off arrivals to the session holding the task (suppressing open unheld
  tasks until claimed). MCP `ask_question` and `ask_approval` accept `agent_id`
  and `session_id`.
- **Breaking (schema):** The tasks create migration adds `holding_sign_in_id`
  and `holding_session_key` to `space_task` with holding-session constraints.
  Recreate development databases.
- **Breaking (Library):** `lorebay_core::Caller` adds
  `agent_session_key: Option<String>` and `Caller::holding_session`.
- **Breaking:** Task `result` is `{headline, body}` (`null` before the first
  write; `{}` refused; each write replaces the whole result). Draft writes
  (`PATCH .../tasks/{task}` and MCP `update_task` without a finished state)
  take `title` and/or `result`; ending moves to `POST .../tasks/{task}/finish`
  on the Web API and `state` `done` or `failed` on MCP `update_task`, while
  agent cancellations on `POST .../tasks/{task}/cancel` and `state: "canceled"`
  take `reason: {code, words, of?}` (`code` in `duplicate`, `not_needed`,
  `stopped`, `wont_do`, with `of` required and allowed only for `duplicate`) and
  optional `side_effects`. Finishing `done` takes an optional `result` and
  requires a one-line `result.headline` (1–200 characters, supplied or already
  in the draft), repeating bare `done` is a no-op, and `failed` takes a one-line
  `reason` (1–2,000 characters) with an optional `result` and optional `tried`,
  `needs` and `next` notes (1–20,000 characters); MCP `update_task` also takes
  `title` with either ending. Task reads return
  `result_version` as the Done count (0 before Done), `results` only for Done
  versions, `failure` (`{reason, source, tried, needs, next}` or `null`),
  `cancel_reason` (`{code, words, of}` or `null`) and `side_effects`;
  `lorebay task show` renders the structured fields. Any title, result or
  different-state write on Done, Failed or Canceled, or finishing Planned,
  returns `task.state_invalid`. Removed `result_version` from all task write
  inputs (`validation.malformed` on the Web API, `validation.failed` on MCP),
  `task.result_changed` and `task.reason_invalid`.
- **Breaking (schema):** The task create migration adds `result_headline`,
  `result_revision`, `result_changed_at`, `failure_tried`, `failure_needs`,
  `failure_next`, `side_effects`, `cancel_code`, `cancel_words` and `cancel_of`
  on `space_task`, `headline` on `space_task_result` and ending check
  constraints. Recreate development databases.
- **Breaking (Library):** `lorebay-core` adds `finish_task`, `TaskFinishInput`,
  `TaskEnding`, `TaskFailureInput`, `TaskFailure`, `TaskFailureSource`,
  `TaskCancellation`, `TaskCancelReason`, `TaskCancelCode`, `TaskReason`,
  `TaskNote`, `TaskError::Validation` and `WriteOperation::FinishTask`.
  `TaskResult` holds structured `headline` and `body`, `Task.result` is
  `Option<TaskResult>`, `Task` adds `failure`, `cancel_reason` and
  `side_effects`, `TaskChanges` drops `state_reason` and `result_version` with
  `TaskChanges::validate` returning `Result<(), TaskError>`, and
  `CancelTaskInput` takes `TaskCancelReason` and optional `side_effects`.
  Removed `TaskError::ResultChanged`, `TaskError::InvalidReason` and
  `validate_reason_characters`.
- Manual Done or Failed task completion emits `task.finished` with the task's
  person as recipient, so an agent's Failed ending notifies the person it acts
  for.
- **Breaking:** An agent's `include_outline` read, on MCP `get_task` and the Web
  API's `GET .../tasks/{task}`, answers `outline` as `{items, omitted}`: the
  task's newest checkpoints first, as many whole ones as fit in 20,000
  characters, and how many it left out; `items` is empty when the newest alone
  is larger. `limit` and `cursor` no longer apply to that read. A person's read
  and `GET .../tasks/{task}/outline` keep their pages, oldest first.
- MCP `get_task_history` and Web API
  `GET /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/history` return a
  task's checkpoints, oldest first, to anyone who may read the task: pages of
  `items` with `count`, the task's total checkpoints, and `next_cursor`. `limit`
  is 1 to 100 and defaults to 25.
- `lorebay task history <task>` reads the same pages in the CLI; `--json` prints a
  `{"count":n}` line after the items on every page.
- **Breaking (Library):** `lorebay-core` adds `TaskInclude::Preview` (exhaustive
  matches on `TaskInclude` must add it), `TaskInclude::previews`,
  `TaskIncludeRequest`, `TaskRead.preview`, `AgentCheckpointPreview`, `CheckpointSize` and
  `CHECKPOINT_PREVIEW_MAX_CHARACTERS`. It also adds `read_task_history`,
  `HistoryPageInput`, `PageArgument` and `TaskHistory`. A Host's `CallerPolicy`
  also receives `CallOperation::Read("get_task_history")`, with
  `CallTarget::Space` when the target names a space and
  `CallTarget::Object(TargetKind::Task, _)` when it holds only a task ID.
- Agents holding a Working or Waiting task can record external links through
  MCP `link_file` and Web API
  `POST /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/link`
  (`file.linked`), with full-replace updates on the same address, secret
  rejection on `address`, sanitization on `title`, `summary`, `version` and
  `status`, omitted-field reporting, and link display in `list_files`,
  `get_file`, `get_task`, and CLI `file show` and `task show`.
- **Breaking (Web API, OpenAPI, MCP):** `SpaceFileResponse`,
  `AgentFileResponse`, and MCP `get_task` `files[]`, `list_files`, and
  `get_file` include link records with absent `file_name`, `summary`, `role`,
  `size`, `scanned`, `version`, and `download`, and omit `text` when absent on
  stored files and links.
- **Breaking (schema):** The files create migration changes `space_agent_file`
  in place (nullable stored-file columns, link columns with CHECK constraints,
  and unique `(task_id, link_address)` index). Recreate development databases.
- **Breaking (Library):** `lorebay-core` adds `WriteOperation::LinkFile`
  (exhaustive matches on `WriteOperation` must add it); `AgentFile`'s
  `file_name`, `summary`, `role`, `size`, and `scanned` become optional and
  `AgentFile` gains `link`; `SpaceFileSummary.version` and
  `AgentFileRead.download` become optional for link records; `lorebay-core` adds
  `link_agent_file`, `read_linked_agent_file`, `FILE_LINKED`, `LinkAddress`,
  `LinkText`, `LinkRole`, `LinkAudience`, `NewAgentFileLink`, `AgentFileLink`,
  `AgentFileLinkOutcome`, and `parse_link_status_at`.
- MCP `list_files` and `get_file` let agents list a space's library or one
  task's files (requested first) and read completed text and PDF files up to
  1 MB with hidden runs omitted and counted, or metadata and download addresses
  for other kinds. Scanned text and PDF uploads store sealed `texts` objects
  with their hidden-run counts and purge them on file, task or tenant deletion.
- **Breaking (schema):** The files create migration adds `text_storage_key`,
  `text_size` and `hidden_runs` to `space_agent_file`, requiring every
  completed scanned row to hold its `texts` object. Recreate development
  databases (which also drops earlier scanned rows that stored no extracted
  text).
- **Breaking (Library):** `SpaceFileSummary` adds `version: u64`. `lorebay-core`
  adds `list_task_files`, `read_agent_file` and `AgentFileRead`, and
  `lorebay-types` adds `character_hidden_runs`, `TextHiddenRun` and
  `TextHiddenKind`.
- `get_session_start` selects the session's space from `space` (`space_id` on
  MCP) or the agent's sole space, or asks which space when the agent works in
  multiple spaces without giving Rules or a map. Selected spaces, `create_space`
  and admitted `join_space` responses carry live Rules in path order and a
  200-line collapsed Knowledge map; pending joins omit them.
- **Breaking (Library):** `lorebay_auth::get_session_start` takes an optional
  `space` parameter, `NamedJoin` includes optional `text`, `rules` and `map`
  fields, and `NamedAgentError::Knowledge` is added.
- Agents can read their space's record through MCP `get_space` and its members
  through `list_members`, including pending agents, name and role filters,
  former memberships and active role counts on every page.
- **Breaking:** Space member lists group people by display name with agents
  nested under `person` and `agents`, on the Web API and CLI JSON output.
  The CLI table prints one row per person. Removed people retain membership
  times; rejoining reactivates the record. Past removals are not backfilled.
- **Breaking (Library):** `list_space_members` takes `SpaceMemberFilters` and
  returns `SpaceMembersPage` with grouped records and counts;
  `list_space_members_by_kind` is removed. Invalid page sizes are refused.
- **Breaking (Library):** `lorebay_core::list_people` accepts agent callers.
- Agents can list namespace people through MCP `list_people` and the Web API,
  with name search, role and person-ID filters, former people, ordering, paging
  and totals. Name search never searches email addresses.
- **Library:** `list_directory_people` shares directory roles and live sponsored
  agent counts through `CallerResolver::tenant_roles_select` and
  `CallerResolver::sponsored_agent_counts`. Their defaults return no roles and
  zero agent counts.
- **Library:** Hosts register request kinds with `ServerBuilder::request_kinds`
  and ask them in or outside a space with `ask_request`, or hold named-agent
  joins via `Allowance::Hold(HeldJoin)` with `HostRequestKind::route` and
  `withdraw_host_request`. Decisions enforce the registered required parts and
  run the host's check and effect in the decision transaction, including held
  Question picks at settlement and admitting or declining attached held joins.
  A refusing check leaves the request open; repeated decisions return the first
  resolution without repeating effects. Reads use the registered labels and host
  targets. Startup refuses duplicate kinds.
- **Added (Web API, OpenAPI):** Namespace decision routes at
  `POST /v1/namespaces/{namespace}/requests/{request}/{answer,approve,decline}`
  handle host request decisions outside a space.
- **Breaking (Library, Web API, OpenAPI):** Request target `key` and list item
  `space` and `key` are nullable; `read_person_request_by_id` returns
  `Option<SpaceIdentity>`, `AskHostRequest.space` is `Option<String>`,
  `HostRequestKind::route` is required, `Allowance::Hold` takes `HeldJoin`,
  `AgentAdmissionInput.held` replaces `approvals`,
  `SpaceAccessError::AgentJoinWaiting` carries `detail`, and
  `Write::begin_agent_join` and `begin_agent_join_repeat` take
  `new_agent: bool`.
- **Breaking (schema):** Requests add non-null `tenant_id` and nullable
  `space_id`, `number`, `host_kind`, `host_target`, and relax
  `space_person_request_cause_check`; request holds make `space_id` nullable;
  agent approvals add nullable `line`, unique
  `(request_id, member_id, person_id)`, and `withdrawn` state. Recreate
  development databases.
- `lorebay request answer <request> "<answer>"` and `--option <id>` answer
  Questions by space key or namespace UUID, bind the version read and print
  human or `--json` receipts.
- **Library:** MCP initialization instructions introduce Lorebay and its rules
  on requests, decisions and writes. On protocol versions without a handshake,
  each successful session-start tool result opens with the same introduction.
- Knowledge proposals re-base automatically onto non-overlapping edits.
  Body passages separated by an unchanged line merge. Conflicting proposals stay
  readable with the version they were written for until their proposer revises.
- Removing an entry makes its open proposals stale. Requests with no pending
  proposals settle as stale, or resolve under their last existing decider.
- Browser pages can watch namespace and space changes through Internal-only
  Server-Sent Events. Streams recheck access, keep alive every 15 seconds and
  end at verified token expiry or shutdown. Task and batch space viewer reads
  expose deduplicated presence behind `presence`; `live` and `presence` are on
  by default.
- `live.bus` selects `in_process` or `postgres`. The server shares one bus
  between event wakes, audit, live hints, outbox recovery and streams. Split
  Postgres processes require both `jobs.leases` and `live.bus` set to
  `postgres`.
- **Breaking (Library):** `lorebay_live::default_live_bus` takes the database
  and optional URL and returns a result; `lorebay_live::consumers` takes the
  shared bus and event kinds; `lorebay_live::state` returns a result and needs
  `Hub` and `Released`. `lorebay_audit::consumers` also takes the shared bus.
- Library: `Verified` and `PersonCaller` carry optional verified `expires_at`;
  `StreamScopes` carries `StreamPresence`. Core exposes live scope and viewer
  resolution reads, and auth exposes `account_is_live` for stream rechecks.
- The full task read gives `person_id`, the task's sponsor, and
  `checkpoint_count`, the number of all its checkpoints, on the Web API and
  MCP. **Breaking (Library):** Core's `Task` has the public fields `person_id`
  and `checkpoint_count`.
- The web app serves a task's page at `/<namespace>/<space>/tasks/<key>` in
  every state, with its result and earlier versions, files, links, history
  and waiting requests. Opened from the Tasks list, the task shows in a side
  panel over the list at the same address. A task's sponsor, or an owner or
  admin of the space, can cancel it there once it is Working with a quiet
  agent or a lapsed claim, Waiting with an agent silent for 24 hours, or
  Planned and not started for 24 hours: they give a reason, then confirm the
  server's preview.
- When departure cancels a parent, its Planned descendants are canceled too,
  including held plans being released by that departure. Their parent links and
  planner history remain, and their open requests are withdrawn with the
  cascade reason. Held plans under surviving parents return to Planned.
- Agent controls report caller-readable task and request keys alongside total
  effect counts. The CLI shows these scoped keys on confirmation.
  Removal notices list only the departing sponsors' canceled tasks and
  distinguish leaving. Key arrays follow task and request read policy
  independently; expired held answers are excluded from withdrawal previews.
- Departures record each returned task, canceled task and withdrawn request
  with its original operation, caller, scoped key, states and machine cause.
- **Breaking (Library):** `OperationWriteRecord` and `AgentDeparture` include
  transient work transitions with pre-change attribution and retained names,
  plus sponsor-owned notice keys. Hosts attach departure effects with
  `Write::record_departure` after recording the outer operation.
- **Breaking:** `lorebay request approve <request> --space <space>` and
  `lorebay request decline <request> --space <space> [--reason <text>]` decide
  Approvals and single Knowledge proposals by request key or ID, bind the
  version or proposal hash read and print a receipt. `request reject` is removed
  with no alias.
  Direct proposal decisions use `knowledge approve <proposal> --space <space>`
  and `knowledge decline <proposal> --space <space> [--text <text>]`, both with
  `--hash <hash>`. Proposal human output labels the reason `Decline reason`.
- Task claims renew on holder writes and suspend while waiting for a person.
  Lapsed work keeps its holder for 24 hours, then fails or returns to its
  planner with its draft intact. Quiet flags use the agent's median checkpoint
  gap, and quiet Working tasks appear in Failed or quiet.
- **Breaking:** People cancel only abandoned tasks, with a confirmation preview;
  live work returns `task.not_abandoned`. The CLI accepts `task cancel --yes`
  and shows claim deadlines and flag words. Named-agent calls keep waiting
  work live without renewing another task's claim.
- **Breaking (Library/schema):** Task reads add `claim` and `flags`.
  Core adds task timers, cancellation and time-job operations, and named-agent
  activity storage. Hosts record final named calls through `record_agent_call`.
  Recreate development databases; earlier-release startup refusals remain.
- **Breaking (Library):** Agent departure effects include scoped canceled-task,
  returned-task and withdrawn-request keys. Sponsor effects can be previewed
  and applied inside a Host transaction, with explicit membership handling.
  Departure input includes the human work reason separately from its cause.
- **Breaking (schema):** Planned tasks may keep a rule reason; requests add a
  nullable `reason` alongside their machine cause. Recreate development databases.
- Disconnects, removals and Viewer changes return held plans with their original
  planner and last-agent history, cancel started work with a readable reason,
  and withdraw its requests. Claiming a returned plan clears that reason.
  Requests attached to another agent's held task and completed membership
  history stay unchanged. Generated reasons flatten line breaks and shorten
  names to fit the task limit. Member and person removal events include the
  keys of actually canceled tasks.
- Confirmed disconnect replays report no new work effects after an agent rejoins.

- **Breaking (schema):** The accounts create migration adds
  `account_previous_email`. Recreate development databases. Verified email
  replacements retain the previous address per event until notification intake
  fully applies it; account erasure removes retained addresses. First verified
  assignments keep their Inbox update without sending to a previous address.
- **Breaking (Library):** Email-change events include the address-free
  `had_previous_address` flag. Notification intake reads predecessors once per
  batch through `RecipientDirectory::previous_addresses`, whose default bridges
  the existing singular read.
- **Breaking (Library):** Hosts register Auth's `account_purge_functions` before
  erasure journal replay so restored previous addresses are removed again.
  Deleted accounts no longer block email-change intake. Address retention
  commits through the Host adapter and skips locked rows on Postgres.
- `lorebay-auth` adds chunked, deduplicated notification read helpers
  (`notification_accounts_in`, `notification_tenant_links_in`,
  `deleting_accounts_in`, `account_time_zones_in`, `personal_namespaces_in`,
  `account_email_states_in`, `account_ids_page_in` and
  `lock_live_accounts_key_share_in`) over `account`, `account_person` and
  `account_change` so historical links survive person removal and account
  verification, deletion and missing states stay explicit without error
  fallback.
- **Breaking (Library):** `lorebay-notifications` adds
  `digest_defaults_consumer`, `ensure_digest_settings_in` and
  `backfill_digest_settings` to write `Daily` 08:00 `skip_quiet` digest defaults
  inside Personal creation writes and in bounded startup batches while skipping
  missing, deleting or erased accounts and preserving existing choices.
  `ServerBuilder` now registers `lorebay_notifications::purge_functions` before
  erasure journal replay, includes `digest_defaults_consumer` in OSS change
  consumers and runs startup backfill automatically: Hosts built on
  `ServerBuilder` must not re-register
  `lorebay_notifications::purge_functions`, whereas custom Hosts assembling
  `ErasureRegistry` or `EventLog` directly must invoke those helpers
  themselves.
- **Breaking (Library):** Request-created events name their waiter as a
  recipient and retain their public kind, blocking state and asker identities.
  Request resolutions include a personal asker among their recipients and
  identify the recorded proposal decision. A final proposal withdrawal keeps
  the earlier decision's identity; agent sponsors gain no personal resolution
  notice solely by sponsoring the asker.
- **Breaking (schema):** The requests create migration adds nullable
  `space_knowledge_proposal.decision_id`. Recreate development databases.

- **Breaking:** Only agents create tasks. On MCP `create_task` and Web API
  task creation, omit `parent` to start work, or supply a Working task the
  agent holds in the same space to plan a child. The `planned` input and CLI
  `task plan` command are removed. A person's create returns `task.agent_only`.
- **Breaking (Library):** `plan_task` requires a parent task ID. Task creation
  and reads expose `parent` as its task ID and key, or null. Deleting a parent
  detaches its children without changing their states. Core asks the Host's
  caller policy before refusing task creation by a person.
- **Breaking (schema):** The task create migration adds nullable `parent_id`
  with a scoped self-reference. Recreate existing development databases.
- Agents list live, decided Knowledge history and namespace waiting requests.
  Waiting details require an eligible sponsor, active agent membership and
  space policy permission; outside requests appear only as an unfiltered
  count. Asker counts cover only allowed spaces. Default agent order puts
  Blocking requests first, then soonest due, then oldest. Shared-channel sign-ins
  receive generic request text and links, refusing kind/asker filters and kind
  ordering. Historical content and the separate also-decide view remain person-only.
- **Breaking (Library):** `list_knowledge_versions` accepts agents for live,
  decided entries. `list_agent_waiting_requests` returns the agent waiting
  view, and `CallerResolver::request_audience_in_transaction` lets Hosts read
  trusted shared-channel state; its default is direct answers. History omits
  request keys for shared-channel sign-ins. `read_agent_waiting` also excludes
  requests and outside counts when the sponsor lacks active non-Viewer
  membership, including Host approvals.
- People list a space's Knowledge Rules through Core, the Web API and
  `lorebay knowledge rules`, with each Rule's share and whole-space usage.
  The list pages in path order and refuses agents.
- **Breaking:** A held task stays with its agent: another agent's claim
  refuses with `task.held`, and holder-only writes refuse with `task.not_holder`,
  naming the task and holder with its claim time when known. Done tasks cannot
  return to Working; further work needs a new task. Fresh file reports require
  the holder of a Working or Waiting task; completed reports and recorded
  refusals still replay.
- **Breaking (Library):** Remove `release_task`, `WriteOperation::ReleaseTask`
  and the release-only `TaskError::HasWork`. MCP no longer offers `release_task`.
- **Breaking (schema):** `space_task` adds nullable `claimed_at` in its create
  migration. Recreate existing development databases.
  The string payloads of `TaskAccessError::Held`, `HeldByAnotherParty` and
  `NotHolder` include the task key, holder and claim time when known, instead
  of just the holder's name.
- **Breaking (schema):** `space_task` adds nullable `claimed_at` and removes
  the unused `work_recorded` flag in its create migration. Recreate existing
  development databases.
- MCP adds `ask_question` and `ask_approval`. A Question with `wait: true`
  and an Approval raised on the holding agent's task hold it Waiting.
- MCP `list_spaces` adds `caller_person_id`, the person's UUID for asking
  that person a Question or Approval; `caller_person` remains their name.
- **Breaking:** Agent file uploads scan raw text, code, JSON, CSV and PDF
  text before committing. Secrets refuse with `422 file.secret_found`, naming
  the line or PDF page; invalid UTF-8 text and unreadable or encrypted PDFs
  refuse with `422 file.scan_unfinished`. Refused uploads leave no file bytes.
  Office and other kinds stay unscanned. File and task reads expose `scanned`;
  `lorebay open` marks unscanned files with "Not scanned for secrets".
- **Breaking (schema):** `space_agent_file` adds `end_detail` and expands its
  refusal codes in its create migration. Recreate existing dev databases.
- **Breaking:** File kinds classify `env` (including `.env` and `.env.*`),
  `ini`, `cfg`, `conf` and `properties` as code, `tsv` as CSV, `key` as other,
  and `fodt`, `fodp` and `fods` as document, slides and spreadsheet.
- A request's asker can withdraw it with `lorebay request withdraw`, MCP
  `withdraw_request`, or the request's Web API `withdraw` action. MCP and
  the Web API also withdraw a single open proposal without changing its
  neighbors. Canceling a pending join also ends its pending membership.
- Space Owners and Admins mark Knowledge entries as Rules, with a shared
  limit, versioned marks and `knowledge.rule_changed` events. Direct edits
  and restores enforce the limit; Rule proposal approvals require proof.
  Session-start notices describe only the current active Rule version.
- `lorebay knowledge rule` marks or unmarks an entry at its current version.
- **Breaking:** Core's unfrozen Knowledge create schema and public entry
  and version records add Rule marks; recreate existing development data.
- Tasks can ask people Questions and action Approvals through the Web API.
  Questions accept a written answer or a pick; browser picks are held for ten
  seconds and can be undone before settlement. Approvals can be approved or
  declined, with an optional decline reason. A newer task result makes older
  open Questions and Approvals stale. Request reads include words, task version
  bindings, resolution receipts, agent pickup time and holder-only pick status.
  Request and Waiting lists apply expired picks before filtering, ordering
  and pagination;
  asking agents retain pickup receipts when their sponsor becomes a Viewer.
  Request events keep routing and decision facts without private request text.
  Asking people and agents can withdraw Questions and Approvals, including
  stale requests. Withdrawal takes a live pick back; an expired pick is
  already decided and cannot be withdrawn.
- `lorebay-core` hosts can customize `ServerWordPlace::RequestWaiting`,
  including the request's ID, destination, urgency and connected-agent context.
  Agent asks and Knowledge proposals return these words when waiting on
  another person.
- `PATCH /v1/me/profile` changes a signed-in person's name, username and IANA
  time zone in one keyed write. Stores without username changes refuse renames.
- `GET /v1/me/sessions` pages devices signed in within 400 days, current first.
  `DELETE /v1/me/sessions/{session}` ends a browser by ID, `current`, or
  `others`;
  `others` also ends CLI sign-ins, keeping agents and the current browser.
- Text write responses carry `removed` sentences when secrets were removed,
  omitted when empty. OpenAPI describes these write-only fields. Human CLI
  output prints the sentences to stderr; JSON output keeps them in the body.
  Task creation also returns the stored `title`.
- The agent skill tells agents to name the record that held a removed secret
  and tell their person to rotate it.
- Internal-only `POST /v1/me/sessions/refresh` behind `sign_in` refreshes
  browser sessions, with rotating tokens, no-store cache headers and a
  10-second retry window. Internal `/openapi.json` documents it; Public
  `/v1/openapi.json` omits it. CLI and agent tokens use `POST /oauth/token`
  alone.
- Each named agent has a budget of 60 writes per minute across sign-ins,
  channels and Postgres replicas. Further writes answer `429
  agent.too_many_writes` with `Retry-After` and `exit_code: 1` over HTTP (CLI
  exits 1), or a tool error carrying `agent.too_many_writes` and the retry
  sentence over MCP, leaving no record or event. Reads, other agents, people
  and recorded idempotent retries remain available. One file upload counts
  once.
- `GET /v1/namespaces/{namespace}/tasks` lists the reader's agents' working
  and waiting tasks across readable spaces, with each task's current space.
- `GET /v1/namespaces/{namespace}/spaces` and MCP `list_spaces` accept `q`,
  matching all whitespace-separated words against space names (`422
  validation.failed` over HTTP or `validation.failed` over MCP on empty,
  NUL, or >200-char
  values), and bind `q` and tenant into keyset cursors. Space responses across
  create, list, read, change, MCP `list_spaces`, and MCP `create_space` add
  `namespace` (`id` and `slug`), `about` (the About line, or null),
  `counts` (`people`, `agents`, `by_role`, `tasks`, `knowledge`, `files`), and
  `created_at`.
- `GET /v1/namespaces/{namespace}/agents/{agent}/prompt` (`get_agent_prompt`)
  adds `stop`, `follow_up`, `retry`, and `rename` prompts for the sponsor's own
  sign-ins, picking the space an agent most recently joined (`admitted_at`).
- `GET /v1/namespaces/{namespace}/agents` and
  `GET /v1/namespaces/{namespace}/agents/{agent}` add `vendor.strength` from
  the weakest live sign-in (`self_described`, `declared`, `verified`), omitted
  when no live sign-in exists.
- **Breaking:** `GET /v1/namespaces/{namespace}/agents` now defaults to
  `sort=attention` (grouping live agents across four attention bands ahead of
  30-day disconnected agents instead of alphabetical name order) and uses v4
  keyset cursors (older v3 cursors return `422 validation.failed`). The
  `figures` surface is removed from `lorebay-server`'s `CORE_RELEASES`
  default surface table, so `lorebay-server` no longer exposes
  `release.figures` and warns and ignores a `release.figures` configuration
  override unless registered as a Host surface.
- `GET /v1/namespaces/{namespace}/agents` adds `status`, `connection`,
  `vendor`, `space`, `q`, `sort` (`attention` and `name`), `all`, and
  `sponsor` parameters (`manage_agents` required for `all` and `sponsor`),
  per-agent `status`, `connection`, visible `spaces` (`contributor` or
  `viewer`), `private_spaces`, `current_task`, `last_task_at`, `joined_at`,
  `awaiting_first_space`, `all`-only `sponsor_name` and `last_used_at`, and
  first-page `counts` and `total` over live agents in scope.
- `GET /v1/namespaces/{namespace}/people` returns `name`, `role`, `added_at`,
  `removed_at`, `left`, `agents` (live sponsored agent count), `photo` (null),
  and `total`, and accepts `former`, `find` (matching name substrings after
  applying Rust's `to_lowercase` and mapping final sigma `ς` to medial sigma
  `σ` in both the stored name and query), `role`, repeatable `person_id`, and
  `sort` (`name` or `role`).
- Organization admins can read `GET /v1/namespaces/{namespace}/audit-events`
  with `person`, `kind`, `actor`, `from`, `to`, `limit`, and `cursor` filters,
  including historical entries kept while audit recording is turned off, with
  non-member spaces summarized in `hidden` on the first page. Sending
  `Accept: text/csv` streams the filtered view as CSV and records an
  `audit_log.exported` event before the download starts. Every CSV response
  carries `Lorebay-Hidden-Events` and `Lorebay-Hidden-Private-Spaces` counts
  over the filtered export range, including zero.
  Exported text cells starting with `=`, `+`, `-`, `@`, tab, or carriage return
  get a leading `'`.
- Space task records include `group`; space task list rows include
  `state_changed_at`.
- Space member rows include `name`; the members list takes `kind`.
- `lorebay audit list` reads the organization's audit log with person, actor,
  kind and UTC date filters and `--after` pagination. `--json` prints JSON
  lines with first-page `hidden` counts and a `next` command; `--csv` writes
  CSV to stdout and nonzero hidden counts alone to stderr.
- **Breaking:** Agent records include `disconnected`, with who disconnected
  the agent, why and when. An ended link between an agent and a connection
  keeps who ended the link after the agent comes back through another
  connection.
- For a disconnected agent, `lorebay agent show` displays a single-line
  `Disconnected` field with the time, the actor (or Lorebay if none is
  recorded), and the reason.
- MCP `create_space` creates a space for the named agent's sponsor, makes
  that person Owner and admits the agent at the space's agent role. The
  response includes session start and the space's canonical address,
  `<web base>/<namespace>/<slug>`; `short_link` remains null until general
  short links are available.
- Space join prompts offer connect steps for Claude app, ChatGPT, Claude
  Code, Codex, Cursor, Copilot CLI, Gemini CLI and other tools. A named live
  tool needs no step; omission selects the most recently used live tool,
  or returns 422 listing the tools. Nothing is stored or remembered.
  CLI `space join-prompt` adds `--tool`, `--prompt-only` and a terminal picker.
- `agent disconnect` and `agent remove` accept `--sponsor` for callers with
  `manage_agents`. Hosts can replace or suppress all six agent instruction
  places, including where a person reads requests their agent can't show,
  through `ServerBuilder::server_words`.
- Named agents join spaces through HTTP or MCP using a current space code,
  joining as the tool's one agent when `name` is left out (`agent.not_named`
  when it carries none or several); a new name on a tool that carries an
  agent needs `new_agent: true` (`agent.sign_in_has_agent` without it) and
  sponsor consent. Session start selects a carried identity, reads its
  currently supported work and gives `waiting`, what waits on its person in
  the spaces it may read within 2,000 characters, with the rest counted.
  Session keys allow at most 256 UTF-8 bytes; each connection retains 128
  bindings, evicting the oldest updated choice.
  Agent departure also withdraws taskless space requests and releases their
  reserved unpublished entries.
- People can inspect retained connection history, rotate join codes and
  preview agent, connection or space-only removal. Browser sessions approve
  joins; leads decline them from a browser, a CLI sign-in or a personal
  token, or with `lorebay agent decline <agent> --space <space>`,
  naming the agent by ID or by name. Connection inactivity, security endings
  and disconnection are audit-only moments.
- `GET /v1/namespaces` lists the caller's active namespaces for people (CLI
  sign-ins on Public and browser sessions on Internal), returning Personal first
  and orgs by `(joined_at, tenant_id)` with roles, join timestamps and
  reauthorized per-namespace waiting-request counts. An off `web_api` release
  gate verifies sent Web API credentials without resolving a bootstrap-org link,
  returning `501` for live browser sessions without org membership.
- Preview operations on Public and Internal answer 501
  `server.feature_unsupported` for `previews` with `exit_code: 7`.
  Public preview paths answer 501 without `exit_code`, naming `rich-previews`
  for media, live, tab and tab renewals and `previews` for the other paths.
  Neither preview surface appears in discovery; release overrides are ignored
  with unknown-surface warnings.
- Namespace request lists return waiting items, also-decide items,
  person-timezone-filtered resolved requests and unfiltered space counts;
  request reads include space, source task and entry identity, and space file
  reads group files by task.
- Full Web API task answers include the task's space ID, current slug and
  name, including reads with outline or results and task write answers.
- Namespace reads return the canonical web address, the caller's org role
  (null for Personal), and permissions supplied by the caller policy.
- Namespace reads return `person_id`, the caller's person in that
  namespace (an agent's person for an agent).
- With the `serve` role, `GET /openapi.json` on Internal serves the full
  OpenAPI document merged from the Web API and auth documents. While
  `api_reference` is released, `GET <api base>/v1/openapi.json` on Public
  and `GET /v1/openapi.json` on Internal serve the public document, which
  omits Internal-only operations and unused schemas. These routes need no
  credentials. Each operation lists its problem codes. Operations with catalog
  entries use their catalog names as `operationId`, with a step suffix for
  subsequent routes such as `upload_file_content` and `create_cli_sign_in_decide`.
- `GET /v1/namespaces/<namespace>/inbox/counts` reads unread counts for
  browser sessions on Internal, behind `web_api` and `inbox`, including
  account updates and space removals while excluding inaccessible spaces.
- `GET /v1/me/profile` reads the person's own account on both listeners,
  behind `web_api` and `profile`; browser sessions use Internal only.
- Internal-only OAuth consent read at
  `GET /v1/me/sign-in-requests/authorize` and connect/cancel decisions at
  `POST /v1/namespaces/<namespace>/sign-ins`, behind `release.oauth`.
- `create_setup_link` gives or renews a setup link for a tenant and address
  (72 hours by default). `GET /v1/me/setup-links/by-code` reads it with its org
  ID. `POST /v1/namespaces/<namespace>/people` with `setup_link` accepts it.
- `create_org` creates an org with its creator as admin and an optional
  first space, in one entry.
- Browser sessions and devices (`session` and `device` tables) with
  Internal-only `POST /v1/me/sessions` behind `release.sign_in`, checking
  `Lorebay-Device`, recording `CreateSession`, rotating refresh tokens on
  `/v1/me/sessions/refresh` with replay revocation across refresh endpoints and
  a 400-day inactivity limit, and enforcing password rate limits with 429
  `sign_in.locked` (`retry_at` and `Retry-After`).
- `RetentionJob` deletes browser sessions unused for 430 days or ended for 30
  days (with their refresh token history) and devices unused for 400 days.
- `GET /v1/discovery` answers without credentials under the API base, on the
  Internal listener and at each web, API and MCP origin, even when `web_api`
  is off. It publishes the resolved bases, released surfaces and wired
  adapter capabilities.
- Optional `web_process_url` forwards unmatched Public web requests with
  streamed bodies; native pages, health and API/MCP routes take precedence.
- Absent server settings start with persisted unlimited quotas, everyone as
  space creators and admins as ownerless takers; restarts preserve existing
  settings.
- `lorebayd serve` starts the server; omission still selects `serve`.
- Unreleased surfaces answer 501 `server.feature_unsupported` with
  `exit_code: 7` (except public preview paths) before method and media-type
  checks. Signed callbacks read the body within their limits and check the
  signature before 501.
  Other routes answer 501 before body checks, after verifying a sent
  credential where the route group has a verifier; groups without one
  answer 501 directly, as do calls without credentials.
- The `release.<surface>` configuration accepts `true` or `false`, quoted
  or not, from JSON, dotenv or the environment. After these sources merge,
  any other value refuses loading with the full key. It overrides Core's
  surface defaults: all are on except `sign_in_security`, `account_deletion`,
  `appearance`, `single_key_shortcuts`, `notifications`, `unsubscribe`,
  `inbox`, `live`, `presence` and `personal_spaces`. Unknown names are
  ignored with a diagnostic naming the key and reason.
- `lorebayd` accepts `roles` (`serve` and `work`, both by default), with
  Internal and Render listeners beside Public. A work-only process serves
  health probes alone on Internal.
- `lorebayd` serves read-only Knowledge-change request cards to chat apps
  that support MCP Apps. Pending cards label the proposed entry action.
- The CLI exits 7 with `server.feature_unsupported` for a command group it
  doesn't build in, before any call, and for a server's 501
  `server.feature_unsupported`.
- `lorebay open <link>` prints the space, task, Knowledge entry, file or
  request that a short link, an address or a text reference names, as that
  object's own read prints it: a request before its target, and an older
  Knowledge revision followed by "A later version exists: version N."
  Opening only reads. A link for another server is refused before any
  call with exit 3; an unknown link, or one the caller can't open, exits 4
  with `not_found.generic`; goal, suggestion, file-version and compare
  links exit 7; consent and step-up links exit 5.
- Creating a space in an org follows the server's settings. Where
  `space_creators` names people, anyone else is refused with
  `access.role_not_allowed` (403). Past `max_spaces`, a new space is refused
  with `space.limit_reached` (402), in a sentence naming the limit.
- `POST /v1/namespaces/<namespace>/spaces/<space>/tasks/<task>/claim` claims
  a task for the calling agent.
- Every Core write appends its operation's event to the event log in its own
  transaction. Adding or removing a person or a space member, changing a
  member to Owner or Viewer, and deleting an org keep the org's and the
  actor's names, and for a member the space's name, beside their moments.
- `audit` turns on the audit log for every org.
- `PATCH` and `DELETE /v1/namespaces/<namespace>/people/<person>` change an
  organization person's name or role and remove or leave an organization.
  `GET /v1/namespaces/<namespace>/people` items now carry `id`.
- `Idempotency-Key` is validated on every Web API and auth write, and a
  repeated people write answers its first outcome after authorization.
- The sign-up policy comes from `identity.sign_up` (`open`, `invite_only` by
  default, `allowlist`, `closed`). `lorebayd allowlist add|remove <address>`
  keeps the Sign-up allowlist as keyed hashes.
- `AccountInbound` runs `ensure_account`, `change_account_email`,
  `delete_account_sessions`, `add_account_event` and `get_sign_up_policy` for
  an outside identity platform, recording each account event.
- New accounts from an outside platform get a suggested username based only
  on the platform's username or name, with `person` as the fallback.
  `POST /v1/me/username/accept` confirms it through a browser session on the
  Internal listener. Retrying with the current username succeeds. A later
  rename requires the account store's `username_change` capability and
  updates the profile timestamp. If the store keeps usernames fixed, the
  endpoint returns 409 `profile.username_fixed` for a later rename.
- Tokens from outside OIDC issuers in `identity.issuers`, checked against each
  issuer's published ES256 or RS256 verification keys, cached for up to 10
  minutes. Failed key fetches have a 30-second retry cooldown. The issuer,
  subject and outside session identifier identify the recorded browser session.
- **Breaking (Library):** `lorebay-auth`'s `IssuerConfig` adds
  `emails_verified`; a Host that builds it as a literal sets the new field.
  The typed builder and each `identity.issuers` entry default it to `false`.
  With it on, a token from that issuer with no `email_verified` claim counts
  its `email` as verified. A claim the token holds still decides.
- `POST /v1/me/sessions` with `method` `hosted` starts a browser session from an
  outside platform's session, making its account on first use. First use
  takes the earliest timed `amr` entry or falls back to `auth_time`. It
  requires a four-digit UTC year and a time within the past 24 hours or up to
  60 seconds ahead. A live recorded session keeps its original sign-in and
  new-device values. Ended and idle-expired sessions return `session.ended`.
- MCP tools that write (`add_checkpoint`, `claim_task`, `create_request`,
  `create_task`, `release_task`, `revise_request`, `update_task` and
  `upload_file`) take an optional `idempotency_key`, any UUID. The same call
  with the same key writes once for 30 days and answers the first write's
  records as they stand, if the agent may still write there. A key belongs to
  the agent, whichever sign-in it uses. Another tool or other arguments answer
  `idempotency.key_reused`, and a value that isn't a UUID answers
  `validation.failed`. A key older than 30 days answers `idempotency.key_expired`
  while the server still holds it. Once the server removes the key, the same
  call writes again. A call that overlaps the first can return the saved answer,
  `idempotency.in_progress` or, on SQLite, `server.timeout`.
- The web app serves a space's settings to its leads: name, About line, address,
  agent rules, join code and join prompt.
- The web app serves an org's page at `/<org>`: your spaces with their people,
  agents and Knowledge counts, search, and Create a space.
- The web app serves an org's settings from the namespace menu, and Members
  with each person's record, where an admin changes a role or removes a person.
- The web app serves a space's Members: its people and agents, Add people,
  role changes and removal with its preview.
- The web app serves an org's audit log to its admins, with filters kept in
  the address and a CSV export through `GET /web/audit-events`.
- `@lorebay/web` and `apps/app` serve `/settings`, `/settings/profile`,
  `/settings/security`, and `/settings/notifications` with `@lorebay/web` server
  reads and Server Actions (`GET`/`PATCH /v1/me/profile`,
  `GET`/`DELETE /v1/me/sessions`, `GET`/`PATCH /v1/me/notification-settings`,
  including released-without-email handling and illustrative preview),
  `lorebay-server` restores `me_tab` on by default, and `@lorebay/app` exposes
  `GET /web/me-tab` with `Cache-Control: private, no-store` to populate the
  phone Me sheet from any shell page with same-address Back handling.

### Changed

- **Breaking (Library):** People search
  (`GET /v1/namespaces/{namespace}/people?find=...` and
  `lorebay_core::person_name_search_key`) switches from `to_lowercase` with
  final-sigma replacement to default full Unicode case folding
  (`CaseFolding.txt` common `C` and full `F` mappings, non-Turkic) for stored
  names and queries on both SQLite and Postgres.
- **Breaking (Agent Skill):** Updates `skill/lorebay/SKILL.md` (and aligns
  `skill/README.md`) to place the content-as-data and recorded-approval rules
  first, forbid running the `lorebay` CLI on the person's sign-in while the
  CLI cannot act as the agent, drop committed repository space slugs in
  Practice 1 in favor of plugin saved choices and `about`-line suggestions,
  cancel already-started tasks in Practice 2 no-task cases (leaving Viewer
  cascade cancellation unchanged), align Practices 3–4 with session-start
  `tasks`, `rules`, `map`, and returned `done` next-attempt claims, state the
  confirmed Knowledge proposal checkpoint order on active tasks (`open` `note`
  item; `deliverables` auto-populates) and the no-reopen/no-checkpoint
  `done`-task exception in Practices 5 and 11 (fixing `list_requests` to
  `pending`/`resolved` and naming `revise_request`), add `link_file` and
  shipped file reads (`list_files`, `get_file`, `get_file_url`) in Practice 6,
  add `verify_task` and independent vs claimed passes in Practice 10, and add
  review asking, people-only verdict rules, `failed`/`canceled` result
  preservation, and the same-work rule in Practices 12–13.
- **Breaking (MCP):** Separate MCP task operations replace `update_task` and
  split creation from planning: `start_task(space_id, title)` starts and holds
  a parentless Working task, `create_task(space_id, title, parent)` requires a
  held Working `parent` to plan a child, `change_task(task_id, title?, result?)`
  updates titles and draft results only on held Working or Waiting tasks
  (`task.state_invalid` on Planned), `finish_task(task_id, state, ...)` ends a
  task as `done` or `failed` (without `title`, refusing `review: false` with a
  named `reviewer`), and `cancel_task(task_id, reason, side_effects?)` records
  agent cancellation. `start_task` and `create_task` return the full
  `WriteResult::done` task projection with `task_title`, while explicit calls
  to `update_task` fail with `-32602` (`Unknown tool`).
- **Breaking (Web API):** A tool that registers `posts: false` settles where it
  posts only when its vendor mark is `verified`. For any other tool, consent
  asks the person, and `POST /v1/namespaces/{namespace}/sign-ins` without
  `posts` answers `validation.failed` (`posts`, `required`). A decision that
  contradicts the tool's settled answer is refused (`posts`, `fixed`); before,
  the person's value replaced it. Existing sign-ins keep their setting.
- `get_space_join_prompt` (`claude-code` and `codex`) and `skill/README.md`
  deliver one-command Claude Code plugin installation (`--config mcp_url=...`)
  and chained Codex plugin + MCP installation.
- **Breaking (Web API, OpenAPI):** A Contributor's
  `POST .../knowledge/{entry}/rule` (and CLI `lorebay knowledge rule`) now
  opens a Knowledge proposal (`201 Created` `SubmittedBatchResponse`) instead
  of returning `403 access.role_not_allowed`. `POST .../knowledge/propose`
  (`action: "change"`), `POST .../requests/{request}/revisions`, and MCP
  `propose_knowledge` / `revise_request` accept an optional `rule` boolean and
  enforce the combined Rules limit (`409 knowledge.rules_limit_reached`).
  `KnowledgeProposalResponse` adds `rule_change` and `new_rule`, keeps `approve`
  in `decisions` with `requires_step_up: true` and
  `channel_limit: "step_up_page"` for leads on Rule changes, and binds the
  entry's Rule mark in `hash`. Only a space's Owners and Admins may approve or
  decline a Rule change proposal; while no step-up proof path is served,
  eligible lead approvals answer `202 Accepted` (`outcome: "waiting"`, CLI exit
  `5`, with `detail` and no `destination`) instead of
  `409 knowledge.rule_approval_required`, retiring the
  `knowledge.rule_approval_required` error code.
- **Breaking (Web API, OpenAPI):** A Contributor's direct Knowledge writes
  (`POST .../knowledge`, `PATCH .../knowledge/{entry}`,
  `DELETE .../knowledge/{entry}`, `POST .../knowledge/{entry}/restore`,
  `POST .../knowledge/{entry}/move`, and CLI `lorebay knowledge write`, `edit`,
  `remove`, `restore`, `move`) now open a Knowledge proposal and answer
  `201 Created` with the proposal and its request (matching
  `propose_knowledge`), instead of `403 access.role_not_allowed`.
  `POST .../knowledge` `201` now documents a `oneOf` body
  (`KnowledgeWriteResponse` or `SubmittedBatchResponse`), and `PATCH`,
  `DELETE`, `restore`, and `move` add a `201 Created` `SubmittedBatchResponse`.
  A rollback proposes the entry as the named historical content version read
  (including for removed entries). Owner and Admin writes remain direct,
  Viewers remain refused with `403 access.role_not_allowed`, and agents remain
  refused with `403 caller.person_only`.
- **Breaking:** Knowledge proposal decisions bind the content `hash` instead of
  `revision`; `knowledge approve` and `knowledge decline` require `--hash`.
  A changed hash answers `knowledge.proposal_changed` with the current proposal;
  out-of-date and stale proposals answer `knowledge.proposal_out_of_date` and
  `knowledge.proposal_stale`. Declines accept an optional `reason` code
  (`duplicate` with `duplicate_of`, `not_true`, `wrong_place`, `not_needed`)
  and optional `text`. Request decisions bind their preflight proposal hash.
- **Breaking:** Removing a space member through the Web API requires a JSON
  body with `confirm: true`. Otherwise it returns `422 validation.failed`
  with an access, agent-work and passing-request preview and changes nothing.
  `lorebay member remove` prints this preview and asks on a terminal unless
  `--yes` is given; missing confirmation exits 2 (`cli.cancelled`). JSON
  mode emits preview records on stderr and includes them in cancellation
  errors.
- **Breaking (Library):** `remove_space_member` and `remove_space_member_in`
  take `RemovalConfirmation`; `Preview` returns
  `SpaceMemberError::ConfirmPreview` with the current effects without applying
  the removal.
- **Breaking (schema):** `space_task` drops `waiting_request_id` and requires
  a reason only for Failed and Canceled. `space_person_request` allows
  `cause = 'task_ended'` and indexes `(from_task_id, status)` in its create
  migration. Recreate existing dev databases.
- **Breaking:** MCP `update_task` drops Waiting from its states. A task
  waits while its holder's Questions with `wait: true` or Approvals remain
  open, and resumes Working under the same holder when the last resolves,
  settles, stales or is withdrawn. Manual resumption is refused with
  `task.state_invalid`, naming the holding requests. Task reads and CLI
  task details list them in `waiting_requests`. Ending a task withdraws
  its open Questions and Approvals, shown as `withdrawn: T-41 ended`.
- **Breaking (Library):** The hosted profile of `conformance_account_store!`
  checks that a first password sign-in without a provider email answers
  `403 sign_up.provider_email_unverified`. A hosted driver's
  `provider_request("create", …)` must accept a null `email` and keep it on
  the provider account.
- **Breaking, Library:** `lorebay-core` request decisions are structured
  operation records with typed bindings and required parts. Request words,
  resolutions and held picks have typed projections. `Caller` carries the
  sign-in device; `OperationWriteRecord` can carry the event time.
  `PersonRequestError::AlreadyDecided` carries the refusal detail.
  `WriteOperation` and `ServerWordPlace` have request variants. Hosts
  implementing these public types must update their matches and construction.
- **Breaking, Web API:** Request decisions are structured objects with their
  operation, label, required parts, binding and channel requirements.
- **Breaking, Schema:** The unfrozen request migration adds Question, Approval,
  stale, resolution and pickup fields and held picks. Recreate v0 databases
  from the migration set before using this version.
- The Knowledge request card in a chat app names the entry, the change and who
  proposed it, and says how many changes are open. Once decided, one line says
  who approved or declined, when, and a single decline's reason. The card
  leaves out proposal IDs, revisions, who the request waits on and the
  Outdated mark.
- `sign_in_security` is released by default; operators can turn it off with
  `release.sign_in_security = false`.
- **Breaking:**
  `DELETE /v1/namespaces/{namespace}/spaces/{space}/members/{member}`
  answers 200 with `outcome` instead of 204; retries with the same
  `Idempotency-Key` answer the same. `lorebay member remove --json` prints
  `{"outcome":"done"}` instead of `{"detail":"Member removed."}`.
- **Breaking:** `lorebay request create`, `change` and `delete` with `--json`
  print the server's `requests` envelope and `outcome` instead of unwrapping
  the first request record. Human receipts keep their existing fields.
- Web API writes answer `outcome`, and both OpenAPI documents require it on
  every write answer.
- CLI writes exit 5 for `waiting` and 6 for `partly_done`. Waiting receipts
  show who must act and the destination; partial receipts print each item's
  outcome and result or refusal in order on standard output.
- **Breaking, Schema:** Knowledge proposals add a nullable `rationale` column
  with a length constraint. Recreate pre-freeze development databases.
- **Breaking:** MCP renames `create_request` to `propose_knowledge`. Proposals
  for an existing entry require `version` across MCP, the Web API and CLI
  (`request change --version` and `request delete --version`). An agent's
  proposal against a version no longer in force answers
  `knowledge.version_changed`
  (409), naming the current version; direct Knowledge writes name it too.
  A person's proposal binds its given version. Agent proposals require a
  one-line `rationale` of at most 200 characters, cleaned for secrets and hidden
  text and returned on reads. CLI human output quotes and attributes it.
  A person's proposal refuses `rationale` with `validation.failed` (422).
- **Breaking:** Only a proposal's exact proposer can revise it. The proposing
  agent's sponsor and sibling agents receive `access.role_not_allowed` (403).
  Revisions preserve the original rationale.


- **Breaking:** Space task lists use `own` in the Web API and MCP
  `list_tasks`, and `--own` in `lorebay task list`. HTTP returns `422
  validation.failed` on field `own_open` whenever that key is present. MCP
  refuses the old argument with `validation.failed`, and `--own-open` exits
  2 with `cli.usage`. `own=true` selects the calling agent's working and
  waiting tasks, or those of the caller's agents when a person reads.
  `own=false` and omission impose no ownership or state filter. All supplied
  filters narrow rows, counts and continuations. The web Mine chip can be
  combined with For and State. Combining `own=true` with `claimable=true`
  returns no rows, zero counts and no continuation for callers allowed to read
  claimable tasks. `claimable` still conflicts with `person`, `agent` and `state`.
  Restart saved task pages from the first page to get fresh cursors.
- Every Web API write and verified-caller auth write now claims and replays
  `Idempotency-Key` in the write transaction. Repeats recheck current access,
  charge an agent's write budget only once, and omit ephemeral `removed`
  notices and `was_outdated`. Reusing a key for another request answers
  `422 idempotency.key_reused`. In-flight repeats wait: Postgres answers
  `503 idempotency.in_progress` with `Retry-After: 1` past the wait; SQLite
  answers the first call's outcome. This covers spaces, members, tasks and
  checkpoints, Knowledge writes and proposals, upload starts and completion
  reports, agent disconnect and join decisions, username confirmation, CLI
  device approval, and sign-out. Part uploads with `offset` retain their
  byte-fingerprint idempotency; password sign-in and browser refresh check
  key format alone because they have no verified caller.
- Exchanging a CLI device request marks it `used` until its normal expiry.
  The same keyed approval still replays after exchange, while another
  exchange always answers `invalid_grant`. Declining an agent join replays
  after the join closes, retaining pending-only first-call selection and
  decider access and name ambiguity rules.
- Text writes through the Web API, MCP and CLI strip hidden text from task
  titles, checkpoints, results and state reasons; Knowledge names, summaries
  and content, including proposals and revisions; decline reasons; file
  descriptions and image text renditions. They remove bidirectional embedding,
  override and isolate controls, zero-width spaces, word joiners, inner byte
  order marks, misplaced joiners and non-joiners, and HTML comments. Legitimate
  direction marks and joiners within words and emoji stay intact. The write
  reports counts and locations in `removed` and CLI stderr. Required fields
  left empty, or invalid under their existing whitespace rules, answer
  `422 validation.failed`.
- **Breaking, Schema:** the unfrozen create-migrations cap checkpoint bodies
  at 20,000 characters, proposal summaries at 1..120 and proposal content at
  1..50,000, and apply the same summary and content CHECKs to Knowledge
  versions. Local stacks must reset their database volumes.
- **Breaking, Web API:** Knowledge summaries accept 1..120 characters and
  bodies accept 1..50,000 characters, replacing the 500-character summary and
  1 MiB body limits. Over-limit refusals name the field, length and limit in
  `errors[0].detail`. Last-Owner demotion and removal answer `409
  space.last_owner`, exit 1, with "Make someone else Owner first."
- **Breaking, Agents:** MCP `create_request` and `revise_request` schemas cap
  `summary` at 120 and `content` at 50,000 characters; `add_checkpoint.body`
  accepts up to 20,000 characters. The MCP request cap is 6,356,992 bytes,
  allowing escaped inline file uploads independently of Knowledge limits.
- Text writes replace detected provider keys, bearer tokens, private keys and
  password values with `[secret removed by Lorebay]` before storing them.
  This covers task titles, checkpoints, results and state reasons; Knowledge
  names, summaries and content, including proposals and revisions; decline
  reasons; file descriptions and image text renditions. Stored file bytes
  stay unchanged. Replacement that exceeds a field's limit answers
  `422 validation.failed`.
- **Breaking:** remove `POST /v1/sign-in/refresh` from both listeners, where
  it answers `404 not_found.generic`. Browser sessions refresh through Internal
  `POST /v1/me/sessions/refresh`; CLI and agent sign-ins refresh through
  `POST /oauth/token`. Ended browser sessions keep their current
  refresh-token hash and answer `401 session.ended` until the ended row is
  erased, with deleted-account refusals taking precedence.
- **Breaking:** MCP refusals carry `detail` and field errors with `detail`,
  without `message` or `exit_code`. Argument refusals use `validation.failed`;
  missing or inaccessible objects use `not_found.generic` with a detail
  naming the object. Paged tools take `limit` (1 to 100, default 25 unless the
  tool specifies another default) and `cursor`, and return `items` and
  `next_cursor`, null on the last page, including nested task histories.
  `get_knowledge` replaces `read_knowledge` in the tool catalog and shipped
  skill. `list_requests` advertises `_meta.ui.resourceUri` for the request card.
- **Breaking:** Checkpoint writes over HTTP and MCP replace `content` with a
  required one-line `headline` (up to 200 characters), optional `body`
  (up to 10,000 characters), and optional `steps` (`done` and `of`, with
  `0 <= done <= of` and `of >= 1`). Missing or invalid fields return
  `validation.failed`. HTTP returns `201` with `outcome: "done"`, `task_id`,
  `key`, `title`, and a nested `checkpoint` containing `id`, `at`, `agent`,
  `headline`, nullable `body` and `steps`, and `chapter` starting at 2,
  after Starting chapter 1. Task reads and lists add nullable
  `latest_checkpoint` with `headline` and `at`; outlines return the
  structured checkpoints through HTTP, MCP and `lorebay task outline`.
  Failed-task retry prompts use the latest checkpoint's non-blank body,
  falling back to that checkpoint's headline.
- **Breaking:** `list_spaces` orders spaces by name in collated byte order
  with `space.id` tiebreak (`CURSOR_VERSION = 2`), instead of membership
  creation order. Removed `seen_state`, `knowledge_search`, `knowledge_view`,
  `file_search`, `library_view`, `web_uploads`, `trim`, and `space_looks` from
  `CORE_RELEASES` so `/v1/discovery` omits them.
- **Breaking:** `GET /v1/namespaces/{namespace}/agents/{agent}` now requires a
  person caller (unconnected agent sign-ins answer `403 caller.person_only`;
  connected agents answer a pending one-shot `403 agent.disconnected`, `403
  agent.no_space`, or `403 caller.person_only` once in an active space; agents
  read their own state through `get_session_start`), resolves `<agent>` by ID
  or name with optional `?sponsor=` for `manage_agents` callers, and returns
  `AgentDetail` with `waiting` sponsor-waiting Knowledge proposals
  (`short_link: null`). `Agent` and `ListedAgent` drop the unused `notice`
  field (`get_session_start` keeps its `notice`).
- **Breaking:** A space's About line, `about`, replaces `summary` in every
  space record over the Web API, MCP and the CLI. The value is null or at
  most 120 characters. `POST …/spaces` creates a space from its name alone
  and refuses `summary` and `about`. A new space's `about` is null.
  `PATCH …/spaces/<space>` takes `about`, and null clears it.
  `lorebay space create <name>` takes the name as its argument,
  `lorebay space change --about` replaces `--summary`, and `space show` and
  `space list` print an About field.
- **Breaking:** `GET …/spaces/<space>/tasks`, MCP `list_tasks` and
  `lorebay task list` give a space's tasks in their groups, each in its own
  order, 20 of each by default. The Web API and MCP include each group's
  count; the CLI adds a Group column and a next-page hint for each group
  with more tasks. A group's cursor reads its next page. Done holds the
  last 7 days. Session start lists claimable tasks by planning agent.
- **Breaking:** Server configuration adds `timers.sign_in_retention` (`30d`,
  `1s..=3650d`), `identity.agent_sign_in_limit` (`25`, `>= 1`), and
  `identity.agent_sign_in_rate_limit` (`20`, `>= 1`), defaulting omitted or
  invalid values with startup diagnostics and applying changes on restart.
  Ended agent sign-ins stay visible and readable through `now - ended_at <=
  timers.sign_in_retention`; strictly past that cutoff they are omitted
  before pagination from `list_agent_sign_ins`, `list_agents`, and `get_agent`,
  direct `get_agent_sign_in` and fresh `disconnect_sign_in` answer `404
  not_found.generic`, unexpired agent tokens answer `401 auth.unauthorized`,
  and background retention sweeps them with their dependent records.
  `create_sign_in` and `disconnect_sign_in` support `Idempotency-Key` replays
  (`SignInDecisionResponse.redirect` becomes optional and is omitted on
  replay). `create_sign_in` (`connect`) enforces an advisory per-account
  per-tenant live sign-in cap (`402 agent_sign_in.too_many`) before charging
  the cross-tenant fixed-hour start rate limit (`429
  agent_sign_in.too_many_connects` with `Retry-After` and `retry_at`), and
  `POST /oauth/token` enforces the cap atomically per account and tenant,
  terminally spending the code with `400 invalid_grant` on overflow.
- **Breaking:** `/healthz` and ready `/readyz` probes answer `{"status":"ok"}`
  instead of `{"data":"ok","meta":{}}`. MCP HTTP 404, 503, and 500 refusals
  answer `application/problem+json` `ProblemDocument` bodies with `detail` and
  `exit_code` (and `Retry-After: 1` on `503`), rendered via
  `lorebay_http::apply_problems`. List cursors use the keyset format across
  every Web API, auth, and MCP list and bind Core cursors to the calling
  agent, sign-in, or person.
- **Breaking:** `agent_sign_in.ended` and `agent.disconnected` answer with
  a message for the cause. Manual disconnections give the actor and time in
  `HH:MM UTC` and explain how the sponsor can reconnect the tool or rejoin
  the agent. If the connection ended with its only agent, the sponsor
  reconnects the tool and pastes a join prompt. If the connection stays
  live, the sponsor pastes a join prompt into the current chat. Refusals for
  inactivity and reuse of replaced credentials explain the cause and ask
  the sponsor to reconnect. Deleting the sponsor's account produces the
  sponsor-left message.
- **Breaking:** Agents with no active space receive 403 `agent.no_space`
  for ordinary work. Session start, own status, joins, MCP space creation
  and Host tools remain available. The first call after the last space's
  departure consumes its sentence once, including a notice on allowed calls.
  Space sponsor departures distinguish leaving from removal; org departures
  name every carried agent and use the Host's bring-back sentence.
- **Breaking:** Agent lists put live agents before those disconnected within
  30 days, omit older disconnections and use a new cursor version. Agent
  disconnect responses contain `outcome` and a full `agent`, disconnected,
  including on a repeat. Another actor's disconnect notifies the sponsor;
  the sponsor receives no receipt for their own action.
- **Breaking:** Pending joins return their waiting sentence. Admission events
  are `agent.ok_given` with `member.changed`, and declines are
  `agent.declined` with `member.removed`. Joins record `member.joined`,
  renames record `agent.renamed`, and agent membership events generate no
  people-only space removal or role-change notices. Replayed authorization
  codes end connections with `code_replayed`; connection endings and unused
  moments remain audit only.
- **Breaking:** CLI device approval returns all active namespaces,
  Personal first, then orgs by join time and tenant ID. Confirmation accepts
  a namespace slug and requires it when several namespaces are available.
- Authenticated people without org membership can read their profile, read
  agent consent and CLI device requests, decide device requests and sign out.
  Browser calls to foreign namespaces answer `404 not_found.generic` even
  when the person has no active bootstrap-org membership.
- **Breaking:** OAuth exchange creates an unnamed tool connection. Agents
  name themselves through `join_space` before ordinary work. CLI agent
  controls use stable IDs; `agent disconnect` replaces `agent revoke`.
- **Breaking:** OAuth dynamic client registration accepts and preserves
  `software_id`, `software_version`, `software_statement` and `posts`, derives
  vendor marks and verification strength (`verified`, `declared` or
  `self_described`) against Core's pinned vendor table, exposes them with
  posting provenance on consent and `GET /v1/namespaces/<namespace>/agents`,
  and snapshots them onto agent sign-ins at token exchange (recreate existing
  databases).
- **Breaking:** `lorebay login` now takes the server host or address via
  `--server <host>` rather than a positional argument (with no positional
  alias), and `cli_sign_in.ended` directs callers to
  `Run lorebay login --server <host>.`.
- **Breaking:** Ended CLI sign-in rows (`person_sign_in`) are retained with
  `ended_at` and `end_reason` across sign-out (`signed_out`), 90-day inactivity
  (`unused`), late refresh reuse (`refresh_reused`), org removal (`removed`),
  account recovery (`recovered`), sign-out elsewhere (`signed_out_elsewhere`),
  and refresh expiry (`expired`), while account and org deletion still erase
  them. API calls on retained ended CLI sign-ins
  (`signed_out`, `unused`, `refresh_reused`, `removed`, `recovered`,
  `signed_out_elsewhere`) answer 401 `cli_sign_in.ended` with `exit_code: 3`
  and `WWW-Authenticate: Bearer` (OAuth `/oauth/token` answers `400
  invalid_grant`); a recently used CLI sign-in whose refresh token expired
  keeps generic 401 `auth.unauthorized` with `exit_code: 3` (`Sign in to
  continue.`), and `SignInCleanupJob` marks idle and expired CLI rows ended
  with their distinct `end_reason` rather than deleting them. Existing databases
  must be recreated for the updated unfrozen `person_sign_in` table.
- **Breaking:** Web API caller/handler refusals and server fallback, readiness,
  and internal errors return contract `application/problem+json`
  `ProblemDocument` bodies (`type`, `title`, `status`, `code`, `detail`,
  `exit_code`, plus `errors` on field validation failures) instead of the legacy
  `ProblemDetails` wrapper with `errors: []`. `401` Web API responses include
  `WWW-Authenticate: Bearer`; malformed fallback requests answer `400`
  `validation.malformed`, oversized fallback bodies (> 2 MiB) answer `413`
  `validation.payload_too_large`, unhandled server errors answer `500`
  `server.internal`, and unready shutdown probes answer `503`
  `server.not_ready` with `Retry-After: 1` and `exit_code: 8`. Web API OpenAPI
  error responses reference `ProblemDocument` and document `WWW-Authenticate`
  headers.
- **Breaking:** CLI sign-in uses approved device authorization. Password
  `POST /v1/sign-in` and the old authorization request/decision routes are
  removed. Renamed org slugs stop resolving and are immediately available;
  old usernames stop resolving but remain reserved until profile propagation
  completes. Existing credentials keep their identities.
- **Breaking:** Knowledge proposal submissions take a `proposals` collection
  and optional source task. Responses distinguish parent requests, child
  proposals and entries; task proposals share their open parent. Creates
  receive stable entry IDs and K-keys before approval, and declined creates
  free their paths. Requests wait on one lead chosen in turn and pass on
  within membership and departure writes.
- **Breaking:** request revision requires `proposal_id`; Knowledge decisions
  take a proposal UUID. CLI request revision takes `--proposal-id`, and
  approve/reject take proposal targets. Request reads show their children and
  assignment history.
- Last-Owner org departure promotes active Admins, otherwise active first
  takers or fallback takers, before passing waiting requests on. Multiple
  Owners can manage Owner membership while retaining an Owner.
- **Breaking:** the web process serves OAuth consent at the unchanged
  `<web base>/oauth/authorize` address. `lorebayd` proxies every page and
  serves no page without `web_process_url`; web and API origins may differ.
  The daemon's `embedded_pages` function and `run` page argument are removed.
- **Breaking:** Knowledge and request commands take record-first targets and
  command-scoped `--space`, use namespace routes and print bare records or
  JSONL lists. Existing Knowledge entries use keys, IDs or text references;
  proposals retain target-name input. File-content writes retain an input
  digest with their retry key.
- **Breaking:** `file download` replaces `file url` with authenticated content
  download into an existing directory, defaulting to the current directory;
  only `--replace` permits overwriting. Remove unsupported `file delete` and
  `knowledge deleted`, and obsolete task/checkpoint deletion instructions
  from the shipped skill and installation guide.
- **Breaking:** MCP answers at one address per namespace, `bases.mcp`
  followed by `/` and the namespace's slug, such as
  `https://lorebay.example.com/mcp/team`. Each address has its own protected
  resource metadata, which lists `bearer_methods_supported`. An agent's token
  works only at its own namespace's address, current or retained slug;
  another namespace's address answers 401 with a challenge naming the called
  address. A browser that opens an address goes to
  `agents?namespace=<namespace>` under the web base. The bare MCP base answers
  404, and an authorization or token request naming it as `resource` is
  refused with `invalid_target`. Read the base from `GET /v1/discovery`.
- **Breaking:** CLI space, member, task and user commands use namespace and
  space references,
  JSON lines and cursor paging; task checkpoints read through `task outline`.
  Task and checkpoint deletion and task result-history commands are removed.
- **Breaking:** `lorebayd` defaults `release.sign_in_security`,
  `release.account_deletion`, `release.appearance`,
  `release.single_key_shortcuts`, `release.notifications`,
  `release.unsubscribe`, `release.inbox`, `release.live` and
  `release.presence` to false; configuration can turn each on. Recreate
  databases that recorded `m20261201_17_create_profile`.
- **Breaking:** the create-accounts migration adds an outside-session index
  and records first-sign-in and new-device history. Recreate disposable
  databases that already applied the earlier auth schema.
- File and task deletion record each stored location in a durable bytes row
  before deleting its owner; storage jobs remove the bytes.
- **Breaking:** File content uses authenticated namespace upload and content
  routes under the API base; `/files/{location}` and the server's signed URL
  lifetime, upload size, concurrency and idle-timeout settings are removed.
- **Breaking:** `DELETE /v1/spaces/<space>/tasks/<task>/files/<key>` is
  removed. The server no longer reserves `/v1/spaces` or serves any built-in
  route under it.
- **Breaking:** the device authorization answer names
  `<web base>/sign-in/code` and `…?code=<user code>`, the app's code page;
  `lorebayd` serves no device verification page.
- The server registers Core's saved file locations and tenant file purge
  with its erasure registry.
- **Breaking:** auth routes (`/v1/sign-in`, `/v1/me/sessions/refresh`,
  `/v1/authorization-request`, `/v1/authorization-decision`, `/v1/me/sessions`
  and device request approval) and `VerifiedCaller` answer contract
  `application/problem+json` errors (`validation.malformed`,
  `validation.payload_too_large`, `validation.unsupported_media_type`,
  `validation.failed`, `auth.unauthorized` with `WWW-Authenticate: Bearer`)
  and plain JSON bodies without the `data` envelope.
- **Breaking:** device sign-in approval moves from
  `POST /v1/device-sign-in-request` and `POST /v1/device-sign-in-decision`
  to `GET`/`POST /v1/me/device-requests/{user_code}` on the Internal listener
  only behind `cli_sign_in`, taking `confirm` or `decline` and recording
  `CreateCliSignIn`.
- **Breaking:** wrong passwords and unknown or inactive accounts on
  `POST /v1/sign-in` answer 401 `sign_in.failed` with `exit_code: 3` and
  `WWW-Authenticate: Bearer`; rate limits answer 429 `sign_in.locked` with
  `retry_at`; `POST /v1/me/sessions` aligns `sign_in.failed` (`exit_code: 3`)
  and body errors (`validation.*`).
- **Breaking:** an ended browser session whose row still exists answers 401
  `session.ended` on Internal, including `/v1/me/sessions/refresh`; a CLI
  sign-in unused for 90 days answers 401 `cli_sign_in.ended` with `device`
  and `host`.
- **Breaking:** `POST /oauth/token` limits request bodies to 64 KB and 10
  seconds; OAuth protocol timeouts answer 503 `server.timeout` in the
  contract problem shape with `no-store` cache headers.
- **Breaking:** an agent's authorization request requires `resource` naming a
  namespace's MCP address (`invalid_target` when missing, malformed, unknown, or
  outside the caller's namespaces) and binds the issued code and agent sign-in
  to that tenant; `lorebay-cli` is refused at the authorization endpoint
  (`unauthorized_client`) and signs in with `lorebay login --device`;
  person-only refusals answer `caller.person_only`.
- **Breaking:** access tokens carry `aud` as a JSON array (`[MCP base, API
  base]` for agents, `[API base]` for CLI and browser sessions) and `tenant_id`
  on CLI and agent tokens; browser session tokens and session refreshes are
  accepted on the Internal listener only; `oauth_code` drops
  `person_sign_in_id` and makes `oauth_client_id` and `agent_name` required
  (recreate existing databases).
- Work processes run the storage purge job every second and the orphan scan at
  startup and daily over `storage.root`, so key and bytes purges written by
  erasures (an org tenant's or an account's deletion) now run when due; with
  an S3 journal bucket every process re-applies the erasure journal at start,
  before its roles, and refuses to start when the journal's mark is more than
  41 days old; an invalid `storage.root` refuses start on S3, as on local
  disk, and the refusal names `storage.root`.
- `users_file` entries (one entry per sequence item) are checked against the
  tenant slug rules, repeats and the effective org slug, naming the file path,
  line number, username and reason on failure.
- `GET /v1/discovery` reports `null` for not-offered `flow_modes` while keeping
  their keys, and lists password and device code `sign_in_methods` only when
  `users_file` is configured.
- Sign-in cleanup (`SignInCleanupJob` and `remove_expired_credentials`) deletes
  expired authorization codes, CLI and agent sign-ins (including 90-day-idle
  CLI sign-ins), device sign-in requests, replaced refresh token history and
  unused OAuth clients in batched writes recorded through Core's
  `finish_write`, skipping deleted tenants and keeping clients referenced by
  their codes.
- CLI sign-ins record `last_used_at` at hourly resolution in a bounded write
  on accepted calls and expire after 90 days of inactivity across API calls
  and refresh.
- CLI and agent sign-ins, OAuth authorization codes and approved device
  requests bind their tenant; CLI sign-ins also bind their linked org person,
  `last_used_at` and device name `Lorebay CLI`, preserved across refresh.
  Existing databases must be recreated.
- Registered jobs run in their configured process roles under the selected
  `jobs.leases` adapter. Work processes start retention and credential cleanup,
  and the daemon's four cleanups share Postgres advisory leases across
  processes on their configured intervals.
- Core timer configuration accepts whole durations in seconds, minutes, hours
  or days: `claim_lease` (30m), `quiet` (4h), `quiet_early` (30m),
  `request_reminder` (4h), `lapse` (24h), `digest` (24h), `sign_in_unused`
  (45d), `sign_in_disconnect` (90d) and `oauth_client_unused` (7d).
  `timers.oauth_client_unused` replaces `unused_client_lifetime_seconds`,
  reducing the default unused OAuth client lifetime from 30 days to 7 days.
- The 501 `server.feature_unsupported` detail reads
  `This Lorebay server doesn't support <feature>.`, with underscores in the
  feature name written as hyphens.
- **Breaking:** server configuration uses `bases.web`, `bases.api`,
  `bases.mcp` and optional `bases.previews` instead of `public_url`.
  Public routing follows those bases across shared or separate origins;
  omitted API and MCP bases derive from the web origin. Invalid URLs,
  unreserved prefixes, path segments with route syntax and overlapping bases
  refuse startup. Origins must have distinguishable authorities. Root web may
  contain other bases; equal bases are refused. An omitted web base logs its
  loopback default once. Preview misses stay native.
- **Breaking:** OAuth issuer and protocol endpoints use the API base;
  the authorization page stays on web and uses the configured API path. While
  serving this embedded page, `lorebayd` refuses an API origin different from
  web. Authorization-server and
  protected-resource metadata mirror on every web, API and MCP origin.
  Protected-resource metadata follows the `mcp` release gate. Access
  tokens carrying the former issuer are rejected.
- With the local blob store at its default path, `lorebayd` startup creates
  `blobs/` in its data directory.
- **Breaking:** `identity.hash_key` is required: 64 lowercase hexadecimal
  characters, shared across processes. Missing or invalid keys refuse startup.
  The native installer generates it in a `root:lorebay` 0640 config; Docker
  requires `HASH_KEY`. Keep the key with backups.
- Identity limits use keyed HMAC-SHA-256 keys and the listener's client
  address; shipped nginx forwards that address through trusted proxies.
  SQLite keeps counters in memory; Postgres shares them across restarts
  and processes. A limiter database timeout answers 503 `server.timeout`
  with `Retry-After: 1`.
- **Breaking:** `identity.login_rate_limit` and
  `identity.login_rate_window_seconds` are removed; unknown keys inside a
  section refuse startup. Failed password sign-ins wait 1 second doubling up
  to 15 minutes after 5 failures per address, and up to 1 minute after 10
  failures per username, within 15-minute windows, checked before verifying
  passwords and refusing with 429 `auth.rate_limited` and `Retry-After`.
  Successful sign-in resets only the address count.
- Device verification (`POST /v1/device-sign-in-request` and
  `POST /v1/device-sign-in-decision`) checks the wrong-code limit before
  lookup, counts only unknown, expired or already decided codes, and returns
  404 `not_found.generic` instead of 400.
- Item keys use one letter: tasks `T-1`, Knowledge entries `K-1`, requests
  `R-1` and files `F-1`.
- Web API task, Knowledge, request and file paths take an item's key or its
  ID, on reads and writes; a key needs the space in the path.
- The task outline replaces the scratchpad on the Web API:
  `GET /v1/namespaces/<namespace>/spaces/<space>/tasks/<task>/outline`, the
  `include_outline` query and the `outline` field.
- Knowledge refuses an entry name, or a list prefix, whose first level is
  shaped like an entry key, such as `k-3`, and file registration refuses a
  file name whose first level is shaped like a file key, such as `f-3`.
- Existing databases must be recreated: `create_server` now creates
  `server_setting`.
- The first start creates the org with a generated ID and no creator;
  a changed `org.name` or `org.slug` renames it at the next start, and the
  old slug stays retained, claimable by no other namespace.
- `lorebayd readiness` probes the Internal listener.
- A tenant's name may have up to 100 characters.
- A slug held by one namespace, current or retained, is refused to every
  other.
- Existing databases must be recreated: the tenancy tables changed.
- **Breaking:** `internal_listen_address` and `render_listen_address` have
  no default and are required when roles open their listener. The default
  roles require both; Docker and the native installer set both.
- **Breaking:** a process with only `serve` or only `work` in `roles`
  refuses to start on SQLite, naming `roles`, and on Postgres with
  `in_process` job leases, naming `jobs.leases`. Run both roles in one
  process, or use Postgres and set `jobs.leases` to `postgres` in every
  process.
- **Breaking:** `lorebayd` groups identity, storage, jobs, telemetry, org
  and HTTP configuration into sections. `logging.level` is replaced by
  `telemetry.log_filter`; environment variables use `LOREBAY__`.
- **Breaking:** `database_url` is required and selects SQLite or Postgres.
  Invalid, missing or transient values refuse startup naming the key.
  `readiness` loads and validates the same full configuration.
- The native installer takes optional `--org-slug` and `--org-name`, and
  the Docker deployment optional `ORG_SLUG` and `ORG_NAME`.
- **Breaking:** `lorebayd` writes logs to stdout instead of stderr.
- Unknown keys inside known config sections refuse startup naming the key.
  `users_file` is optional; without it, no password account provider is
  configured, password sign-in is refused and discovery lists no sign-in
  methods, while previously stored accounts remain.
- Startup refuses duplicate routes, jobs, lease keys or purge functions,
  invalid notification declarations, host routes outside reserved roots or
  colliding with server routes, and host migrations changing server table
  columns, dropping those tables or referencing them with foreign keys,
  naming each item.
- Server and identity writes use the database's one-second write bound on
  SQLite and Postgres. A commit started within the bound can finish.
- SQLite earlier-release refusal messages identify `database_url` without
  exposing its value or a data-directory path.
- Task, scratchpad and person-request list cursors with times after
  9999-12-31 are now refused instead of answering 200 pages: the Web API
  answers 422 `validation.failed`, and MCP `validation.failed`.
  Person-request cursors with negative times make the same change.
- `lorebayd` startup and shutdown log messages are now `listening`, `ready`
  and `stopped`, under the `lorebay_server` target.
- `lorebayd` uses native ID and time columns for Core and auth data. Start
  with an empty data directory or Postgres database; existing data is not
  migrated.
- Data directories and Postgres databases written by earlier releases are
  refused at startup. Start with an empty one; the users file recreates the
  accounts. This refusal takes precedence over users-file errors.
  `lorebayd` also refuses databases written by a newer build, naming a
  migration this build does not know.
- `lorebayd` maps users-file usernames in `lorebayd_users_file_account` under
  its `lorebayd_migration` Host table; removal retains historical attribution
  and a re-added username keeps its account and person ID without prior
  memberships or CLI and device sign-ins. Existing databases must be recreated.
- **Breaking:** `tenant_slug` becomes `org.slug`, beside `org.name`; they
  default to `team` and `Team`, and a start that uses a default says so in
  its output. A tenant slug has 1 to 63 lowercase ASCII letters, digits or
  hyphens; a reserved word, or any word of one or two characters, is
  refused, and a reserved `org.slug` refuses startup naming the key. A changed
  name or slug renames the same org at the next start. `org.bootstrap`, on
  by default, can turn bootstrap off; then a users file refuses startup
  naming `users_file`. An empty users file also refuses startup naming
  `users_file`.
- Image smokes for x86_64 and aarch64 run by hand in the `Image Smoke`
  workflow instead of on pull requests; releases still smoke both images.
- The native installer supports x86_64 Debian 12 and Ubuntu 26.04, and
  refuses earlier Ubuntu releases.
- Existing databases must be recreated: spaces are addressed by slug and
  carry no number. A space's slug is unique in its namespace; `settings` is
  refused; a create without one derives it from the name and needs one when
  the name has no ASCII letters or digits. A renamed space's old slug
  resolves to it until another space claims it. Creating or renaming onto
  another space's current slug answers 409 `space.slug_taken` with a free
  suggestion. Space answers carry `slug` in place of `key`, and
  `lorebay space` shows it.
- **Breaking:** MCP `get_task` names its task by `task_id` alone, instead of
  `space` and `key`, and takes `include_outline` instead of
  `include_scratchpad`. Task answers carry `outline` instead of `scratchpad`.
- **Breaking:** `lorebay login` takes a server's host or any of its bases,
  reads `GET /v1/discovery` at that origin and keeps every base it lists
  with the sign-in. Commands call the API base, OAuth metadata comes from
  it, and credentials go only to the listed bases' origins. A sign-in saved
  by an earlier build must sign in again.
- **Breaking:** The Web API serves namespaces, spaces, space members and
  people under `/v1/namespaces/<namespace>`: `GET /v1/namespaces/<namespace>`
  (`id`, `slug`, `name`, `kind`), `GET` and `POST …/spaces`, `GET` and
  `PATCH …/spaces/<space>`, `GET` and `POST …/spaces/<space>/members`
  (`person`, `role`), `PATCH` and `DELETE …/members/<member>`, and
  `GET …/people`. Nothing answers on `/v1/spaces`,
  `/v1/spaces/<space>`, its `members` routes or `/v1/users`.
- **Breaking:** These routes answer lists as `items` and `next_cursor`, taking
  `limit` (1 to 100, 25 by default) and `cursor`; records without an envelope;
  and refusals as problem documents with `<category>.<reason>` codes and
  `exit_code`.
- **Breaking:** Adding a person already in a space answers 200 with their
  member record and changes nothing; removing a member answers 204.
- **Breaking:** A path with no route answers 404 `not_found.generic`, and a
  method its path doesn't take answers 405 `validation.method_not_allowed`,
  each with `detail` and `exit_code`.
- **Breaking:** Knowledge entries move under
  `/v1/namespaces/<namespace>/spaces/<space>/knowledge`: `GET` and `POST`
  on the list, `GET`, `PATCH` and `DELETE …/knowledge/<entry>`, where
  `<entry>` is a key or an ID, `?r=<version>` for a past version,
  `GET …/<entry>/history`, and `POST …/<entry>/restore` with
  `{from, version}`: the version to restore and the version in force.
  Nothing answers on `/v1/spaces/<space>/knowledge`, its `entry`,
  `by-key`, `deleted`, `versions` or `rollback` routes, or the `?name=`
  form.
- **Breaking:** Agents move under `/v1/namespaces/<namespace>/agents`;
  `POST …/agents/<agent>/disconnect` replaces `DELETE /v1/agents/<name>`
  and answers 204. `created_at` is an RFC 3339 time.
- **Breaking:** These routes answer lists as `items` and `next_cursor` with
  `limit` and `cursor`, and refusals as problem documents.
- A browser session acts in the namespace its address names when its
  account has a person there; other addresses keep the bootstrap org.
- **Breaking:** the `lorebayd` image runs on Node.js 26.13.1 (slim) and
  carries the web process, `@lorebay/app`'s standalone output. Docker
  Compose runs it from the same image as a second service, `web`, which
  `lorebayd` proxies pages to through `web_process_url`; the web process
  calls `lorebayd`'s Internal listener on the Compose network, which no
  port publishes. Compose requires `ACTIONS_KEY`.
- **Breaking:** Tasks, their outlines and requests answer under
  `/v1/namespaces/<namespace>/spaces/<space>`, in the list and problem shapes
  of the other namespace routes. `PATCH …/tasks/<task>` changes `title` and
  `result`; `POST …/tasks/<task>/finish` takes `state` `done` or `failed`
  (with `reason`), and `POST …/tasks/<task>/cancel` takes `reason`.
- **Breaking:** Knowledge change requests are made with
  `POST …/knowledge/propose`, which takes an optional `task_id`, and decided
  with `POST …/knowledge/proposals/<proposal>/approve` or `…/decline`;
  `POST …/requests/<request>/revisions` revises a request.
- **Breaking:** Deleting a task or a checkpoint, `…/tasks/<task>/results` and
  setting `working`, `waiting` or `planned` through the Web API are gone; a
  task's result versions read through
  `GET …/tasks/<task>?include_results=true`.
- **Breaking:** Times in Web API task and request answers are RFC 3339 UTC
  strings with milliseconds.
- A space's ID names it wherever its slug does on the Web API. Space,
  Knowledge entry and list row, request, request target and file answers carry
  `id`, the object's ID; a Knowledge folder row carries none.
- **Breaking:** MCP tools name objects by ID alone. `space_id` replaces
  `space` on `create_task`, `list_tasks`, `list_knowledge` and
  `list_requests`; `get_task` no longer takes `space`; `get_request` and
  `revise_request` take `request_id`; `get_knowledge` takes `entry_id`, or
  `space_id` with `path`; `create_request` takes `target_entry_id` instead of
  `target_key`; `get_file_url` takes `file_id`. A slug or a key answers not
  found. `create_request`, `get_request` and `revise_request` answers add
  `space` and `from_task_id`. `list_requests` advertises the request card URI.
- **Breaking:** MCP `upload_file` replaces `create_file` and `complete_file`.
  It starts a file with `task_id`, `name`, `description` and `size`, takes up
  to 1 MiB inline as `content` with `encoding`, and reports a store with
  `store_id` and `sent`.
- `lorebay request show` prints `Decisions` for the request and for each
  proposal: the decisions the server offers the caller.

### Fixed

- Password sign-in through a hosted account store answers the store's refusal
  instead of `500 server.internal`: `403 sign_up.not_allowed` where the sign-up
  policy refuses a new account, `403 sign_up.provider_email_unverified` where
  the provider gives a new account no verified email, and
  `401 caller.account_deleted` for a deleted account.
- Startup bounds each erasure-journal network call at five seconds and names
  a timed-out step. Lock-check timeouts log the journal bucket and step.
  Duplicate job or lease keys among known jobs are refused before creating
  the data directory or running migrations; collisions with the purge job or
  orphan scan are checked after the store opens.
- Inline UTF-8 uploads of up to 1 MiB accept JSON that escapes every byte,
  and downloads preserve those bytes. Local file reads, listings and deletes
  stay inside the storage directory, and reads refuse special files promptly.
- Direct Knowledge writes check space membership before caller kind, so
  agents cannot distinguish private spaces they have not joined from missing spaces.
- Session-start Rule notices describe only the current active content version.
- Profile renames record `ChangeTenant` before `ChangeProfile`, and all
  non-confirming username changes enforce the store's `username_change` feature.
- Password browser sign-ins record one event atomically, distinguishing first,
  known-device and new-device sign-ins; failed attempts and session reuse do not
  record events. Notification HTML supports an escaped, optional hidden
  preheader; plain-text messages are unchanged.
- Space Owners can add any role. Admins can add, change and remove Admins,
  Contributors and Viewers, including themselves; only Owners can grant or
  change Owner roles. Removing or demoting the last Owner is refused.
- Checkpoint bodies accept 20,000 Unicode characters. An over-limit refusal
  names the task, actual length and limit, and advises storing the rest as
  a file; length is checked after access and again after secret removal.
- Confirming a suggested username on the first sign-in page goes on to the
  sign-in's destination instead of reporting a failure: the web reads the
  account inside the answer. Refusals from routes only the web calls, the
  Internal sign-in, CLI sign-in approval and consent routes, carry no
  `exit_code`, their 405, body and release-gate refusals included; routes a
  command reaches keep it.
- Unreleased Web API routes return `agent_sign_in.ended` for an agent
  whose sponsor left or was removed, replacing `server.internal`.
- Named-agent joins, renames and lead decisions emit their specified audit
  events; failed and consent-only attempts are not recorded as joins.
- Removal endings notify sponsors of agent disconnections, keep link
  ending timestamps, and name authorization-code replay `code_replayed`.
- Session-start returns pending admissions beside readable spaces, preserves
  caller and Host refusals, and omits the unsupported spaces cursor.
- Auth and Web API share caller and agent membership problem mappings,
  including `access.role_not_allowed` for a refused role.
- Session-start reads supported task details in bulk per space page while
  preserving task policy decisions, membership checks and outline cursors.
  The built-in agent-space guard runs once in each page's read snapshot.
- Pending agent joins remain decidable when their sponsor becomes a Viewer;
  departure still withdraws taskless knowledge requests. Oversized session
  keys on all MCP tools return a validation refusal, and concurrent
  agent controls preserve the deleted-account refusal.
- Task titles, results, checkpoints, keywords and state reasons; task,
  Knowledge, request, waiting-request and space-file filters; space names
  and About lines; agent file names, descriptions and the `text` field; and
  person usernames, person names and tenant names reject NUL bytes before
  database operations. The Web API returns `422 validation.failed`; MCP returns
  `validation.failed`, keeping
  `task.reason_invalid` for state reasons. Invalid person names also return
  `422 validation.failed` through Auth instead of an internal error.
- Host routes with `:` or `*` path segments fail startup with
  `InvalidRoutePath` before any store or data directory opens.
- Serving processes mount only their assigned surfaces on the Internal
  listener (`/v1`, discovery, `sign_in`, `cli_sign_in`, host routes and
  health), returning 404 `not_found.generic` for OAuth, MCP and pages.
- Overlapping starts on one database create or find one bootstrap org.
  Concurrent user synchronizations reuse each new username's person ID.
- IDs are accepted only in the canonical lowercase, hyphenated form.
- `lorebayd` waits up to 30 seconds for a pool connection and returns 503
  `server.timeout` with `Retry-After: 1` when acquisition times out.
- `lorebay` allows 35 seconds for a server request so it can receive a pool
  timeout response, while connecting still gives up after 10 seconds.
- Disconnecting an unknown agent through the Web API returns 404
  `not_found.generic`. Another person's agent receives the same answer.
- A space change naming only values the space already holds records no write.
- Password sign-ins run at most one password check per CPU at once in each
  process; the rest wait for a free slot. Holding a slot, a sign-in checks
  the sign-in limits again and, while either waits, answers `sign_in.locked`
  without checking the password, so a concurrent batch counts at most the
  slot count less one failures past a limit. A sign-in whose client goes
  away keeps its slot until its password check ends, and a wrong password
  still counts.
- Refresh token retries within 10 seconds of rotation across browser sessions,
  CLI sign-ins, and agent sign-ins return the rotated refresh token with a
  fresh access token instead of revoking the credential; reuse at or after 10
  seconds ends the owning sign-in, and expired successor ciphertexts are
  cleared after 10 seconds while keeping the token hash until original expiry.
- Concurrent sign-in endings, OAuth authorization code exchanges, member
  removals, and credential cleanup serialize in parent-first lock order
  without Postgres deadlocks.
- Knowledge summaries and content containing NUL bytes answer
  `422 validation.failed` over the Web API and `validation.failed` over
  MCP. Knowledge request decline reasons containing NUL bytes also answer
  `422 validation.failed` over the Web API. These inputs no longer fail on
  Postgres with `500 server.internal`.
- Web task lists show `Quiet` with the quiet duration for quiet working tasks
  while non-quiet tasks with lapsed claims stay `Working`; task pages show the
  server's quiet wording in status, list every active holding request on
  `Waiting` tasks (oldest in status, remaining holds in `Facts`), and render
  non-canonical cancel warnings verbatim without extra client consequences.

### Removed

- **Breaking:** MCP `create_request` drops `wait`. Knowledge proposals and
  their decisions never change task state.
- Discovery no longer lists `board`, `goal_map`, `returned_failed` or
  `target_readings`.

### Library

- `lorebay-core` adds `CreatedTask::into_task_write` to project the newly
  created task inside its creation transaction.
- **Breaking (Library):** `lorebay_core::change_task` (shared by MCP
  `change_task` and agent Web API `PATCH .../tasks/{task}`) refuses to change
  a `Planned` task with `task.state_invalid`; it used to accept title edits.
  Claim the task first.
- **Breaking (Library):** `ServerConfig` adds `server_admins` (`ServerAdmin`,
  validated at load). The builder refuses a Server admin the users file doesn't
  hold. `UsersFileAccounts::add_admin`. `apply` refuses a named username another
  account holds, joins named people as `admin` (on rejoin too), and promotes
  active named people through the new `lorebay_core::change_person_with_role`.
- **Breaking (Library):** `lorebay_core::Caller` adds `person_sign_in_id`, the
  browser session or CLI sign-in a person calls through.
  `CallerResolver::personal_context_access_in_transaction` answers
  `PersonalContextAccess`: `Person`, `PersonalTool` or
  `Ineligible(IneligibleReason)`. Its default is `Ineligible(Unverified)`;
  `lorebay-auth`'s resolver reads live sign-in state in the transaction.
- **Breaking (Library):** `lorebay-core`: `rule_knowledge` returns
  `KnowledgeWriteOutcome<KnowledgeRuleChange>`; `approve_person_request` returns
  `ApprovePersonRequestOutcome` (`Done` or `Waiting(StepUpWait)`);
  `KnowledgeChanges::new` takes `rule: Option<bool>`; `KnowledgeProposal` adds
  `rule_change` and `new_rule`; retires `KnowledgeError::RuleApprovalRequired`;
  `space_knowledge_proposal` adds the nullable `new_rule` column.
- **Breaking (Library):** `lorebay-core`: `create_knowledge_entry`,
  `change_knowledge_entry`, `delete_knowledge_entry`,
  `roll_back_knowledge_entry`, and `move_knowledge_entry` now return
  `KnowledgeWriteOutcome<T>` (`Direct` for Owners/Admins,
  `Proposed(Box<SubmittedPersonRequest>)` for Contributors).
- **Breaking:** Core proposal reads include the RFC 8785 SHA-256 hash of path,
  name, summary and body, structured decline reasons and proposal/hash bounds.
  Approval and rejection inputs bind that hash. Core and MCP proposal refusal
  codes now use the `knowledge` category. Problem documents optionally include
  the current proposal for `knowledge.proposal_changed`.
- **Breaking (schema):** The requests create migration adds nullable proposal
  decline fields and the stale state, and permits declines without words.
  Recreate development databases.
- `lorebay-server` adds `ServerBuilder::sign_up_policy`, which replaces the
  configured policy on every path that decides a new account and in
  discovery's `sign_up`. A Host may wrap `default_sign_up_policy`. Existing
  accounts sign in without asking it.
- `lorebay-auth` adds `SetupLinkUsedCallback`, registered with
  `ServerBuilder::on_setup_link_used`. Every fresh acceptance that uses a
  setup link calls it once in its own transaction, before in-write consumers,
  whether the person is added or already in. A retry after a rollback calls
  it again; a replay does not. Its error fails the acceptance, and a Host
  that supplied the transaction must roll it back.
- **Breaking:** Hosts re-export the personal and namespace Settings layouts
  and compose sections with `SettingsSection`. Shared Settings views draw
  section content only and require compact layout props; account adapters
  also supply `guardChange`. Gate answers without a viewer render outside
  the shell; host navigation supplies current section labels in the frame.
- **Breaking:** `@lorebay/web` gates, matches and navigates host pages alongside
  shared pages, including named search, nav modes and declared live hints.
  Host context and endpoints retain host surface names; role choices honor
  their optional surface while preserving a holder's label.
- **Breaking:** `lorebay-auth` adds `offer_changed` to `SetupLinkGiven`.
  A role-only renewal raises the revision even when the Host's extra-change
  flag is false. Addressed links require an account store offering verified
  addresses. Browser acceptance and replay identify their channel as `web`.
- **Breaking:** Core's caller-policy context names an AddPerson origin, and
  its entitlement subject carries the verified account, role and setup-link
  offer. Auth exposes issuance, caller reads and acceptance inside a Host's
  transaction, with canonical address normalization and configured keyed
  hashes. A new join's `person.added` metadata names its setup link;
  `already_in` consumes the link without another person event or role change.
- **Breaking:** `list_namespace_tasks` omits spaces whose `list_tasks`
  caller policy refuses, before paging. A namespace-wide denial still returns
  the Host's refusal; per-space denials omit that space and its tasks.
  Allowed-space queries use bounded batches and preserve global activity order.
- **Breaking:** `lorebay-storage` bounds journal lock checks, page requests and
  entry reads, including response bodies, at five seconds each.
  `lorebay-server` refuses duplicate job or lease keys among known jobs before
  directory or database setup; collisions with the purge job or orphan scan
  are checked after the store opens.
- **Breaking:** `lorebay-storage` reads, listings and deletes follow no
  symbolic link below `storage.path`, including staged-upload cleanup.
  Reads refuse nonregular files with `NotFound` without waiting; deleting
  a linked leaf removes only the link. The configured root may still be a
  link, and empty-range reads keep their existing empty stream.
- `lorebay-web-api` admits up to 6,356,992 bytes on inline upload starts,
  allowing all JSON escaping within the 1 MiB decoded-content limit.
- **Breaking:** `RoleChange::Changed` carries `before`/`after` org roles,
  and `WriteSubject::PersonChange` names the target and proposed delta.
  `lorebay-auth::change_org_person_in` shares the people route's name/role
  change inside a host write, checks Entitlements against old state, and
  records role metadata with the caller's channel. Existing people PATCH
  and DELETE policies and consumers receive the caller's account and original
  channel, including removal's agent cleanup events. Authorized role PATCHes
  against a deleting target return 404; unauthorized callers retain 403.
- `lorebay-auth::change_org_person_checked_in` changes an org person as
  `change_org_person_in` does, and runs a host's async check once under the
  change's account, tenant and link locks, before anything changes. The
  check gets the write transaction, the caller with its channel, the
  namespace, the person and the current and proposed org roles. Its typed
  refusal reaches the caller unchanged, and the result carries the person
  and role from before the change.
- **Breaking:** `lorebay-core::change_person_grants` joins a person change in
  the same write that left that person as they were, instead of starting
  its own operation. In an existing tenant the write now succeeds where it
  failed; in a tenant the write created, the grant change now carries the
  person change's caller. It records `person.grants_changed` only where a
  grant changes.
- **Breaking:** `lorebay-core::RefusalKind` adds `Conflict`, which returns
  409 with the host's problem code and sentence for writes and previews.
- `lorebay-auth` exposes `org_role_in`, `active_org_admins_in` and
  `org_members_in` on a supplied connection or transaction. Reads stay in
  the given tenant and omit removed people; member facts include only
  verified addresses and mark accounts whose deletion has started.
- `lorebay-auth::create_org_in_write` creates an org, creator and optional
  first space inside a host's write, committing or rolling back with its rows.
- **Breaking:** `NewTenant` requires `kind` and `creator_account_id` inputs.
  `CreateTenant` gives Entitlements its creating account as subject;
  `tenant.created` adds `creator_account_id` and `tenant_kind` metadata,
  retaining schema version 1. Accountless creation records a null account;
  Personal provisioning keeps its separate creation path.
- **Breaking:** `lorebay-core` removes `PersonRequestSource::WaitingTask`
  and `space_task::Model.waiting_request_id`, adds `TaskAccessError::Waiting`
  naming holding requests, and exposes `TaskRead.waiting_requests` with
  `TaskWaitingRequest` and `TaskWaitingPerson`.
- **Breaking:** `lorebay-core` proposal inputs carry `VersionedKnowledgeTarget`
  for changes and deletions and optional rationale. `KnowledgeProposal` exposes
  rationale, `KnowledgeError::VersionChanged` carries `current_version`, and
  `KnowledgeInputError` adds `MultipleLines`, `NotAccepted` and
  `UnknownVersion`.
  `PROPOSAL_RATIONALE_MAX_CHARACTERS` exports the 200-character limit.
- **Breaking:** `lorebay-core` adds `AgentFileError::SecretFound` and
  `AgentFileError::ScanUnfinished`, serializes `AgentFile.scanned`, and scans
  text and PDF uploads before publishing their versions. Its file migration
  adds `end_detail` and the scan refusal codes. `SpaceFileSummary.kind`
  classifies env files as code, TSV as CSV, and flat ODF files as their
  Office kinds.
- **Breaking:** `lorebay-http` projects OpenAPI documents with
  `filter_openapi`, removing unreachable reusable components and schemas.
  `public_openapi` applies the same reference-preserving projection.
  Shared parameter and response references survive operation removal, and
  enabled aliases retain operations from disabled concrete routes.
- **Breaking:** `lorebay-server::ServerError` adds
  `UnregisteredOpenApiPath { path }` for a Host document outside its registered
  route prefixes, refused before listeners or storage open.
- `ServerBuilder::openapi` registers a Host document. Server documents include
  Inbox counts, discovery and the public-reference endpoint, omit
  operations behind disabled surfaces and retain schemas used by other operations.
  Both `/v1/openapi.json` URLs describe the Public versioned API alone.
- `lorebay_notifications::openapi()` exports the Inbox counts contract for Hosts.
- **Breaking:** `WriteOperation` adds `WithdrawRequest`, and
  `AgentMembershipError` adds `Withdrawn`; Hosts matching these exhaustive
  enums must handle the additions. `withdraw_person_request` accepts a
  `PersonRequestTarget` and optional proposal ID. A later proposal decision
  or revision refuses withdrawn requests with `request.already_withdrawn`.
- **Breaking:** `lorebay-core` adds `WriteOperation::DeleteSession`.
- `lorebay-core` adds `AccountCall`, defaulted `CallerPolicy::allow_account`,
  and `LibraryState::{allow_account_call, allow_account_write}` for account
  writes.
- **Breaking:** `lorebay-auth` records Personal namespace renames before profile
  changes and enforces `AccountFeature::UsernameChange` on non-confirming
  renames.
  `ProfileChange` adds optional `time_zone`; `ProfileError` adds `Caller` and
  `InvalidTimeZone`. `session_routes` mounts password creation separately
  through
  `create_session_route`; session list and delete method routers are
  exported.
- **Breaking:** `lorebay-server` reserves the `sign_out` problem category.
- `lorebay-http` exports `WriteOutcome`, `OutcomeResponse` and `WriteResult<T>`.
- **Breaking:** `lorebay-problem` exports `PreviewItem` with `Line(String)`
  and `Record(BTreeMap<String, serde_json::Value>)` variants. `Problem` and
  `ProblemDocument` gain `preview: Option<Vec<PreviewItem>>` for ordered
  confirmation previews. Add `preview` to struct literals of either type.
  Both builders default it to `None`, which omits `preview` from JSON.
  An explicitly empty preview emits `[]`. OpenAPI describes `preview` as an
  optional, non-nullable array of strings or objects with arbitrary JSON
  values.
- **Breaking:** `lorebay-core` renames `TaskFilters.own_open` to `own` and
  removes `TaskFilterError::PersonConflict` and `TaskFilterError::StateConflict`.
  Ownership narrows task lists alongside explicit filters. `own=true` with
  `claimable=true` returns an empty list for permitted readers. `claimable`
  with `person`, `agent` or `state` still returns `ClaimableConflict`.
- **Breaking:** `lorebay-notifications::RenderedText` adds the optional
  `preheader: Option<String>` field. Existing struct literals must add
  `preheader: None`; builders default it to `None`. Password sign-in events are
  available with the `first_sign_in`, `new_browser`, `browser` and `system`
  metadata fields.
- `lorebay-core` exposes `validate_reason_characters` so transports can apply
  the existing task-reason validation before resolving write targets.
- `lorebay-core` exports shared `WriteCall`, `Written`, `write_once`, and
  `find_repeat`, moved from `lorebay-mcp`, and transaction-taking space,
  member and join write variants. It adds keyed agent removal and the
  target-resolution and batch-read helpers used by HTTP replay.
- **Breaking:** `lorebay_core::Caller` adds optional `account_id`, and
  `PendingAgentJoin` adds `space_id`. Public exhaustive error enums add
  `AgentMembershipError::Idempotency` and `ProfileError::Idempotency`.
  `authorize_repeat` now checks each write's caller kind and exact role or
  task-owner/approver access rule.
  `lorebay-web-api` claims and replays every verified-caller write and makes
  `RevisedResponse.was_outdated` optional, omitted on repeat. The auth device
  request status CHECK now also permits `used`; no entity shape changes.
  Recreate databases that applied the earlier auth create migration.
- `lorebay-types` adds `HiddenTextKind`, `hidden_chars` and
  `html_comment_length` for shared hidden-text classification in text writes
  and file extracts.
- **Breaking:** `lorebay-core` text writes strip hidden text before storing it
  and report counts and locations in `removed`. Stripping that leaves required
  fields empty or invalid under their existing whitespace rules returns a
  validation error.
- **Breaking:** `lorebay-core` sets `KNOWLEDGE_SUMMARY_MAX_CHARACTERS` to 120
  and `CHECKPOINT_MAX_CHARACTERS` to 20,000. It replaces
  `KNOWLEDGE_CONTENT_MAX_BYTES` with `KNOWLEDGE_CONTENT_MAX_CHARACTERS`
  (50,000), removes `KnowledgeInputError::TooManyBytes`, and changes
  `TooManyCharacters` to `{ field, actual, limit }` with field-labeled
  sentences. `KNOWLEDGE_FIELDS_MAX_JSON_BYTES` becomes 606,246.
  `CheckpointBody::try_from` checks NUL bytes only; `add_checkpoint` enforces
  length with `TaskError::CheckpointTooLong { key, actual, limit }`.
  `check_space_member_add_role` shares the member-add role rule with transports.
  `add_space_member` accepts Admin and, from an Owner, Owner;
  `change_space_member_role` and `remove_space_member` return
  `SpaceMemberError::LastOwner` instead of `Access(PermissionRequired)`
  when the last Owner would be lost.
- `lorebay-core` adds `find_first_secret`, `SecretMatch`, `TextSanitizer`, and
  write-only `TaskWrite`, `KnowledgeEntryWrite` and `PersonRequestWrite`
  results.
- **Breaking:** `lorebay-core` text writes replace detected secrets before
  storing them. `change_task` returns `TaskWrite`; `create_knowledge_entry` and
  `change_knowledge_entry` return `KnowledgeEntryWrite`;
  `reject_person_request` returns `PersonRequestWrite`. `CreatedTask`,
  `CheckpointAdded`, `SubmittedPersonRequest`, `RevisedPersonRequest` and
  `AgentFileStore` add `removed: Vec<String>`. `TaskError` and `AgentFileError`
  add `Text { field, error }` variants for replacement length validation.
- **Breaking:** `lorebay-server`'s `ServerBuilder` adds `sign_in_methods`,
  which replaces the sign-in methods discovery lists (by default
  `default_sign_in_methods` with a users file, none otherwise); `edition`, the
  display label discovery answers (`self-hosted` unless set); and
  `problem_codes`, which declares a Host's own problem codes. Startup refuses
  a declared code in one of Core's categories with
  `ServerError::HostProblemCodeInCoreCategory`, and a code declared twice with
  `ServerError::DuplicateProblemCode`, each naming the code.
- **Breaking:** `lorebay-server` accepts host routes under
  `/v1/namespaces/{namespace}/<prefix>` outside reserved Core areas,
  mirrors unsigned Public `/v1/` host routes to Internal, and adds
  `HostRoute.method_surfaces` (`MethodSurface`) for independent gates on
  methods of individual paths. Signed callbacks keep their declared listener
  and signature-first ordering; the existing route-wide gate remains.
- `lorebay_storage::ScopeKind::as_str` is public.
- **Breaking:** `lorebay_core::keep_moment_facts`, `Write::append_event` and
  `OperationWriteRecord.fact_names` take `FactName` with explicit owning
  space, record and file scopes. The Core create migration adds indexed
  `moment_fact_scope` children with named `ON DELETE NO ACTION` foreign
  keys; Core deletes children with their fact in one transaction.
- **Breaking:** `lorebay_core::moment_facts` filters removed and erased
  names from kept facts and their owning scopes, including after event
  retention or live-object deletion. Tenant-level person targets survive
  space erasure; deletion tombstones keep facts until retention releases
  them. Every caller's fact write checks removal and erasure tombstones.
- `lorebay_core::moment_fact_purge_functions()` supplies bounded space,
  record and file purges for removals and erasures. `ServerBuilder` includes
  them automatically; Hosts assembling an `ErasureRegistry` must include
  them alongside Storage and file purges.
- **Breaking:** Removed `lorebay_core::delete_checkpoint` and
  `WriteOperation::DeleteCheckpoint`; checkpoints are append-only. Replaced
  `CheckpointContent` with `NewCheckpoint`, `CheckpointHeadline`,
  `CheckpointBody` and checked `CheckpointSteps`. `Checkpoint` now exposes
  `id`, `at`, `agent`, `headline`, `body`, `steps` and `chapter`;
  `CheckpointAdded` exposes `task_id`, `key`, `title` and `checkpoint`.
  `Task` and `TaskSummary` add `Option<LatestCheckpoint>`.
- **Breaking:** `lorebay_auth::routes()` stops exporting the refresh route;
  Hosts mount `session_routes()` on Internal behind `sign_in` to serve
  `POST /me/sessions/refresh` for browser sessions.
- **Breaking:** `lorebay-core` depends on `lorebay-http` and limits named
  agents to 60 writes per minute through its write entry. It adds
  `CallerError::AgentTooManyWrites`, `AGENT_WRITE_LIMIT`, `AGENT_WRITE_WINDOW`,
  `LibraryInterfaces.clock`, `rate_limits` and `hash_key`,
  `Write::charge_agent_write` and `WriteOutcome.rate_limit_reservation`.
  `LibraryState::new` returns `anyhow::Result` so random-key failures
  propagate. An absent `hash_key` defaults to a random key; an absent store
  defaults to `MemoryRateLimitStore` over `clock`. `LibraryState::finish_write`
  takes an `Option<AgentWriteReservation>` after its records. This Core
  guard releases an uncommitted debit on drop; `WriteOutcome` no longer
  implements `Clone`. `lorebay-types` adds `HashKey` (`from_hex`, `random`,
  `limiter_key`, `keyed_hash`),
  `HashKeyError` and `LimiterKey` (`as_str`); `lorebay-auth` adds
  `Identity::hash_key`. `lorebay-server` forwards its shared store, clock and
  key.
- **Breaking:** `lorebay-server` removes unserved surfaces from Core's release
  table: `home`, `feed`, `activity`, `overview`, `live_view`, `goal_page`,
  `goals_timeline`, `goal_check_forms`, `copy_done_condition`,
  `achievement_requests`, `template_suggestions`, `short_links`, `step_up`,
  `mutes`, `space_order`, `admin_links`, `search_by_key`,
  `search_by_name`, `tokens`, `server_settings`, `suggestions`, `comments`,
  `pins`, `board`, `goal_map`, `returned_failed`, `target_readings` and
  `opened_signal`. Discovery omits them; their `release.<surface>` overrides
  warn and are ignored unless the Host registers the surface.
- **Breaking:** `lorebay_core::migrations()` and `lorebay_auth::migrations()`
  fold `m20261212_10_agent_departures`, `m20261213_01_agent_sign_in_index`,
  `m20261213_02_agent_sign_in_ended_at_idx`,
  `m20261214_01_member_admitted_at` and `m20261214_11_person_name_folded` into
  their create migrations;
  databases recording those versions refuse startup. The first OSS migration
  creates Postgres extension `pg_trgm`, requiring extension privileges in the
  target schema.
- `lorebay-core` exports `list_namespace_tasks` and `NamespaceTaskSummary`.
  **Breaking:** a Host's `CallerPolicy` also receives
  `CallOperation::Read("list_tasks")` with `CallTarget::None` for the
  namespace-wide form; the per-space form retains `CallTarget::Space`.
- **Breaking:** `lorebay-mcp` renders Host `McpToolFailure` refusals with
  `detail` instead of `message`, without `exit_code`.
- **Breaking:** `lorebay-core` adds `SpaceNamespace`, `SpaceRoleCounts`,
  `SpaceCounts`, and required public fields `namespace`, `about`, `counts`,
  and `created_at` on `Space`, adds `q: Option<&TaskKeyword>` to
  `list_spaces` and `MembershipPage` (`read_agent_session_start_spaces` keeps
  its signature), and replaces `MembershipPosition.joined_at` with
  `space_name: &str`.
- **Breaking:** `lorebay-core` adds migration
  `m20261214_01_member_admitted_at` (nullable `member.admitted_at` backfilled
  from `created_at` for active agent rows) and exports `read_agent_transaction`,
  `read_agent_prompt_transaction`, `AgentDetailFacts`, `WaitingProposal`,
  `PromptKind`, `AgentPromptInput`, and `AgentPromptError`. `lorebay-auth`
  removes the `own_status` agent-token exemption on
  `GET /v1/namespaces/{namespace}/agents/{agent}` (unconnected agent tokens
  answer `403 caller.person_only`, and connected agents answer `403
  agent.disconnected`, `403 agent.no_space`, or `403 caller.person_only` per
  caller verification order), drops the unused `Agent.notice` and
  `ListedAgent.notice` fields, and adds `get_agent_prompt` and `AgentDetail` to
  its OpenAPI document. Host `CallerPolicy` now sees the `get_agent` and
  `get_agent_prompt` read operations.
- `lorebay-core` adds `load_agent_list_facts`, `AgentListFactsRequest`,
  `AgentListFacts`, `AgentListItemFacts`, `AgentSpacesSummary`,
  `AgentTaskSummary`, `AgentSpaceMembership`, `AgentCurrentTaskFacts`, and
  `AgentListError` for policy-first batched read-snapshot agent list facts
  inside a single read transaction. `lorebay-server` removes
  `Surface("figures")` from `CORE_RELEASES` (**Breaking** for Hosts reading
  `release.figures`; a `release.figures` override warns and is ignored unless
  the Host registers the surface).
- **Breaking:** `lorebay_core::list_people` takes `PeopleListOptions` and a
  role `SelectStatement` projecting `(person_id, role)` with at most one row per
  person, returns `ListedPeoplePage` with `total`, sorts by `name` then `id` by
  default, and uses `people` v2 keyset cursors (prior `users` v1 cursors return
  `422 validation.failed`). `m20261214_11_person_name_folded` adds
  `space_person.name_folded` (backfilled from `name`, with an empty-string
  default for previous-release writers). `find` matches name substrings after
  applying default full Unicode case folding (`C` + `F`, non-Turkic) in both
  the stored name and query. `restore_person` resets
  `space_person.created_at` (returned as `added_at` on people lists and
  `joined_at` on `GET /v1/namespaces`) on rejoin.
- **Breaking:** `lorebay-audit` replaces the positional arguments of
  `list_audit_entries` with `AuditQuery` and changes its return value from
  `Vec<AuditEntry>` to `AuditPage { items, next }` (`Option<AuditCursor>`), adds
  `AuditUpperBound`, `count_hidden_audit_entries`, `HiddenAuditCounts`,
  `event_kinds`, `routes`, and `openapi`, and raises `AUDIT_HANDLER_VERSION`
  from `5` to `6`. Direct Hosts constructing `AuditConsumer::new` must merge
  `lorebay_audit::event_kinds()` alongside `lorebay_core::event_kinds()`,
  drain or stop version-5 audit holders, run version-6 workers, and verify the
  durable audit consumer position has `handler_version >= 6` before routing
  export traffic to either listener so `audit_log.exported` entries are not
  skipped. `lorebay-core` adds `fact_names: BTreeMap<Uuid, String>` to
  `OperationWriteRecord` (Hosts without extra facts can pass
  `fact_names: Default::default()`), adds `check_audit_read`,
  `check_audit_export_write`, `active_member_space_subquery`,
  `read_audit_names`, `TARGET_PUBLIC_ID`,
  `AuditContext`, `AuditNamesRequest`, `AuditNames`, and `AuditTargetName`, and
  retains non-erased deletable target display names and task public IDs in
  moment facts and event metadata while filtering covered retained names upon
  erasure or removal. `lorebay-auth` adds `audit_agent_names`, and
  `lorebay-database` exports `cursor_timestamp`.
  `CallerResolver::read_caller_in_transaction` and `LibraryState::read_caller`
  recheck callers during reads; the default clones the caller, so Host
  resolvers should override it to read the current link and role.
- **Breaking:** `NewSpace::new` takes a name and an optional slug.
  `Space` drops `summary`. `SpaceChanges::new` takes `about` as
  `Option<Option<String>>`, where `Some(None)` clears it.
  `SPACE_ABOUT_MAX_CHARS` (120) replaces `SPACE_SUMMARY_MAX_BYTES`, and
  `SpaceInputError::TooLong` is removed. The `space` table's `summary`
  column becomes the nullable `about`, at most 120 characters.
- `PageQuery::limit_or` gives a list its own default limit.
- `lorebay-core` adds `list_task_groups` and the `TaskGroupQuery`,
  `TaskGroups`, `TaskGroupPage`, `TaskGroup` and `TaskGroupError` types
  for grouped paging. It exposes `DONE_WINDOW_MS` for the Done window.
- `lorebay-core` adds `list_space_members_by_kind` and `SpaceMemberKind`
  to filter a roster before paging.
- **Breaking:** `lorebay_core::Task` and `TaskSummary` add `group`.
  `TaskSummary` also adds `state_changed_at`.
- **Breaking:** `lorebay_core::SpaceMember` gains the public `name` field.
- **Breaking:** `lorebay-jobs` adds `Arc<dyn Clock>` to `RetentionJob::new`
  and `lorebay_jobs::jobs`. `lorebay-auth` adds `agent_sign_in_limit` and
  `agent_sign_in_rate_limit` to `Config`, adds `retention` (`30d` default) to
  `AgentSignInTimers`, changes `lorebay_auth::retention_rules` to take
  `sign_in_retention: Duration` (sweeping `agent_sign_in` and its five
  dependent tables after adding `agent_sign_in_ended_at_idx`), requires
  `Arc<dyn Clock>` in `caller_resolver`, and enforces retention cutoffs,
  idempotency, live sign-in caps, and hourly start limits on `create_sign_in`,
  `disconnect_sign_in`, `POST /oauth/token`, and bearer verification.
  `lorebay-server` adds `sign_in_retention` to `Timers` and wires the shared
  `Clock` into `MemoryRateLimitStore` and `RetentionJob`. `lorebay-config` adds
  `ConfigDiagnostic`, `DiagnosticLevel`, and `FieldPresence` (`Absent` /
  `Present(Value)`) so parsers distinguish omitted keys from explicit `null`
  values.
- `lorebay-http` adds `RateLimitStore::hit_in_transaction`,
  `RateLimitStore::release_reservation`, `TransactionHit`, and
  `RateLimitReservation`. `hit_in_transaction` defaults to `None` so callers
  fall back to `RateLimitStore::hit`; `DatabaseRateLimitStore` counts inside
  the supplied transaction (where rollback undoes the hit), while
  `MemoryRateLimitStore` supports transactional reservations only for
  fixed-window limits (`wait: None`, returning `None` for wait-based limits)
  and returns a `RateLimitReservation` so callers can undo that debit on
  transaction rollback without disturbing concurrent starts or rolled windows.
- `lorebay-types` adds `retention_cutoff_millis` for inclusive millisecond
  cutoff computation, shared by `RetentionJob` (millisecond cutoff precision)
  and sign-in retention reads.
- `lorebay-core` adds `Write::begin_agent_join_cancel` to attribute fresh
  hand-off cancellations to their verified caller without policy or entitlement
  checks.
- **Breaking:** `lorebay-http` removes `Envelope` and `Meta`. `lorebay-problem`
  removes `ProblemDetails`, `FieldError`, `BodyRejection`, and `invalid_json`.
  For MCP 404, 500, and 503 refusals, `lorebay-mcp`'s `transport_routes()`,
  `metadata_routes()`, and `verify_call` leave problem rendering to the Host;
  Hosts mounting those routers or returning `verify_call` refusals must wrap
  them with `lorebay_http::apply_problems` using `ProblemSettings` with the
  Host name and `ExitCodes::Include`. `lorebay-types` removes `encode_cursor`
  and `decode_cursor`, and `lorebay-core` and `lorebay-auth` unify all list
  cursors on `encode_keyset_cursor` / `decode_keyset_cursor` (lists migrated
  from `encode_cursor` reject tokens in that format) with caller-principal
  binding (`agent`, `agent_sign_in`, or `person`) for Core lists.
  `lorebay-storage` renames `StorageError::JournalMarkTooOld` to
  `StorageError::JournalMarkExpired`.
- **Breaking:** `CallerError::AgentDisconnected` carries its sentence, and
  `CallerError::AgentSignInEnded` gains `sentence`.
- **Breaking:** `caller_resolver` requires `AgentSignInTimers` in `Parts`.
- **Breaking:** The agents create migration adds `agent.disconnected_by`,
  `agent.disconnect_cause` and `agent_sign_in_agent.ended_by`, with checks
  for valid disconnection and link ending records.
- **Breaking:** Core adds `channel: Option<ActorChannel>` to `Caller` (with
  builder default `None`) and derives `Copy` and `Eq` on `ActorChannel`; event
  emission records `Caller.channel` when provided. Auth adds
  `channel: Option<ActorChannel>` to `AgentCaller` and `PersonCaller` (builder
  default `None`), populates it in `SignInResolver` / `VerifiedCaller` (`Web`,
  `Cli`, `WebApi`, `Mcp`), carries the confirmation channel into
  `decide_hand_off` link and join events, and changes `create_space_for_agent`
  to take `keyed: Option<KeyedWrite>` paired with
  `create_space_key(caller, request, key, call, received_at)` for agent-scoped
  idempotency replay.
- Auth exports `get_space_session_start` to compose session start for one
  created space under current access guards without paging space lists.
- **Breaking:** Auth narrows an agent caller's own-status read (`get_agent`) to
  the requesting connection and selected agent, while sponsors keep the full
  view.
- **Breaking:** Core and Auth refuse a rejoin by an agent whose sponsor left
  or was removed from the space with `SpaceAccessError::SponsorRemoved`
  (`space.sponsor_removed`) and matching departure wording when prior removal
  history exists.
- **Breaking:** Core replaces `SPACE_NAME_MAX_BYTES` with
  `SPACE_NAME_MAX_CHARS` (100 Unicode scalar values, changing space-name length
  checks across HTTP, CLI, and MCP creation and edits), adds
  `SpaceInputError::TooManyChars`, and renders pending join wording in
  `SpaceAccessError::AgentJoinWaiting` from remaining Lead or named Host
  approvals.
- **Breaking:** `mcp` and `server` change `create_space` refusal codes from
  `request.invalid_body` to `validation.failed` and reject explicit `null`
  arguments, `slug`, `visibility` and `idempotency_key`: `mcp` collects
  independent argument conversion errors (`body` as a JSON object,
  `agent_id`/`session_id` as strings, `name` as a required string, optional
  string-only `slug`/`visibility`/`idempotency_key`, Personal-namespace
  `visibility`, Org non-`open`/`private` `visibility`, and unknown keys) in one
  pass before agent selection, departure notice consumption, create key claim or
  space write; `server` enforces the 100-character `name` limit and `slug`
  rules before create key claim or space write, refuses Org `open`/`private`
  `visibility` (`501 server.feature_unsupported`), preserves `session_id` and
  supports `idempotency_key` replay.
- **Breaking:** `lorebay_http::prepend_problem_notice` and `auth` departure
  problem rendering omit prepending the notice sentence to HTTP `problem.detail`
  when `detail` already begins with it; `mcp` error handling omits the
  structured `notice` field and leading text block when the tool error
  message already begins with that notice sentence, while preserving separate
  once-only notice consumption on valid-conversion MCP calls.
- `lorebay-config` adds `process_environment(prefix)`, which collects process
  variables whose names start with `<prefix>__` in any ASCII case for
  `SectionSources::environment`. It returns `SectionsError::Invalid` naming
  the key when a matching value isn't valid UTF-8.
- `lorebay_http::fill_server_problem_detail` populates `Problem::detail` for
  Hosts outside the HTTP router: `Something went wrong on <host>. Try again.`
  for `server.internal` and `<host> is busy. Try again in a moment.` for
  `server.timeout`, leaving other problem codes unchanged.
- **Breaking:** Core permits any active space Owner or Admin to give or
  decline the space's pending agent-join approval. Lead rotation still
  routes the wait, and named Host approvals remain independent. Repeating
  a person's OK cannot satisfy a second approval. Both HTTP decisions
  continue to require a browser session.
- **Breaking:** Core resolves namespace request keys across readable spaces
  before asking the Host caller policy once with the resolved request as target,
  as for an
  ID read. Missing or ambiguous keys answer not found or validation errors
  before that policy ask. Space file lists and reads and waiting-request lists
  and counts use the catalog names `list_files`, `get_file` and `list_requests`.
- **Breaking:** `WebApiState` requires `live_agent_tools`. `SpaceJoinPrompt`
  adds `connect_step` and `connected_tool`; `AgentAdmission` adds `status`.
  `McpTool` adds an `origin`, and `Problem` and `ProblemDocument` add an
  optional `suggestion`. HTTP and MCP slug conflicts preserve that suggestion.
- **Breaking:** Core adds `CallerError::AgentNoSpace` and
  `CallerError::AgentSponsorDeparted`, `SpaceAccessError::SponsorRemoved`,
  `SpaceError::FeatureUnsupported` and `AgentMembershipError::InvalidTool`.
  Auth adds `NamedAgentError::Departure` so an allowed call's refusal keeps
  its once-only departure sentence and its original status, code and fields,
  and adds `NamedAgentError::SpaceFailure(SpaceError)` so `Problem::from`
  maps `SpaceError` refusals with their status codes and slug suggestions.
  Emitted agent event kinds change as described above; consumers must update
  their kind registrations.
- Auth exports `create_space_for_agent` to lock and re-verify the agent
  connection, refresh the sponsor's org role and run space creation in one
  write. Core adds `CallerResolver::refresh_caller_in_transaction`,
  `LibraryState::refresh_caller`, `Write::begin_space_for_agent` and
  `create_begun_space_for_agent`; the default `CallerResolver` simply clones
  the caller, so standalone Hosts must implement
  `refresh_caller_in_transaction` to refresh roles under lock.
- **Breaking:** `CallerPolicy` sees `resolve_caller_namespace` for transport
  routing and `get_request_arrivals` for internal arrival composition,
  replacing the former `get_namespace` and `list_requests` read names there.
  Client namespace and request reads retain their original names and guards.
- Core adds `ServerWords`, `ServerWordPlace`, `ServerWordsInput`,
  `LibrarySettings::server_words`, `personal_spaces_released` and
  `inbox_released`, `create_space_for_agent`,
  `CreatedAgentSpace`, `get_space_join_prompt_for_tool`,
  `remove_agent_for_sponsor` and its input.
- **Breaking:** Auth's `JoinSpaceInput::name` is optional and it adds
  `new_agent`. Auth adds `NamedAgentError::NotNamed` and
  `NamedAgentError::SignInHasAgent`.
  `get_session_start` and `get_space_session_start` remove `work[].requests`.
  The no-space `waiting_count` counts requests that wait on the agent's
  sponsor instead of the agent's own open requests. Core adds
  `ServerWordsInput::namespace` and `ServerWordsInput::inbox_released`, plus
  `space_address`, `and_list`, `read_agent_waiting`,
  `AgentWaiting`, `WaitingRequest`, `resolve_waiting_agent_join`,
  `PendingAgentJoin`, `ServerWordPlace::InboxTail` and
  `AgentMembershipError::AmbiguousAgent`, `NotWaiting` and `SeveralWaiting`,
  and removes `count_agent_waiting_requests`.
- Core adds a departure-notice table and nullable member departure fields.
  `consume_departure_notice` commits consumption before business work;
  Hosts surface its returned sentence. `read_agent_session_start_spaces`
  serves session-start composition.
  `LibraryState::permissions` reuses a Host's permission hook in an existing
  transaction. `require_agent_space` serves Auth-owned operation boundaries.
  `ServerBuilder::server_words` registers the same words for Core and Auth.
- **Breaking:** Core rejects NUL bytes in `TaskTitle`, `TaskResult`,
  `CheckpointContent`, `TaskKeyword`, `TaskFilters`, `KnowledgeFilters`,
  `PersonRequestFilters`, `TaskChanges.state_reason` through `change_task`,
  `WaitingRequestFilters` through `list_waiting_requests`, `NewSpace::new`,
  `SpaceChanges::new`, `AgentFileName`, `AgentFileSummary`, `SpaceFileFilters`
  through `list_space_files`, `PersonDetails::new` and `TenantDetails::new`.
  `NewAgentFile.text` takes `Option<AgentFileText>` instead of `Option<String>`;
  its checked constructor preserves empty text. `TaskTextError`,
  `TaskFilterError`, `SpaceInputError`, `AgentFileTextError` and
  `TenantInputError` add `NulByte` variants.
- **Breaking:** `Entitlements` gains `preview` and `limits`, each reading
  rows through a connection it is given. `preview` gives a write's preview
  step the host's own lines and any refusal, as a `Preview`, whatever
  `EntitlementsCapabilities::operations` lists; `Unlimited` refuses
  `CreateSpace` there as its `allow` would, without locking, and
  `AllowAll` gives nothing. `limits` reports each `Limit` (`kind`, `used`,
  `included`, `stop`, `set_by`) that binds a tenant or a space
  (`LimitSubject`), only while `limits_shown` is on; `Unlimited` and
  `AllowAll` report none. Core calls neither.
- **Breaking:** `WriteAsk.caller` is `None` for an account write, and
  `WriteAsk.subject` names what a write acts on (`WriteSubject`): the
  person `remove_person_as` removes, the tenant `delete_tenant` deletes,
  or the account of an account write, such as `DeleteAccount`.
- Core's `add_person_for` authorizes and records an acting person while adding
  a distinct target. Auth's `add_org_person`, `OrgPersonJoin` and
  `AddOrgPersonError` let an active org admin add an existing account or restore
  its removed membership in one write entry, keeping the person's identity,
  name and creation time while applying the requested role.
- Auth's `invite_org_person`, `OrgPersonInvitation` and `InviteOrgPersonError`
  separate admin provisioning from self-sign-up. Existing accounts join or
  restore in every mode; new accounts require locked admin and policy
  checks, with no setup links. Provisioning runs outside transactions; account,
  identity and membership commit together after locked revalidation. Refused
  commits attempt provider deletion; cleanup failure is logged and preserves
  the original error.
- **Breaking:** `SignUpAsk` adds `invited_by_admin` (builder default `false`).
  `ConfiguredSignUp` accepts admin invitations for `invite_only` and `allowlist`
  and still refuses new accounts under `closed`.
- Server's `ServerBuilder::initialize` binds host adapters to opened state
  before `build()` or `run()` serves requests; errors refuse startup and close
  the database.
- Server's `reference_host` example wires hosted accounts, org creation and
  admin membership routes with locked admin invitations, and a caller
  policy that freezes writes to spaces named `Frozen ...`. Its executable
  runs the shared isolation sweep,
  including credentials bound to different orgs and host route completeness.
- **Breaking:** Auth device approval routes return every active namespace and
  require a namespace slug on confirmation when several are available.
  Account-scoped person routes work without an org link; browser callers
  fall back to their Personal namespace when outside the bootstrap org.
- `lorebay-testkit` adds host-neutral executable start contracts,
  runtime two-tenant fixtures, host route/tool cases and an isolation-sweep
  macro with dynamic route/tool completeness and exhaustive write matching.
- **Breaking:** `with_moment_facts` takes the notification type key. Agent
  notices prefer occurrence names; other notices still prefer current names.
- **Breaking:** Audit entries retain the acting connection ID.
  `lorebay-auth::event_kinds` supplies Auth moments;
  `lorebay-audit::consumers` takes the Host's complete event-kind map, and
  the server registers both Core and Auth agent moments.
- **Breaking:** Core callers and work ownership use stable agent IDs, with
  explicit space memberships and capped roles. Task, checkpoint, result,
  file and request DTOs expose their agent IDs. `SpaceChanges` includes
  agent approval and role settings. The obsolete name-derived
  `IdempotencyCaller::agent` conversion is removed; Hosts use `Agent(id)`
  or `SignIn(id)` for joins.
- **Breaking:** Connection inactivity, credential reuse and disconnection
  moments are audit-only and register no Inbox or email notification types.
- **Breaking:** Agent join OK requires a web session. Decline refuses agents
  with `caller.person_only`, takes the agent's ID or its name among the agents
  waiting for an OK, takes `space` as a slug or ID that may be left out while
  one OK waits, answers `outcome` `done` with the agent record, and refuses a
  join that no longer waits with `agent.not_waiting`.
- **Breaking:** Auth replaces `consent_routes` with
  `consent_request_routes` and `consent_decision_route`, allowing Hosts to
  gate consent POST separately from connection GET on their shared path.
- **Breaking:** Auth's unfrozen schema separates named identities, tool
  connections, confirmed links, session bindings and consent handoffs;
  retained endings include actor, cause and exact use times. Existing
  databases require recreation. Auth construction now supplies the server's
  existing `AgentSignInTimers`.
- **Breaking:** `lorebay-core` exports `VENDORS`, `VendorSpec`, `VendorMark`,
  `VendorStrength` and `derive_vendor_mark`; Auth's unfrozen `agent_sign_in`
  and `oauth_code` create schemas add tool/vendor snapshot and `posts_source`
  columns (`person` and `tool`, recreate existing databases), and
  `GET /v1/me/sign-in-requests/authorize` and
  `GET /v1/namespaces/{namespace}/agents` return the tool, vendor mark and
  posting provenance fields.
- `lorebay-auth` exports `verify_web_api_bearer` to verify Web API bearer
  tokens without resolving a bootstrap-org tenant caller.
- **Breaking:** Server removes `previews` and `rich_previews` release entries;
  configuration cannot enable them. The five preview operations and nine
  public preview paths answer 501; public preview problems omit `exit_code`.
- **Breaking:** Core `NewKnowledgeEntry::new` and `KnowledgeChanges::new`
  return `KnowledgeInputError::NulByte` for summaries or content containing
  NUL bytes. `PersonRequestRejection::new` returns
  `PersonRequestError::InvalidReason` for decline reasons containing NUL
  bytes. These checks run in the constructors before any database operation.
- **Breaking:** Core and Web API separate Knowledge `path` from display `name`
  and reject entry and folder path conflicts on create and move. `PATCH` edits
  only display name, summary and content while `POST .../move` changes path;
  CLI `knowledge change --path` calls move. MCP proposals and revisions take
  `path` and `name` separately. Core adds namespace waiting lists, aggregate
  counts, request identity reads and file metadata reads; `WebApiState` requires
  `caller_time_zone`.
- **Breaking:** `lorebay-core` adds `CliSignInEndReason` and
  `format_cli_sign_in_ended`, and updates `CallerError::CliSignInEnded` to
  carry `{ device, reason, host }`. `lorebay-http` exports `AUTH_UNAUTHORIZED`.
- **Breaking:** `lorebay_web_api::WebApiError` removes `ProblemDetails`,
  `FieldError`, and per-field construction in favor of `ProblemResponse`, and
  `lorebay-server` fallback and readiness handlers emit `ProblemDocument`
  (`Retry-After: 1` on `503 server.not_ready`).
  `lorebay_web_api::openapi()` error responses reference `ProblemDocument`.
- **Breaking:** `lorebay-auth`'s unfrozen `m20261201_02_create_accounts`
  migration adds `ended_at`, `end_reason`, their constraints, and an index to
  `person_sign_in` (recreate existing databases).
  `AccountInbound::delete_account_sessions` retains ended CLI sign-ins with
  `CliSignInEndReason` while clearing refresh history, `delete_account` and
  `delete_org_tenant` physically erase CLI sign-in rows, and
  `remove_expired_credentials` marks expired and 90-day-unused CLI rows ended.
- **Breaking:** Auth adds `rotated_at` and `encrypted_successor` to
  `refresh_token_history` in the unfrozen Auth create schema (recreate
  existing databases), derives a refresh-successor encryption key from the
  token-signing key, and adds a 10-second refresh reuse window with successor
  cleanup recorded as `DeleteReplacedRefreshTokens`.
- **Breaking:** Auth removes password `POST /v1/sign-in` and both
  `POST /v1/authorization-request` and `POST /v1/authorization-decision`.
  CLI credentials issue only through approved device authorization. The
  unfrozen Auth create schema removes OAuth code replacement references.
- **Breaking:** Core `change_tenant` requires the Host's `TenantKind`.
  Namespace lookup accepts only current slugs. Org renames immediately
  release old slugs; old account usernames remain reserved without resolving
  until Auth atomically completes the current profile revision and releases
  its non-current reservations. Sessions, credentials and attribution keep
  their IDs. `release_tenant_slug_reservations` supports Auth's completion.
- **Breaking:** Core separates `PersonRequest` parents from
  `KnowledgeProposal` children and exposes batch submission. Revision takes
  a parent and child; decision takes a proposal ID. Knowledge answers use
  optional version, kind and application fields for proposed identities,
  while declined creates answer `NotFound`.
- **Breaking:** host-only `change_person_grants` persists `takes_ownerless`
  and records each operation's before/after grants. Person reads include
  grants, and departure/return clears them. Without an eligible successor,
  the space stays ownerless and requests
  remain open without an assignee.
- **Breaking:** `remove_person` and `remove_person_as` handle membership
  departure inside their `Write` and `delete_memberships_by_accounts` is
  removed. `OperationWriteRecord` and `WriteRecord` add `event_kind` and
  `metadata` for events and database adapters, and Core emits
  `knowledge.proposed`, `knowledge.approved` and `knowledge.declined`.
- **Breaking:** `lorebay-auth` removes `ConsentPages`,
  `default_consent_pages` and `AuthState.consent_pages`; OAuth routes no
  longer serve consent HTML. `lorebay-server` removes the `consent_pages`
  builder setter and forwards the unchanged consent path to the web process.
- **Breaking:** Core renames `PersonRequestSpace` to `SpaceIdentity` and
  requires `TaskRead.space` on full task reads and write results.
- **Breaking:** Core callers carry `org_role`, `LibrarySettings` requires
  `web_base`, and `CallerPolicy::permissions` supplies namespace permissions
  in the read transaction. `Namespace` includes `address`, `role` and
  `permissions`. `OrgRole` lives in Core and remains re-exported by auth;
  verified person and agent callers carry their linked org role.
- `lorebay_web_api::openapi()` and `lorebay_auth::openapi()` return the
  crates' OpenAPI documents with a bearer security scheme. Hosts can use
  `lorebay_http::set_openapi_bearer_auth` to apply the same document default.
- **Breaking:** `lorebay_web_api::WebApiError` removes the variants
  `InvalidBody`, `InvalidPath`, `InvalidQuery`, `PayloadTooLarge`,
  `SpaceMemberAlreadyExists`, `SpaceMemberNotFound` and `UserNotFound`.
  It also removes `From` implementations for Core's `AgentFileError`,
  `KnowledgeError`, `KnowledgeInputError`, `PersonRequestError`,
  `SpaceAccessError`, `SpaceError`, `SpaceInputError`, `TaskAccessError`,
  `TaskChangeError` and `TaskError`.
- `lorebay-auth` device-code OAuth token answers include the bound
  namespace slug; refresh and authorization-code answers omit it.
- `lorebay-auth` retains withdrawn OIDC keys for the configured access-token
  lifetime plus ten minutes after their last JWKS publication, while
  continuing to refetch once for unknown key IDs.
- `lorebay-testkit` adds `conformance_account_store!`,
  `conformance_token_verifier!` and `identity_fixture!` for identity adapter
  conformance with an HTTP issuer and hosted credential store.
- **Breaking:** `lorebay-server` defaults the Core surfaces
  `sign_in_security`, `account_deletion`, `appearance`,
  `single_key_shortcuts`, `notifications`, `unsubscribe`, `inbox`, `live`
  and `presence` to false, retaining configuration overrides.
  `lorebay-auth` removes `m20261201_17_create_profile`; Hosts must recreate
  unreleased databases that applied it.
- **Breaking:** Core removes the URL `FileStorage` port and its operations,
  `PendingFileDeletions` and upload presentation settings. `finish_write` takes
  records alone. File starts, parts, reports and downloads use `FileStreams`;
  file answers include `role` and optional `text`. Parts and reports identify
  stores by ID with a checked file path; content reads take `ByteRange`.
  The server and Web API remove `LocalDirectory` and `LocalFiles`; storage
  removes `FileOperation`, `storage_directory`, `load_key`, `sign` and
  `verify`.
- **Breaking:** MCP `get_file_url` returns an authenticated `download` content
  address.
- Core's `add_person_as` adds the caller as a person, asking the caller
  policy and Entitlements.
- **Breaking:** Core adds `WriteOperation::CreateSetupLink`. Giving or renewing
  a setup link records its ID through the Host's transaction adapter.
- **Breaking:** A later Core operation in a tenant created by the same write
  entry reuses the first operation's caller-policy approval for the same
  caller. Entitlements still checks each applicable operation.
- **Breaking:** remove the legacy agent-file cleanup jobs, tables and
  operations, the server settings `abandoned_file_lifetime_seconds`,
  `orphaned_file_lifetime_seconds` and `file_cleanup_interval_seconds`,
  Core's `abandoned_agent_file_lifetime` and `orphaned_file_lifetime`
  settings, `WriteScope::SystemCleanup` and the file-listing interfaces.
  `LibraryState::new` returns `Self` without validation or a `Result`.
- **Breaking:** Core refuses erased tenants on live-tenant reads, changes
  and space creation, as it refuses deleted tenants. Tenant lists omit
  erased tenants, and reads or changes to one return not found.
- **Breaking:** Core adds declared-size file stores and streams: `FileStreams`,
  `NewAgentFileStore`, `StorePart`, `StoreReport`, `FileContentRead`,
  `AgentFileStore`, `StoreProgress`, `AgentFileContent`, their four stream
  operations and the inline, part and store limits. The file create-migration
  adds `scanned`, `declared_size`, `received`, `multipart`, `expires_at` and
  `end_code`; `AgentFile` exposes `scanned` to library callers and omits
  it from serialized legacy file results. Task deletion releases unfinished
  store reservations, and legacy abandonment cleanup excludes stream stores.
  Tenant file purges make unfinished stores' bytes due immediately.
- **Breaking:** `AgentFileError` adds `FileTooLarge`, `LargerThanDeclared`,
  `PartChanged`, `PartMisaligned`, `PartTooLarge`, `SentBelowReceived`,
  `Storage`, `StoreEnded`, `StoreIncomplete` and `VersionDeleted`.
- **Breaking:** `WriteOperation::EndAbandonedStores` emits `file.store_ended`;
  Core's `jobs()` includes the hourly `EndAbandonedStoresJob`.
  `file_purge_functions` and `file_location_owners` register tenant file
  cleanup and saved locations with the server's erasure registry.
- Added: Storage's `ObjectHeader`, `PartBounds`, `SealedPart` and `seal_part`
  seal aligned parts under one header into a single readable object.
- `lorebay_auth::consent_routes()` exports the consent read and decision
  routes for an Internal listener behind the `oauth` release gate.
- **Breaking:** Default agent names trim surrounding client-name whitespace,
  take at most 100 characters, then trim any trailing whitespace in that prefix.
- **Breaking:** Auth's create migration adds `oauth_code.posts`,
  `agent_sign_in.posts` and `agent_sign_in.posts_source`. Databases that
  applied the earlier create migration must be recreated. The code keeps
  the person's posts answer and token exchange carries it to the sign-in.
- `lorebay-notifications::inbox_routes()` serves browser-session Inbox counts.
- `lorebay-auth::VerifiedCaller::web_session()` checks for a browser session
  and returns `BrowserCallerError` for other sign-ins.
- **Breaking:** `lorebay-notifications::unread_count` takes the reader's visible
  space IDs and excludes unread updates in inaccessible spaces except removals.
- **Breaking:** `create_space`, `create_space_as_owner` and `Unlimited`'s
  bounded-space allowance check lock the tenant `FOR NO KEY UPDATE` on
  Postgres rather than `FOR UPDATE`, so concurrent `FOR KEY SHARE` writes and
  foreign-key checks do not wait.
- **Breaking:** `ConsentPages::device` is removed and
  `lorebay_auth::oauth_routes()` serves no device verification page.
- `lorebay_auth::profile_routes()` exports the profile read routes for
  mounting behind `web_api` and `profile`.
- **Breaking:** `SignUpPolicy::may_sign_up` takes the transaction and a
  `SignUpAsk`. `default_sign_up_policy` supplies `ConfiguredSignUp`.
  The `Closed` policy type is removed. Auth's `Config` gains `sign_up`,
  defaulting to `InviteOnly`, and `AuthState` gains `sign_up_policy`. Supply
  `Arc<dyn SignUpPolicy>` in `Parts` when assembling the auth state outside
  the server builder.
- **Breaking:** Construct `AccountInbound` with `AccountInbound::new(state)`.
  `ensure_account` takes `OutsideAccount`, which replaces `OutsideProfile`,
  and returns a `Uuid`. The inbound operations return `InboundError`.
  `ensure_account` returns `AccountDeleted` while the identity's deletion is
  pending.
  `change_account_email` and `delete_account_sessions` replace `set_email`
  and `end_sessions`. `verify_email` and `start_session_from` are removed.
- **Breaking:** `ProfileChange` gains `confirm_username`, which defaults to
  `false` in its builder. Exhaustive matches on `ProfileError` must handle
  `UsernameFixed` and matches on `ServerCommand` must handle `Allowlist`.
- **Breaking:** The existing sign-up migration creates `sign_up_allowlist`
  and `setup_link` (listed in `OSS_TABLES`). Recreate databases that already
  applied the migration.
- `LibraryState::events()` is public.
- **Breaking:** `lorebay_http::ListQuery`, `lorebay_web_api::list_options` and
  `lorebay_auth::list_options` are removed; list routes take `PageQuery`.
  `lorebay_auth::AuthError` is removed.
- **Breaking:** `lorebay_core::list_deleted_knowledge` and
  `DeletedKnowledgeEntry` are removed.
- `lorebay_http::TargetNamespace` and `mark_target_namespace` record the
  namespace a request's address names, for caller resolution.
- **Breaking:** `add_space_member` and `create_space` / `create_space_as_owner`
  lock the target or caller person (`FOR NO KEY UPDATE` on Postgres) and
  require `removed_at IS NULL` inside the write: a removed person's
  `create_space` / `create_space_as_owner` now returns `TenantError::NotFound`
  (`not_found.generic`), and `add_space_member` answers
  `SpaceMemberError::UserNotFound` (`member.not_in_tenant`) or commits before a
  concurrent removal deletes the new membership.
- `lorebay_core::Write::begin_operation` and `Write::record` are public so
  callers outside `lorebay-core` can run caller-owned library operations
  through Core's `CallerPolicy` and `Entitlements` checks and record them.
- **Breaking:** `lorebay_auth::routes()` drops the device approval routes and
  `cli_sign_in_routes()` exports `GET`/`POST /me/device-requests/{user_code}`;
  `VerifiedCaller`'s rejection is `AuthProblem`.
- **Breaking:** `CallerError` adds `CliSignInEnded { device, host }` and
  `SessionEnded`; `WriteOperation` adds `CreateCliSignIn`;
  `TokenVerifier::verify` may return `CallerError::CliSignInEnded` or
  `CallerError::SessionEnded`; `lorebay_types` and `lorebay_http` add
  `SESSION_ENDED_CODE`/`SESSION_ENDED` and
  `CLI_SIGN_IN_ENDED_CODE`/`CLI_SIGN_IN_ENDED`.
- **Breaking:** `Verified.audience` is replaced by `audiences: Vec<String>` and
  `Verified` gains `tenant: Option<String>`; `AuthState` gains `token_verifier:
  Arc<dyn TokenVerifier>`, which `lorebay_auth::state(&Parts)` reads from
  `Parts`; `caller_resolver(&Parts, Surface)` reads `Arc<dyn TokenVerifier>`,
  `Bases`, `DatabaseConnection`, and `OrgTenant` (or `Arc<Identity>`) from
  `Parts` and checks the surface's base in `audiences` plus
  `ListenerKind::Internal` for browser sessions;
  `PersonCaller.person_sign_in_id` is replaced by `sign_in: PersonSignIn`
  (`Cli` or `Session`); `CallerResolver::resolve` takes `&Extensions` beside
  `&HeaderMap`. `CallerError::PersonRequired` returns `caller.person_only`.
- **Breaking:** `lorebay_storage::jobs` takes the blob store, the erasure
  registry, the root and a clock, and returns the purge job and the orphan
  scan. `ServerBuilder::build` re-applies the erasure journal before it
  returns.
- **Breaking:** Core reads every Space role and membership from its
  `member` table: `SpaceRoles` and `LibraryInterfaces.roles` are removed.
  `create_space` no longer takes the creator's role; like
  `create_space_as_owner`, it makes the caller's person the space's Owner
  in the same write.
- **Breaking:** `CallContext.space` becomes `CallContext.target`, a
  `CallTarget`: `Space`, by the slug or ID the call names; `Object`, by its
  `TargetKind` (`Task`, `Request`, `KnowledgeEntry` or `File`) and ID, for a
  call that names an object and no space; or `None`. A call that names a
  space and an object in it targets the space. `Write::ask_caller_policy`
  takes no space and asks with no target. `WriteAsk.space` becomes
  `WriteAsk.space_id`, the ID of the space the write acts in when its caller
  is in that space. `space_of_target` answers a target's space as a
  `TargetSpace`, its ID and name, without a lock, only to a caller in that
  space, and `None` otherwise.
- **Breaking:** `delete_tenant` takes an `ErasureRegistry` and returns its
  `ErasureRecord`; a repeat erases again and succeeds. **Breaking:**
  `AuthState` gains `erasure` and `blobs`, and `lorebay_auth::state(&Parts)`
  requires an `ErasureRegistry` and an `Arc<dyn BlobStore>` in `Parts` (the
  server already puts both there). New `lorebay_auth::delete_org_tenant` deletes
  an org, erases its scope key, ends its sign-ins and journals the erasure.
  Removing a person from an org ends their sign-ins in that org only.
- **Breaking:** Agent replacement, listing and revocation stay inside the
  caller's tenant: `POST /authorization-decision` with `replace_existing` now
  answers `agent_name: taken` when an active agent with that name belongs to
  another org, `GET /v1/namespaces/{namespace}/agents` lists only the caller
  tenant's agents, and `POST /v1/namespaces/{namespace}/agents/{agent}/disconnect`
  answers `not_found.generic` for another org's agent. Exchanging an
  authorization code at `POST /oauth/token` now guards and checks the code's
  stored tenant instead of the endpoint's org handle.
- **Breaking:** access-token `sub` is the account ID and `sid` is the
  sign-in's or session's ID, and `aud` is the API base; tokens expire with 60
  seconds of leeway; `person_sign_in` and `agent_sign_in` drop their
  `random_id` columns (recreate databases); `lorebay_auth::token_verifier`
  replaces `RefusingVerifier` and `default_token_verifier` for local tokens.
- **Breaking:** access tokens are ES256 JWTs naming their key by `kid`; the
  signing key is made at first start and stored wrapped by the key provider in
  the new `token_signing_key` table, so `data_directory/signing.key` is no
  longer read (recreate databases); `GET <api base>/oauth/jwks` and metadata
  `jwks_uri`; `Identity::new` is async and takes no directory.
- **Breaking:** `create_accounts` adds `account_deletion` (in `OSS_TABLES`);
  recreate existing databases. **Breaking:** `AccountStore::delete` takes
  `&OutsideIdentity` instead of an account ID and must succeed for an identity
  already gone. **Breaking:** `WriteOperation` adds `DeleteAccount`;
  `CallerError` and `ProfileError` add `AccountDeleted`.
  New `lorebay_auth::delete_account` and
  `lorebay_core::delete_personal_namespace` delete accounts, personal namespaces
  and scope keys and journal each erasure, while refusing deleted accounts'
  credentials with `caller.account_deleted` (401);
  `lorebay_core::lock_tenant_for_deletion` locks a live tenant `FOR UPDATE`. An
  MCP call from a deleted account answers 401 `caller.account_deleted` with its
  address's protected-resource metadata challenge.
- **Breaking:** `create_accounts` adds `account_change` (in `OSS_TABLES`),
  adds `account.updated_at` (set on account creation and name changes), and
  bounds `account.name` to 1–100 characters; recreate existing databases.
  `WriteOperation` adds `ChangeProfile`. Core adds `TenantSlug::as_str` and
  `lock_tenant_for_rename`. Auth adds `change_profile` and the leased
  `account_changes` job, which renames an account's person in each tenant, and
  updates the users-file first join to take the account's current username and
  name.
- **Breaking:** `lorebay_auth` removes `UserStore`, `FileUserStore` and
  `sync_people` in favor of `UsersFileAccounts` (password `AccountStore`) and
  Host-injected `UsersFileAccountMap` (`lorebayd_users_file_account` under
  `lorebayd_migration` in `lorebayd`); `ServerBuilder::users_file_accounts`
  refuses `users_file` when paired with a custom `account_store` or missing
  the map.
- **Breaking:** `AccountStore` takes `Option<&Secret<String>>` credentials on
  account and sign-in operations, returns `Option<FlowMode>` from `flow_mode`,
  adds `second_step`, `SecondStep`, `AccountFeature::SetupLinks`,
  `AccountStoreError` and `SETUP_LINK_NOT_OFFERED`
  (`409 setup_link.not_offered`), renames `RefusingAccounts` to `NoAccounts`
  (returning `Ok(None)` from `check_password` and `None` from `flow_mode`), and
  adds the org slug parameter to `FileUserStore::load`.
- **Breaking:** `lorebay_auth::default_sign_in_methods` returns the password
  and device code methods, and `lorebay_server` publishes them in discovery
  only when `users_file` is configured.
- **Breaking:** `remove_expired_credentials` now takes `&Database`,
  `&LibraryState`, `&dyn Clock` and `Duration` (and `SignInCleanupJob` reads
  `LibraryState` and `Arc<dyn Clock>` from `JobContext::parts()`),
  `WriteOperation` adds `DeleteExpiredAuthorizationCodes`,
  `DeleteExpiredDeviceSignInRequests`, `DeleteExpiredSignIns`,
  `DeleteReplacedRefreshTokens` and `DeleteUnusedClients`, and `WriteScope`
  adds `Server`.
- **Breaking:** `caller_resolver(&Parts, Surface)` now requires `Database`
  and `Arc<dyn Clock>` in `Parts`; `session` adds `refresh_token_hash`,
  `refresh_token_history` adds `session_id` (recreate disposable databases),
  and `lorebay_auth::retention_rules` returns session and device rules.
- **Breaking:** add `WriteOperation::CreateSession`, `session` and `device`
  tables (`OSS_TABLES`) and `lorebay_auth::session_routes()` (Internal-only
  `/v1/me/sessions` in `OSS_ROUTES`); browser session tokens are refused by
  current callers, and existing databases must be recreated.
- **Breaking:** `person_sign_in`, `agent_sign_in`, `oauth_code` and
  `device_sign_in_request` add tenant-binding columns (`person_sign_in`
  also adds `person_id`, `device_name` and `last_used_at`); recreate
  existing databases.
- **Breaking:** `AuthState` adds public field `people_source: PeopleSource`,
  breaking exhaustive struct literals. `AuthState::builder()` defaults
  `people_source` to `PeopleSource::Accounts`, and `lorebay_auth::state`
  defaults to `Accounts` when `PeopleSource` is absent from `Parts`.
- `lorebay_auth::PeopleSource` (`Accounts`, `UsersFile`) records whether org
  people come from accounts or a users file.
- `lorebay_core` adds `Write::ask_caller_policy` (the following
  `begin_operation` for the same caller, operation and space skips the
  caller policy and asks only Entitlements), `Eq` and `PartialEq` on
  `Caller`, `change_person_as`, `remove_person_as`, `PersonChange` and
  `RoleChange`.
- **Breaking:** remove `ServerBuilder::workers`, `WorkerStart`,
  `ServerBuilder::job_leases`, `ServerConfig::unused_client_lifetime_seconds`
  and `lorebay_jobs::run_job`.
  `RunnerSettings` requires assembled `parts`; dropping `RunningJobs` aborts
  its jobs. `lorebay_auth::jobs` takes the cleanup interval and unused-client
  timer. Add `Timers`, `ServerConfig::timers`, `JobContext::parts` and
  `lorebay_jobs::every_after`.
- `ServerBuilder::on_change` consumers run: in-write ones inside each write,
  failing it on error; log ones as jobs, each from its own position,
  registered at start.
- `EventKind`, Core's kind constants, `event_kinds`, `log_jobs` and
  `EventWakeJob` are new; a `file.version_deleted` event carries
  `owner_authorized`.
- **Breaking:** `Entitlements::audit_enabled` is required;
  `default_entitlements` takes an `AuditLog`; `Unlimited::new` takes it too;
  `lorebay_audit::consumers` takes the server's `Entitlements`;
  `LibraryInterfaces` takes `events`.
- **Breaking:** `bases.mcp` with path `/v1/discovery` is refused at startup.
  The path is reserved for discovery on every MCP origin; choose another
  MCP base path.
- **Breaking:** `HostRoute.provides` takes a list of `Capability` values,
  `ManyOrgs` and `CreateOrg`, for discovery. `HostRoute.signature` declares
  a callback's signature check: a missing or bad signature answers the
  check's 401; a verified one answers 501 where its surface is unreleased.
  The body is read within the route's limits before the signature check.
- **Breaking:** `AccountFlow` names `EmailChange`, `Recovery`, `SessionToken`,
  `SignUp` and `SocialSignIn`; `SignIn` is removed.
- **Breaking:** `lorebay-types::Bases` replaces `PublicUrl` in `Parts`,
  `ServerConfig.bases` replaces `public_url`, and `AuthState.bases`
  replaces `public_url`. `Identity::new` takes the API issuer. Signed
  file URLs stay beneath the web base.
- **Breaking:** Auth `Config` adds required `hash_key` and `validate()`;
  `Identity::new` validates it. `AuthState.rate_limits` is removed; Identity
  holds the limiter and its prebuilt registration window. Auth routes require
  the listener's `ClientIp` extension.
- **Breaking:** `lorebay_auth::Config` removes `login_rate_limit` and
  `login_rate_window_seconds`, and `DeviceError::InvalidUserCode` maps to
  404 `not_found.generic`.
- **Breaking:** The `account_id` foreign keys of `person_sign_in`,
  `agent_sign_in`, `oauth_code` and `device_sign_in_request` reference
  `account`; recreate existing databases. `PersonCaller.account_id` and
  `AgentCaller.account_id` identify the account. Both callers carry the
  linked `person_id` and derived `tenant_kind`;
  `VerifiedCaller::library_caller` preserves them. Account-bound request
  processing locks the account, tenant and account-person link before
  credential rows. Approvals refuse a person removed while waiting for
  those locks.
- **Breaking:** Host Web API routes declare logical `/v1/...` paths.
  Public mounts them beneath `bases.api` (`/api/v1` by default); Internal
  serves `/v1` directly and no longer serves `/api/v1`.
  Host route paths allow only whole-segment `{name}` parameters and no
  literal braces, including the escaped `{{` and `}}` forms.
- **Breaking:** `default_blob_store` is async, returns `Result`, and selects
  local disk (default) or `S3BlobStore` from `storage.blob_store`;
  `RefusingBlobs` is removed. `BlobStoreKind`, `storage.blob_store` and
  `storage.path` configure the store; the server stores blobs in `blobs/`
  in its data directory unless `storage.path` says otherwise.
- **Breaking:** MCP's tool catalog is built at startup from Core's tools and
  the host's `.mcp_tools()`. A host tool's name carries its prefix, a
  lowercase word and `_`, such as `ref_list_reviews`. A duplicate name or a
  missing prefix refuses the start with an error naming the tool. A tool
  whose `surface` isn't released is left out of `tools/list`, and calling it
  answers the tool error `server.feature_unsupported`. A host tool's database
  timeout answers HTTP 503 `server.timeout` with `Retry-After: 1`, as Core's
  tools do. `lorebay_mcp::state(&Parts)` requires `Bases`, `Database` and
  `Released` in `Parts` and reads any `Vec<McpTool>` stored there.
  `McpTool.input_schema` is a JSON object (`serde_json::Map`).
- **Breaking:** `TaskInclude::Outline`, `TaskRead.outline` and `read_outline`
  replace the scratchpad names; `TaskTarget.task_id` also takes the task's key
  when `path_space` names its space; `KnowledgeInputError::KeyShapedName` and
  `AgentFileTextError::KeyShapedName` are new.
- **Breaking:** Users-file synchronization joins, restores and removes org
  people through their account and `account_person` link. A first join
  links a new person as `member`; rejoining keeps the linked person's ID,
  name and first-added time without restoring space roles. Removal keeps
  the account, personal namespace and link. Several removed people sharing
  a username no longer refuse startup. Core's `removed_people_by_username`
  is removed.
- **Breaking:** `WriteOperation` gains `CreateAccount`; `WriteScope` gains
  `Account`. Auth's create migration adds `account`, `account_identity` and
  `account_person`; recreate existing databases. Each new users-file name
  gets an account and a personal namespace whose slug is its username, with
  its person and account link, in one write before joining the org. Names
  held as current or retained org slugs refuse startup. Users-file names
  that are reserved or do not have a valid tenant-slug shape also refuse
  startup.
- **Breaking:** `WriteOperation` gains `DeleteTenant`. Host-only
  `delete_tenant` tombstones and records a tenant as its entry's sole
  operation, refusing personal namespaces with `tenant.personal_namespace`.
  Bulk tenant ID, slug and creatorless discovery reads omit deleted tenants;
  slug reservation still reports their held slugs. Other tenant-scoped Core
  access and otherwise valid Auth calls refuse with `not_found.generic`.
  Auth keeps bad-credential, replay and expiry precedence; OAuth keeps its
  own error envelope. Web API and MCP refuse otherwise valid callers for
  deleted tenants. Signed URLs for registered content refuse new requests
  after commit. Restarting bootstrap with a deleted org's held slug fails.
  Abandoned-upload scans exclude deleted tenants before pagination, keep
  their rows, and recheck liveness under the cleanup group's tenant
  key-share lock.
- **Breaking:** Web API and MCP caller boundaries and signed downloads map
  typed tenant refusals to HTTP 404 `not_found.generic` instead of 500,
  retaining unauthorized challenges and timeouts. Signed uploads check the
  registered file's live tenant before accepting bytes through Core's new
  `check_agent_file_upload`; unregistered locations remain allowed.
- **Breaking:** Auth credential transactions lock the live tenant before
  child credential locks and writes, including refresh/code replay and
  bound device polling. Direct agent listing checks the live tenant;
  revocation holds its tenant lock through commit. Auth and OAuth map
  typed tenant refusals to HTTP 404 `not_found.generic`, retaining their
  existing response formats, unauthorized challenges and timeouts.
- `ServerConfig.web_process_url` selects an optional HTTP(S) web upstream.
  Public fallback preserves cookies, redirects and streamed bodies;
  Internal and Render never forward web requests.
- **Breaking:** Core's tenancy schema adds nullable `deleted_at`; recreate
  existing databases. Tenant and person access refuses missing or deleted
  tenants with `not_found.generic`; bulk tenant discovery omits them.
  Person readers accept a pool or transaction, snapshot pooled reads and
  return `TenantError`; `read_role` returns
  `SpaceAccessError`. `delete_memberships_by_accounts` takes a transaction
  and tenant ID. Core locks live tenants before child writes, retaining
  ordinary key-share, person no-key-update and counter write-strength
  locks through commit.
- **Breaking:** `TenantKind::Personal` replaces `User`; `Caller` carries
  `tenant_kind`, and host `add_person` takes the trusted target kind.
  Personal namespaces refuse a distinct person ID, including after removal,
  with `tenant.personal_namespace`. Person writes and startup identity
  selection serialize under the same tenant-row lock through commit.
- **Breaking:** People expose `left`; current administrative removal and
  restoration set it false. Usernames are unique only among active people.
  Removed people retain their names and first-added times; changes skip
  removed identities. Username filters prefer the active holder or a sole
  historical identity, with no match for ambiguous history.
- **Breaking:** User synchronization considers active people for removal.
  Existing databases must be recreated because the tenancy create
  migration changed.
- **Breaking:** The create migration adds `server_setting`; start with fresh
  databases. Its UUIDv7 singleton stores NULL for unlimited quotas, storage
  in bytes, and JSON selectors defaulting to `everyone` and `server_admins`.
- `ServerCommand` and `ServerBuilder::command` let hosts forward a parsed
  shared command; `ServerCommand::try_parse_from` parses argument sources.
- **Breaking:** `ServerBuilder::run()` parses process arguments unless
  given a command. Omission selects `Serve`; `build()` does not parse.
- **Breaking:** `HostRoute` has a `limits` field. Mounted host groups
  enforce independent HTTP limits, defaulting to JSON, 1 MiB bodies,
  30s body idle, 120s whole body and 30s handler timeout, inside release gates.
- **Breaking:** `WriteOperation` is exhaustive; `ChangeTenant` and
  `ChangePerson`, with `change_tenant` and `change_person`, replace the
  rename operations and functions without aliases.
- **Breaking:** Operation records carry the target `WriteScope`, common
  space and per-object `Refs`, retaining containment and versions.
  `DatabaseTransactions::commit_write` receives every ordered record.
  `LibraryState::finish_write` commits a handed transaction through that
  adapter, then performs its pending file deletions; `delete_committed_files`
  is removed. Hosts pass an empty collection when no Core operation changed
  data.
- **Breaking:** Waiting request submissions preserve the source task's
  result version in their records, including after approval resumes that task.
- **Breaking:** A work-only process serves health probes alone on Internal;
  application and host routes answer `not_found.generic`.
- **Breaking:** `ServerConfig::validate`, and with it `ServerConfig::load`,
  `build()` and `run()`, refuses one role on SQLite, and one role on
  Postgres unless `jobs.leases` is `LeaseBackend::Postgres`.
- **Breaking:** Unchanged tenant, person and task reports commit no
  record. Real result versions and state transitions still record.
  File-row deletion records each file with its tenant, space and task in
  the deleting commit. Later cleanup records only actual queue or scan
  progress changes under tenantless system scope, without ownership refs.
- `begin_org_write` starts a bounded write that serializes org bootstrap
  and person creation per database until commit or rollback.
- **Breaking:** `OrgDirectory::bootstrap` takes the library and database
  and returns the org's tenant ID; `ConfigOrg` is the default while
  `org.bootstrap` is on.
- **Breaking:** `sync_people` takes the org's tenant ID in place of a
  bootstrap closure.
- **Breaking:** `AuthState.org_tenant` holds the bootstrap org's ID;
  `AgentCaller` and `PersonCaller` carry their `tenant_id`. `Identity::new`
  takes `Parts` and `OrgTenant` for its startup dependencies.
- `tenants_without_creator` reads tenants made with no creator, in ID order.
- **Breaking:** `lorebay-server::Listener::WebHost` becomes `Internal`,
  and host routes mount on their selected listener alone.
  `lorebay-http::ListenerKind` gains `Render`.
- **Breaking:** `HostRoute.surface` optionally gates host routes. Struct
  literals must supply the new field; its builder defaults to `None`.
- `lorebay-http` exposes listener classes on requests, `internal_only` and
  `feature_unsupported`. Wrap `internal_only` in `apply_problems` to render
  its refusal body.
- `lorebay_mcp::verify_call` checks an MCP call's token and address and returns
  the caller or the whole refusal; `transport_routes` and `metadata_routes`
  allow separate MCP and OAuth release gates.
- **Breaking:** `lorebay-server` removes `.release_gates()`, `ReleaseGates`,
  `ReleaseGatesCapabilities`, `AllReleased` and `default_release_gates`.
  `lorebay-types::Released` in `Parts` and route state replaces them;
  `.release()` adds host surfaces, on by default, beside Core's table.
  The `&'static [Surface]` entry in `Parts` is removed; hosts read effective
  release state with `Parts::get::<Released>()`.
- **Breaking:** `create_tenant` takes a `NewTenant` with the tenant ID and
  the creator, and an optional caller; `rename_tenant` takes the tenant
  ID and an optional caller. The creator is optional, and so is
  `Tenant.creator_person_id`.
- **Breaking:** `TENANT_NAME_MAX_BYTES` and `TENANT_SLUG_MIN_BYTES` are gone;
  `TENANT_NAME_MAX_CHARS` is added; `TenantSlug` refuses words on
  `lorebay_types::reserved`.
- **Breaking:** `lorebay-server` removes public `ServerBuilder::serve`; use
  `run` to bind and drain every role listener. `build` returns the Public
  router and requires no listener addresses.
- `lorebay-jobs::ProcessRole` deserializes `serve` and `work`.
- **Breaking:** `lorebay-config` removes `load_config`, `ConfigSources` and
  `ConfigError`; use `load_sections` and `SectionsError`.
- **Breaking:** `lorebay-telemetry` removes `LoggingConfig`, `LoggingError`
  and `init_logging`; use `init`.
- **Breaking:** `lorebay-database` removes `open_database` and `DATABASE_FILE`.
  `migrate` returns `MigrateError` and refuses Host changes to protected
  tables, including same-name column replacements on Postgres and SQLite.
  Unrelated Host migration errors retain their original causes.
  `DatabaseOptions::from_url` refuses Postgres URLs without a TCP
  host or Unix socket, with the new `DatabaseError::InvalidPostgresUrl`
  variant.
- **Breaking:** `lorebay-server` removes `Config`; `ServerConfig.auth`,
  `renderer`, `server.bind` and `tenant_slug` are replaced by `identity`,
  `previews`, `listen_address` and `org.slug`. It adds telemetry, notifier,
  org name and bootstrap settings, and worker settings; `audit` is a boolean.
  `org.name` and `org.slug` default to `Team` and `team`.
  `default_org_directory` takes `OrgConfig`, and `default_release_gates`
  takes `ServerConfig`. Startup registration refusals return `ServerError`.
- **Breaking:** `ServerBuilder` removes the `blob_store`, `bot_check`,
  `live_bus`, `notifier`, `org_directory`, `preview_renderer`,
  `rate_limit_store`, `sign_in_methods`, `sign_up_policy` and `token_verifier`
  setters; configuration selects their adapters.
- **Breaking:** `AuthState.database` holds `Database`, and
  `remove_expired_credentials` takes `&Database`. Auth's configuration
  errors use `SectionsError`.
- **Breaking:** `lorebay-audit` removes its empty `Config`; `consumers` and
  `retention_rules` take no argument.
- **Breaking:** `default_notifier` takes `&NotifierConfig`.
- `lorebay-types` exports `RESERVED_WORDS` and `is_reserved` for reserved
  first path segments.
- `Database::begin_write` and `Database::commit_write` bound caller-managed
  writes on the database side. `MigrationSet::protected_tables` names
  tables a later set must not change; `MigrateError` identifies refusals.
  `DatabaseOptions::is_transient` identifies memory and temporary databases.
- **Breaking:** `lorebay-jobs` exports `check_jobs`; the runner also rejects
  duplicate job keys with `RunnerError::DuplicateJob`.
- `lorebay-server` exports `ServerConfig::load`, `OrgConfig`, `ServerError`
  and `OSS_TABLES`; `ServerBuilder::purge_functions` registers Host purges.
- Auth, storage (including `S3Config`) and renderer configuration support
  `Deserialize`. Notifications adds the `NotifierConfig` section.
- **Breaking:** Core and auth create migrations use UUID columns for IDs,
  references and `*_by` values, and `timestamptz` columns for times on
  Postgres. Recreate existing databases.
- **Breaking:** `agent_sign_in.client_id` and `oauth_code.client_id` become
  `oauth_client_id`, referencing `oauth_client.id`. A null authorization-code
  client reference identifies the built-in CLI client.
- **Breaking:** Core writes require UUID strings for tenant and person IDs,
  including `Caller.tenant_id`, `Caller.person_id`, and `add_person`'s
  `tenant` and `id`. A write with another string returns a database error;
  a lookup by a non-UUID ID answers not found.
- **Breaking:** `lorebay_mcp::state` returns a `Result`, reporting a missing
  `LibraryState` or a public URL without a host or port. `McpState` holds
  Core's state, the built MCP transport, the database and the web base, and no
  longer implements `Default`.
- **Breaking:** `lorebay_mcp::transport_routes()` and `metadata_routes()` each
  serve `/{namespace}`; mount the first under the MCP base and the second under
  `/.well-known/oauth-protected-resource` plus the base's path.
  The `routes`, `router` and `router_with_display_name` functions are removed.
- **Breaking:** `lorebay-auth` no longer exports `MCP_PATH`.
- **Breaking:** `ServerConfig` gains `org` for the bootstrap org.
- **Breaking:** `ServerBuilder::build()` adds `/healthz`, `/readyz` and 404
  and 405 problem fallbacks. With `org.bootstrap` on it creates or renames
  the org through the org directory at start, then syncs the users file's
  people.
- **Breaking:** `ServerBuilder::run()` serves until SIGINT or SIGTERM, then
  drains connections and workers and closes the database.
- **Breaking:** `create_data_directory`, `library_settings` and
  `library_state` are private; assemble through `Server::builder`.
- **Breaking:** `ServerBuilder::serve` takes a bound listener and a shutdown
  future. `workers` and `WorkerStart` register host loops; `mcp_server_name`
  sets the name reported to MCP clients.
- **Breaking:** `lorebay-core-migration` and `lorebay-daemon-migration` are
  removed. Core and auth export their own numbered create migrations through
  `migrations()`; apply the complete OSS set with `lorebay_server::OssMigrator`.
  Recreate existing databases; startup refuses old history tables and unknown
  OSS migration versions.
- **Breaking:** `lorebay_database::migrate_database` is replaced by
  `migrate(connection, oss_migrator, host_migrations)`. It applies OSS then
  host migrations in one locked transaction and awaits rollback on failure.
  Import `MIGRATION_LOCK` from `lorebay-database`. Implement `MigrationSet`
  to preserve typed refusal errors; SeaORM migrators work directly.
- **Breaking:** `ServerBuilder::migrations` takes
  `lorebay_database::HostMigrations::of::<M>()` instead of a migration vector;
  the host migrator must name a distinct history table under its own prefix.
  The default registers no host migrations. `build().await?` migrates the
  database before constructing states.
- **Breaking:** `lorebay_server::oss_migrations` is replaced by `OssMigrator`;
  use it as a unit value. The OSS history is `lorebay_migration`.
  `MigrationRefusal` identifies earlier schemas and unknown recorded
  versions; Hosts present their own recovery instructions.
- **Breaking:** `lorebay_jobs::LeaseKey` holds a lease class and a key.
  `LeaseKey::new(key)` keeps library jobs in `lorebay_database::LEASE_CLASS`;
  a Host builds its jobs' keys with `LeaseKey::in_class(class, key)` under its
  own class, so the same key in two classes names two leases. `class` and
  `key` replace `get`. `RunnerError::DuplicateLeaseKey` and `LeaseKeyTaken`
  gain `class`, and the runner refuses two jobs only when both class and key
  match. `lorebay_database::LeaseConnection::try_take` takes and returns
  `(class, key)` pairs, and `free` takes a class and a key. The `create_jobs`
  migration adds `job_lease.lock_class`, unique with `lock_key`; a database
  where it already ran must be recreated. Keys 1 (`RETENTION_LEASE`) and 2
  (`ORPHAN_SCAN_LEASE`) are unchanged, and `LeaseKey`'s docs list them.
- **Breaking:** `ChangeConsumer` names itself with `name`, runs inside the
  transaction through `in_write`, and returns an optional `LogHandler`
  from `after_commit`. `Event` carries its ID, kind, schema version,
  operation, position, occurrence time, tenant, account, actor, refs,
  states, recipients, and metadata.
- **Breaking:** Core's existing `create_events` migration changes in place
  to create `event`, `consumer_position`, and `parked_event`. Recreate
  databases that already applied it.
- `lorebay-core` adds transactional event append, committed-prefix
  positions, log consumers with lease epochs and handler versions, parking
  with resumable replay, resync for pending publication during the current
  lease and on takeover, and event retention. Log consumers use the class
  and key supplied by their handlers. `EventRetentionJob` uses key 8 in the
  library lease class. Each append requires exactly one tenant or account
  per event and delivers the stored timestamp and ascending unique recipient
  IDs to in-write consumers. Handler data errors retry and park. Database
  outages leave the event pending for a later run.
  Parking uses `apply_failed` when the handler's code cannot be stored.
  On takeover, the new holder recovers inherited log and parked
  publication before applying more events. The bounded `event_scopes`
  read names up to 1,000 scopes in a range. A backlog skip
  uses it to request an all-stream resync if the candidate budget or scope
  limit prevents naming every scope.
- **Breaking:** `lorebay-storage::BlobStore` gains `append_journal` and
  `list_journal`, with `JournalEntry`, `JournalPage` and
  `JOURNAL_ENTRY_MAX_BYTES`; implement both, answering `Unsupported`
  without `erasure_journal`. Listings read each name's oldest version,
  including across delete markers, replacement writes and page boundaries.
  S3 journal writes make up to three attempts on a 409 conflict; the last
  conflict returns an error, and 412 confirms an existing entry.
- **Breaking:** `lorebay-storage::StorageError` adds `JournalMarkTooOld`
  with `mark`; update exhaustive matches.
- **Breaking:** the storage create migration adds `erasure_journal_mark`,
  seeded with its creation time, and the tombstone index `(entry_id, id)`;
  recreate existing databases.
- **Breaking:** `S3BlobStore::connect` reads the journal bucket's Object
  Lock configuration when `storage.s3.bucket` is set. It offers
  `erasure_journal` only under compliance mode with at least 42 days of
  default retention. An unset journal bucket, absent lock configuration
  (`ObjectLockConfigurationNotFoundError`), wrong mode or short retention
  logs an error and disables the journal. Every other failed check request,
  including `NoSuchBucket`, returns an error. The journal bucket needs
  `s3:GetBucketObjectLockConfiguration`, `s3:PutObject`,
  `s3:ListBucketVersions` and `s3:GetObjectVersion`.
- **Breaking:** `PurgeJob` writes the journal entry of each unjournaled
  erasure before it purges, never purges an erasure without one when the
  store offers the journal, and moves the journal mark each round. `erase`
  refuses with `TooLarge` when its journal entry would pass 1 MiB.
- `lorebay-storage` adds `journal_entry` and `reapply_journal`.
  `journal_entry` takes an `ErasureRecord` after commit, journals its entry
  and unjournaled tombstone owners oldest first, and confirms them in one
  write before the caller answers. `reapply_journal` re-applies journal
  entries the database lacks, then moves the mark, and refuses a mark more
  than 41 days old.
- `lorebay-testkit` adds `object_store::LockMode` and
  `TestObjectStore::locked_bucket`.
- `lorebay-testkit` adds conformance sets for the infrastructure ports:
  `conformance_key_provider!`, `conformance_blob_store!`,
  `conformance_job_leases!`, `conformance_rate_limiter!` and
  `conformance_live_bus!`. Each expands, in a test target, to the scenarios
  every adapter of its port passes, given the name of an async function that
  builds the adapter. The job leases, rate limiter and live bus sets take two
  processes' adapters, one shared value for a single-process adapter, and on
  a multi-replica adapter pass only where each process sees the other's
  leases, counts and hints.
- **Breaking:** `lorebay-audit`'s existing `create_audit` migration changes
  in place to create `audit_event`, and `retention_rules` now sweeps that
  table. Recreate databases that already applied the migration.
- Add the audit log consumer in `lorebay-audit`: one entry per recorded event, IDs and keys only, kept 400 days.
- **Breaking:** `LiveBus`, `Hint` and the bus capabilities move to `lorebay-core`.
  `publish` writes hints to the live outbox in the publisher's transaction,
  with `drain`, `announce`, `wake` and `subscribe` on the port. The default
  factory supplies the in-process adapter.
- **Breaking:** Live's existing `create_live` migration creates `live_outbox`.
  Recreate databases that already applied it.
- **Breaking:** `lorebay-audit` uses handler version 4. With `AuditConsumer::with_bus`,
  publishing a tenant hint is a required effect of inserting an audit entry.
  Publication recovery rebuilds tenant resync hints from stored audit entries.
- Add the in-process and Postgres live buses, the hub, the live stream and the
  live-hint consumer in `lorebay-live`. Postgres delivery uses `LISTEN` and
  `NOTIFY` across processes and requests a resync of all scopes on an
  unreadable notification. `LiveOutboxJob` drains rows left by stopped writers.
  When live hints fall more than one second behind, the consumer skips to the
  log head and resyncs all stream scopes, including accounts and live views.
- **Breaking:** `lorebay_notifications::NotificationType` declares its key,
  class, update kind, email rule, moments, surface and handler. Replace the
  `name`, `from_events` and `templates` fields with the new declaration
  and record recipients on each event in place of the `Recipients` callback.
- **Breaking:** the `create_notifications` migration changes in place to
  create the notification, code, code length, read state and preference
  tables. Recreate databases that already applied it.
- **Breaking:** the `create_notifications` migration also creates tables
  for email delivery intents, batching windows, relay items and digest
  settings. It adds a digest fan-out bookmark with an index for resuming
  interrupted slots, digest period progress, and indexes for due claims,
  batching and relay partitions. Recreate databases that already applied it.
- **Breaking:** `lorebay_notifications::Notifier` offers one channel, email.
  `Channel::Webhook` is removed. `NotifierCapabilities` lists the offered
  email classes and `Notifier::from` supplies each class's full
  `Lorebay <address>` identity. `RenderedEmail` replaces
  `RenderedNotification` with class, From, To, subject, plain text, HTML
  and an optional one-click unsubscribe URL. `deliver` returns
  `Delivery::Sent`, `Retry` or `Failed` in place of `Result<()>`.
- **Breaking:** `RecipientDirectory::email_accounts` replaces
  `verified_addresses` with typed account status and verified-address
  reads. Implement `read_notifications` to return current access, request
  state and render facts scoped to the recipient and namespace.
  `AddressRead::send` replaces `still_owed` with an ended or owed state
  and an optional transient action. Each attempt reads that action fresh
  and uses it only in the outgoing render. Debug output for
  `RenderedText`, `Action` and `Link` omits their contents.
- **Breaking:** the notification consumer writes independent delivery
  intents and relay items for supported email classes and recomputes
  digest scheduling on Profile changes. Its library handler version is
  3. `PipelineSettings` adds notifier capabilities, a clock and a digest
  timer, with defaults for each. `RelayCopy` adds `QuestionAnswer`.
- `lorebay_notifications::DeliveryWorker` claims due intents, rechecks
  current recipient state and preferences, and sends outside database
  writes. Attempts can retry for up to 24 hours after the intent is due.
  The worker records an outcome only for its current claim and clears
  stored recipient addresses when an intent settles. Blank addresses and
  addresses containing control characters fail without a send. Batched requests
  get five individual emails per person, tenant and agent within a
  one-hour window, followed by one summary.
- `NotifierConfig` and `MailgunNotifier` provide Mailgun sending with
  separate Security, Transactional and Activity identities and keys.
  The adapter disables tracking and bounds receipt reads. An accepted
  email with an oversized or unreadable receipt settles without a message
  ID. The worker honors `Retry-After`. The adapter offers email only with
  a valid API URL and at least one usable sending identity.
- **Breaking:** notifications `Config` gains `unsubscribe_keys` for
  rotating base64url signing keys. The library adds signed category
  unsubscribe links, one-click headers, and a token operation to turn
  off the category for an active account. Unsubscribe links retain the
  web base path and use the signed token as their sole query parameter.
  Category email waits if keys
  are absent. Hosts construct and register the delivery jobs explicitly.
- Always-sent emails put the policy before the reason in plain text and
  HTML. `always_sent` composes the settings sentence from released
  declarations with subscribed moments and offered email classes, and
  capitalizes the start of the sentence.
- `lorebay_notifications::DigestJob` schedules a digest intent per tenant
  when the notifier supports Activity email and skips accounts undergoing
  deletion without advancing their schedule. It resumes interrupted
  tenant fan-out with the original slot and period. `DigestSections`
  supplies requests and changed goals around the authorized Inbox lines
  from that namespace for a fixed digest window. The email lists the first
  five waiting requests and counts any remaining. `set_digest_setting` stores the cadence,
  local hour and quiet-day rule with the email choice, using the Profile
  time zone to calculate the next slot. A setting or Profile update whose
  schedule still matches a due slot keeps that slot. An issued scaled
  period remains scheduled once even after its intent expires.
- `lorebay_notifications::RelayCopyJob` schedules Transactional copies for
  outstanding decisions. A prompt includes held answers, which otherwise
  wait for their own local midnight and keep that slot if the job is late.
  Only decisions from the current local day count toward that day's copy.
  The consumer classifies answers and the job
  commits each copy in the same account order, so a concurrent answer
  joins the prompt or waits for release. The authorized relay read supplies
  the agent and space for each rendered entry. Each copy includes take-back
  guidance. A single decision has a navigation button, and several decisions
  each have a text link.
- `NotificationRetentionJob` keeps each event delivery intent until its
  source event disappears and each slot intent for seven days after its
  slot.
- **Breaking:** notifications `retention_rules` supplies age-based rules
  for batching windows after two hours and assigned relay items seven days
  after their slots.
- `lorebay-notifications` adds a checked registry for Core's account
  security and tenancy notices and Host types. Addressed types omit an
  Inbox kind, and event schema versions start at one. Org removal and
  departure raise Personal Inbox updates without email. Org additions
  name the person who added the reader when their name is available.
  The event-log consumer writes Inbox updates with stable account-scoped
  codes and publishes account hints. The library provides Inbox candidate
  reads and marks, account-wide email preferences, and a retention job that
  expires updates and holds their codes for at least 90 days after disappearance.
- **Breaking:** `lorebay-storage::ScopeKeys::new` takes
  `lorebay_database::Database` instead of `sea_orm::DatabaseConnection`.
  New scope keys use bounded writes on the runtime pool. `StorageError`
  converts from `WriteError<StorageError>`.
- `lorebay-types` computes SHA-256 with `aws-lc-rs` instead of `sha2`; Hosts
  building it, or any crate that depends on it, compile AWS-LC and need a C
  compiler.
- **Breaking:** `lorebay-database` uses a 30-second acquire timeout and a
  separate 5-second startup connect bound for its pools, and exposes
  `is_database_timeout` for pool acquisition and backend write timeouts
  through error sources.
- **Breaking:** `lorebay-database::WriteError::Timeout` carries a
  `DatabaseTimeout` source; update constructors and tuple-variant patterns.
  `is_database_timeout` recognizes this source through wrapper errors.
- **Breaking:** `lorebay-database::WriteError<E>` exposes operation and
  database errors through `Error::source`. Erasing a manually constructed
  `WriteError<E>` as an error requires `E: Error + 'static`. The bound
  already applies to operations passed to `Database::write`.
- **Breaking:** `lorebay-mcp` answers a tool call's database timeout (pool
  acquisition or a write past its bound) with HTTP 503 `server.timeout` and
  `Retry-After: 1` instead of a tool error result. A timeout while resolving
  the caller returns the same 503 instead of a bare 500.
- **Breaking:** `lorebay-web-api` removes `ApiState`, `lorebay_web_api::state`
  and `FromRef<AppState> for ApiState`. Hosts implement `WebApiState` with
  Core's library state, a Web API caller resolver and a `LocalFiles` store.
  API routes are relative to the host's API prefix; `file_routes()` serves
  signed content URLs at the root. The crate exports `ApiCaller`,
  `WebApiError`, `LocalFiles`, `LocalFilesError` and `list_options`. A
  database pool or write timeout answers 503 `server.timeout` with
  `Retry-After: 1`, including during caller resolution and signed-file
  downloads; other internal failures remain 500.
- **Breaking:** `lorebay_server::local_files::StorageError` moves to
  `lorebay_web_api::LocalFilesError`; update imports for local store errors.
- **Breaking:** `AuthState` no longer implements `Default`;
  `lorebay_auth::state(&Parts)` returns a `Result` that names a missing
  part. Supply the database, library, identity, consent pages, rate limits,
  clock, public origin as `lorebay_types::PublicUrl`, and auth
  config before constructing it.
- **Breaking:** `ServerBuilder::build()` is async and returns
  `Result<Router>`; call `build().await?` to create the data directory and
  open the database and local stores.
- **Breaking:** `ServerBuilder::run()` serves through
  `lorebay_http::serve`, as `lorebayd` does: every route gets the peer
  `SocketAddr` extension, and connections are HTTP/1.1 without upgrades.
- **Breaking:** `ServerConfig` holds persistence, public origin, users-file,
  upload and cleanup settings alongside the `identity`, `storage`, `http`,
  `jobs`, `telemetry`, `org`, `notifier`, `notifications`, `previews` and
  `live` sections. `database_url` is a required `Option<Secret<String>>`.
  Auth's `Config` holds token lifetimes and rate limits.
- **Breaking:** `lorebay_auth::routes()` serves the sign-in, user and
  agent API routes instead of an empty router, and `oauth_routes()` serves
  the root OAuth routes. Both answer a database pool or write timeout with
  503 `server.timeout` and `Retry-After: 1`. `lorebay-auth` also exports
  `VerifiedCaller`, per-surface caller resolvers, `MCP_SURFACE`,
  `WEB_API_SURFACE`, `OrgTenant`, `sync_people`, `list_options`,
  `ConsentPages` and `default_consent_pages`, `AgentCaller`, `PersonCaller`,
  `PersonCallerError`, `Identity`, `UserStore`, `FileUserStore`,
  `hash_password`, `no_store_headers`, `CredentialCleanupError`,
  `RemovedCredentials` and `remove_expired_credentials`.
- `lorebay-server` adds `consent_pages` on its builder and `LocalDirectory`,
  the URL-based file store. The builder's MCP server name defaults to
  `Lorebay`; the daemon supplies `lorebayd`.
- **Breaking:** `lorebay-storage::StorageError` adds `DuplicatePurgeFunction`
  with `scope_kind`, `cause` and `name`; update exhaustive matches. Its create
  migration adds `erasure_entries`, `erasure_tombstones`, `purge_rows` and
  the `scope_keys` parent index, and replaces the tenant and space indexes
  with `(tenant_id, scope_kind, scope_id)` and `(space_id, scope_kind,
  scope_id)`; recreate existing databases.
- `lorebay-storage` adds `erase`, `record_bytes`, `take_bytes`,
  `lock_scope_for_publish`, `covering_tombstones`, `ErasureRegistry`,
  `PurgeFunction`, `LocationOwner`, `purge_functions`, `PurgeJob`, `OrphanScan`
  and `ORPHAN_SCAN_LEASE` (key 2). Erasure records permanent tombstones,
  nulls scope keys and queues purges in the caller's write. The registry
  runs each pair's functions in name order with separate progress. In each
  work process, `PurgeJob` polls every second through `JobRunner`, using
  its context's bounded writes and renewable 20-second claims. It splits
  large scopes, prioritizes hour rows and reports overdue targets. Due times
  use the database clock. Failed rows yield to other obligations; a bytes
  delete times out after five seconds. `OrphanScan` runs at startup and
  daily under lease key 2, checking owners and bytes rows in one snapshot per
  page. Failed snapshots or deletes yield to later pages; only unreferenced
  old objects leave. `S3BlobStore` lists at most 1,000 objects per page.
  `retention_rules` removes done purge rows at retention's next run.
- **Breaking:** Core's tenancy create migration includes `member`; recreate
  existing databases.
- `lorebay-core` adds member operations: `create_space_as_owner` creates a
  space and makes the caller its owner. Other operations add, change and
  remove members, read the roster (using auth's OSS `agent_sign_in`), read
  roles and memberships, and delete memberships for account removal.
- **Breaking:** `lorebay_core::members`, `lorebay_server::local_files`
  and `lorebay_types::public_url` are private; import their items from
  the crate roots. `members::create_space` is `create_space_as_owner`.
- **Breaking:** `lorebay-storage` removes `KeyProvider::signing_key` and
  `SigningKey`; the refusing default key provider is removed. Providers
  implement `generate` and return `KeyMaterial`/`WrappedKey` through typed
  `KeyProviderError` errors; `WrappedKey::master_key_id` is a UUID.
  `default_key_provider` returns `LocalKeyFile`, opened on first use.
  `Config` gains `key_file` (unset by default) and `root` (`lorebay`). Its
  create migration includes `scope_keys`; recreate existing databases.
- **Breaking:** `lorebay-storage::StorageError` adds `Corrupt`,
  `InvalidLocation`, `InvalidRange`, `InvalidScope`, `KeyFile`, `KeyRefused`,
  `KeysUnavailable` and `ScopeErased`; update exhaustive matches.
- `lorebay-storage` adds streaming sealing and range opening, checked scopes
  and locations, and persistent scope-key chains. Roots share unwraps and
  expire from a zeroed-on-drop cache after five minutes. Root-key generation
  and unwrapping get one second per attempt and one retry for throttling,
  unavailability and timeouts; retryable failures return
  `StorageError::KeysUnavailable` (`storage.keys_unavailable`) with a retry
  delay. Refused keys fail immediately, key-file errors return
  `StorageError::KeyFile`, and internal errors return `StorageError::Other`.
  A chain that disagrees with stored keys is refused before any key is
  created, and locations enforce owner kinds.
- **Breaking:** `lorebay-testkit`: `database::postgres` starts its own Postgres
  container through Testcontainers; `POSTGRES_URL` is removed. Drop any
  hand-started test Postgres.
- **Breaking:** `lorebay-types`: `Secret`'s `Debug` output is `[redacted]`,
  and `Secret` implements `Display` with the same text. `lorebay-types` adds
  the keyset cursor codec (`encode_keyset_cursor`, `decode_keyset_cursor`,
  `KeysetPosition`, `SortKey`, `CursorBinding`, `CursorError`).
- `lorebay-config`: `load_sections` loads typed sections from defaults, a JSON
  file, a dotenv file and the environment. It rejects unknown keys in known
  sections and ignores unknown top-level sections. Settings use plain structs,
  unit-variant enums, maps, lists, and scalars. A choice with data uses a
  struct with a unit-enum `kind` field. `comma_list` reads lists from one
  comma-separated value.
- `lorebay-telemetry`: `Config` (the `telemetry` section), `Telemetry::start`,
  `init` and `TelemetryGuard`: JSON or text logs, and OTLP/HTTP export of spans
  and metrics only when `telemetry.otlp_endpoint` is set. `Telemetry` and
  `TelemetryGuard` implement `Debug`. The compiler warns when a caller
  discards the guard returned by `init`.
- `lorebay-problem`: `Problem`, `ErrorCode`, `InvalidField` and `ProblemDocument`
  (RFC 9457, `type` `about:blank`, `exit_code` per router).
- **Breaking:** `lorebay-base` is removed. Import `Clock` and `SystemClock`
  from `lorebay-types`; `ConfigSources`, `ConfigError` and `load_config`
  from `lorebay-config`; `LoggingConfig`, `LoggingError` and `init_logging`
  from `lorebay-telemetry`; and `run_job` from `lorebay-jobs`. Replace
  `RateLimiter`, `RateLimitKey` and `RateLimitError` with
  `lorebay-http`'s `RateLimitStore::hit`, `Decision` and `address_key`.
- **Breaking:** `lorebay_http::RefusingLimiter` is removed.
  `default_rate_limit_store` returns `MemoryRateLimitStore`, which counts
  attempts in memory with fixed windows. Construct it with an injected
  `Clock` when controlling time; clones share counters. Use disjoint key
  prefixes for independent limits and `address_key` for IPv4 and IPv6 /64
  peer grouping.
- The foundation crates export `now_millis` in `lorebay-types`, problem
  types in `lorebay-problem`, list queries, readiness probes and HTTP
  serving in `lorebay-http`, connection and migration helpers and
  `begin_read` in `lorebay-database`, and local file listing and URL
  signature helpers in `lorebay-storage`. Enable `sqlite` and/or `postgres`
  on `lorebay-database` for the backends the Host uses.
- **Breaking:** `lorebay-http`: the Web API contract layer: `Page`, `PageQuery`,
  `ApiTime`, `ProblemResponse` with the router's codes and `apply_problems`,
  `apply_limits` with `RouteLimits`, `apply_listener` with `ClientIp`, and
  `public_openapi` and `openapi_route`. `Config` gains
  `trusted_proxies` (`http.trusted_proxies`); build it with `Config::builder()`
  or `Default`.
- `lorebay-http`: idempotency records (`idempotency_layer`, `IdempotencyKey`,
  `claim_write`, `register_bulk_run`, `claim_item`) with migration `create_http`
  (`idempotency_run`, `idempotency_item`, `rate_limit`) and their retention
  rules. `RequestDigest::from_bytes` accepts a bulk run's whole-input
  SHA-256 digest for every batch. `Idempotency-Item` requires a nonempty
  string of ASCII digits. `Claim`, `FreshRun`, `ItemClaim` and `FreshItem`
  implement `Debug`.
  **Breaking:** `RateLimitStore::hit` takes a window and an
  `AttemptLimit` with an optional doubling wait, and adds `check` and
  `reset`; `RateWindow` is removed. Adds `DatabaseRateLimitStore` (shared),
  which implements `Clone` and prints only its type name with `Debug`.
  A fixed-window hit starts a fresh count if the supplied window has
  already elapsed.
- `lorebay-database`: `DatabaseOptions` from `database_url` (with
  `connect_for_migrations`), `Database` with read-only pool sessions on Postgres and
  `write`, with a 1-second work deadline and unbounded commit on both backends,
  and `fetch_page` for keyset pages. Postgres uses `transaction_timeout` for
  running statements, and SQLite uses a progress handler and a separate
  write-lock timeout. Connections require the selected backend's Cargo feature
  and create new SQLite files with mode `0600`.
- **Breaking:** `lorebay-jobs`'s `Job` gains `role` and `mode` (`ProcessRole`,
  `RunMode`, `LeaseKey`), and `run` takes a `JobContext` with `database`,
  `step` and `stopped`. Replace `JobLeases`'s `acquire`, `renew` and `release`
  with a `LeaseSession` opened through `JobLeases::open`. The session offers
  `try_take` of many keys in one call, `free`, `heartbeat` and `close`.
  `RefusingLeases` is removed. `InProcessLeases` is the default, and
  `PostgresLeases` holds session-level advisory locks. `lorebay_jobs::Config`
  gains `leases` (`jobs.leases`) to name the adapter. Build the config with
  `Config::builder()` or `Default`. The crate adds `JobRunner`, `every`,
  `RetentionJob`, `load_job_cursor`, `save_job_cursor` and the `create_jobs`
  migration (`job_lease`, `job_cursor`). `jobs` registers the retention job
  with the supplied rules. `lorebay_database::RetentionRule` gains `children`.
  Its builder defaults `children` to an empty slice. `lorebay-database` adds
  `LeaseConnection` and `LEASE_CLASS`.
- **Breaking:** The library crates are renamed `lorebay-types`,
  `lorebay-core` and `lorebay-mcp`, move to `libs/rust/`, and take the
  workspace version.
- `lorebay-types` adds `Parts`, a map holding one value per type, and the
  `Unsupported` error. `lorebay-core` adds the `Entitlements` port
  with its `Unlimited` default; the `ChangeConsumer` trait with `Event`;
  and `Config`, `jobs`, `consumers`, `retention_rules` and `migrations`.
  Core's `consumers` and `retention_rules` return empty lists.
  `lorebay-mcp` adds `McpState`, `state` and `routes`, which serves nothing
  yet.
- **Breaking:** `Surface` moves from `lorebay_server::Surface` to
  `lorebay_types::Surface`. Update imports for release-gate implementations
  and `ServerBuilder::release`.
- **Breaking:** `McpTool` gains `surface: Option<Surface>` for its release
  gate. Set `surface: None` on existing struct literals for ungated tools.
  The builder defaults to `None`, and the field appears in debug output.
- **Breaking:** `SignInCapabilities::providers` changes from `Vec<String>`
  to `Vec<OidcProvider>`. Supply an `OidcProvider { id, name }` with a string
  ID and display name for each configured OIDC provider. Keep the list empty
  for other sign-in methods.
- The `BotCheck` trait documentation includes password sign-in alongside
  sign-up and recovery.
- **Breaking:** `lorebay_renderer::routes`, `lorebay_renderer::state` and
  `RendererState` are removed, along with the server's
  `FromRef<AppState> for RendererState` implementation. Remove the empty
  renderer router from Host composition and drop its state wiring. Use the
  `PreviewRenderer` port to supply a renderer adapter.
- **Breaking:** `PreviewRenderer::render` takes a `RenderRequest` and streams
  the rendition, then its facts.
- Add the renderer sidecar (`lorebay-renderer serve`, feature `sidecar`) with
  PDF renditions in a sandbox with no network, and its HTTP client.
- **Breaking:** `lorebay_http::purge_expired_idempotency` is removed. Remove
  its call sites. The server drops its no-op idempotency purge job.
- `lorebay_database::RetentionRule` names a `table` and `age_column` and
  records its retention `window` as a `Duration`. `lorebay-http`, `lorebay-auth`,
  `lorebay-audit` and `lorebay-storage` each export
  `retention_rules(&Config) -> Vec<RetentionRule>` and return an empty list.
- **Breaking:** `lorebay_jobs::jobs` takes `Vec<RetentionRule>`. Pass the
  collected rules, or `Vec::new()` when there are none. The function returns
  an empty job list.
- Tenant people have product-supplied records through `Person`, checked
  `PersonDetails` and handed `add_person`, `rename_person` and `remove_person`
  operations. Products add their own removal effects in the handed transaction.
  Writes record `WriteOperation::AddPerson`, `WriteOperation::RenamePerson`
  or `WriteOperation::RemovePerson`. `people_in_tenant`, `person_by_id` and
  `person_by_username` include removed records; `list_people` pages the active
  directory. `PersonError` exposes `person.id_taken`, `person.username_taken`,
  `person.not_found`, `request.invalid_body`, `request.invalid_query` and
  `server.internal` codes, plus caller and tenant errors.
- **Breaking:** `PersonNames` and `LibraryInterfaces.names` are removed.
  Names and username filters read tenant person records, including historical
  names after removal. Person rows follow tenants and precede tasks in the
  library lock order; removal takes the person before product cleanup rows.
  Existing person rows are read with `FOR NO KEY UPDATE` on Postgres;
  removal permits foreign-key key-share checks while excluding other changes
  to the same person.
- **Breaking:** Tenant slugs reject the shared reserved list and every
  one- and two-character value. `TenantInputError::ReservedSlug` reports this
  refusal; `TENANT_SLUG_MIN_BYTES` exposes the minimum accepted length.
- **Breaking:** The create migration adds `space_person`
  in place; existing databases must be recreated, with no upgrade step.
- Products may join `space_person` read-only on `id`, `tenant_id`, `username`
  and `removed_at`; changing these contract columns is breaking.
- Tenants have names, current and retained slugs, creators and creation times.
  Core exposes creation, renaming, slug availability with suggestions, slug
  resolution and batch reads by ID and slug. The product supplies the tenant ID
  in the caller and authorizes these operations. Tenant writes record
  `WriteOperation::CreateTenant` or `WriteOperation::RenameTenant`.
- **Breaking:** `create_space` allocates its number from the tenant's atomic
  counter instead of accepting a number; `highest_space_number`,
  `SpaceInputError::InvalidNumber`, `SpaceError::NumberTaken` and its
  `space.number_taken` code are removed. Unexpected insert failures propagate
  as database errors. `SpaceError::Tenant` wraps tenant errors; `create_space`
  returns `tenant.not_found` when the caller's tenant has no record. Products
  must create their tenant before creating its first space.
  Space numbers and keys are unique within a tenant. The create migration adds
  `space_tenant` and `space_tenant_slug`, a tenant foreign key and the unique
  `(tenant_id, number)` index in place. Existing databases must be recreated;
  there is no upgrade migration.
- `LibraryState::run_write_in_transaction` takes a transaction
  and a closure, returning ordered change records and pending file deletions.
  Its first operation may act on existing data; later operations may act
  only on a tenant or inside a space created by the same entry call. Tenant
  creation, tenant renaming and unscoped cleanup are first-operation-only.
  Creating a space after the first operation requires a newly created tenant,
  so one entry call may create a tenant and its optional first space. Tenant
  rows precede all other library row kinds in the lock order. The product
  calls the entry once per transaction, owns commit/rollback and calls
  `finish_write` to commit and perform pending byte deletions. SQLite callers
  begin immediate and make no nested call that opens its own transaction.
  `run_write` retains its signature and exactly-one-operation behavior, with
  no extra statement.
- **Breaking:** The cleanup batch-size constant is private to the crate.
- **Breaking:** Both cleanup rounds take `&LibraryState` and return
  `CleanupResult { removed, work_left }`. Each call processes at most 100
  entries within 20 seconds, persists its cursor and pending deletions,
  resumes after cancellation or a new state, and serializes overlapping
  calls of the same kind sharing a state. The kinds advance independently.
  Products call again immediately while work remains. Each completed deletion
  attempt is acknowledged; refusals are logged while later work continues,
  and bookkeeping emits no content write record.
- **Breaking:** `FileStorage::list` takes a bounded `FilePage` and returns
  `StoredFilePage` with a durable continuation token. Storage implementations
  must support continuation after earlier files have been deleted.
- **Breaking:** The initial migration adds `space_cleanup` and
  `space_cleanup_file`; recreate databases that applied its earlier schema.
  `WriteOperation::RemoveOrphanedFiles` labels orphan cleanup writes.
- **Breaking:** `m20261125_000001_create_space_tables` now names its
  multi-column unique indexes. Postgres databases migrated with an earlier
  version must be recreated.
- `lorebay-lib-migration::MIGRATION_LOCK` exposes the shared Postgres
  advisory key for product startup and entity generation.
- `Migrator::up_in_transaction` applies the library's pending schema and
  history inside a product-owned startup transaction without committing it.
  Products compose their migrations afterward and commit or roll back both
  groups together on SQLite and Postgres.
- Both entity sets are generated from Postgres and shared with SQLite.
  Multi-column unique indexes have fixed names. CI compares regenerated
  entities, checks INTEGER/TEXT application columns and enforces the library's
  `space` / `space_` table prefix. Generation uses an empty `DATABASE_URL`
  database or a disposable Postgres container; no existing-data upgrade is added.
- **Breaking:** The `entity-generation` feature selects Postgres only and
  removes the SQLite-only `open_entity_database` helper.

- The MCP layer serves a read-only request card for `create_request`,
  `get_request` and `revise_request`. The tools add `space`, with its `id`,
  `slug` and `name`, to their structured results. Products can supply the
  card's display name with `router_with_display_name`. The core crate adds
  `submit_person_request_with_space`, which pairs its result with
  `PersonRequestSpace`.

- **Breaking:** Agent practices 2, 3 and 12, which a product's skill restates,
  change. Practice 2 has the person delete an already created task only when
  they may, and an owner or an admin of the space delete it when the person
  may no longer delete it; until deleted, a viewer's agent cannot change or end
  it, so the task stays as it is.

- **Breaking:** `task.state_invalid` error messages name a next step that fits
  the state and caller: claim a `planned` task, reopen a `done` task for an
  own-party agent operation, report that a finished task cannot be canceled when
  canceling `done`, resume a `waiting` task when a `working` one is required,
  end a task with recorded work instead of returning it to `planned`, and create
  a new task for `failed`, `canceled`, or another party's `done` task.
  `TaskAccessError` adds `StateOperationInvalid` for operation- and
  caller-specific hints such as canceling `done` and another party's `done`
  claim; product adapters matching `TaskAccessError` variants must handle
  `StateOperationInvalid` alongside `StateInvalid`.

- MCP argument conversion reports each missing, wrongly typed, invalid or
  unknown argument by name in the `errors` entries of `validation.failed`.
  Missing arguments use `required`; other conversion errors use `invalid`.
  Details name the argument and its expected shape. Non-object arguments
  have one `body` entry.

- **Breaking:** The library's created migration is named
  `m20261125_000001_create_space_tables`. Databases recording
  `m20261118_000001_create_space_tables` must be recreated.

- **Breaking:** Requests support `revise_person_request` and MCP
  `revise_request`, keeping the key and only the latest revision.
  `revise_person_request` returns `RevisedPersonRequest`, containing the
  revised `PersonRequest` and `was_outdated` for its state before revision;
  MCP revision results also expose `was_outdated`. Reads and
  lists expose `revision`, `outdated`, submitting and last revising agents,
  and revision attribution; `outdated` replaces `changed_since_requested`.
  Approval takes the revision read; `PersonRequestRejection` also requires
  it. Stale decisions return `PersonRequestError::RevisionChanged`; outdated
  approval returns `PersonRequestError::Outdated`. Direct changes, deletion
  and rollback take a `VersionedKnowledgeTarget` and refuse stale versions
  with `KnowledgeError::VersionChanged`. The created migration adds request
  snapshots and revision attribution in place; databases must be recreated.
  `WriteOperation` gains `RevisePersonRequest`; `PersonRequest` gains
  `base_name`; `PersonRequestError` gains `InvalidRevision` and
  `KnowledgeInputError` gains `Version`.

- **Breaking:** Each task result write adds a numbered version with its
  agent, person and time. Result updates name the `result_version` they replace
  and return the written version; a mismatch is `task.result_changed`. Task
  reads include `result_version` and optionally paged result history. The
  created migration adds `space_task.result_version` and `space_task_result`
  in place; databases must be recreated. `read_task` takes a `TaskInclude` for
  the Scratchpad or result history; `read_task_results` reads the history
  alone; `TaskChanges` gains `result_version` and `TaskError` gains
  `ResultChanged`.

- **Breaking:** Checkpoints and files expose the writing or registering
  agent's copied `agent_name`. Tasks expose `state_changed_by`,
  `state_changed_agent_name` and `state_changed_at` for the current state,
  including creation and request-driven transitions. The created migration
  adds these columns in place; databases must be recreated.

- **Breaking:** Tasks have six states, `planned`, `working`, `waiting`, `done`,
  `failed` and `canceled`, with reasons and one holder. Claims, same-party
  takeovers and releases enforce exclusive writes; Requests may wait for a
  decision. Task fields use `state` and `state_reason`, MCP adds `claim_task`
  and `release_task`, and people plan or cancel tasks. Repeating the current
  state without a reason preserves its fields. A started task's first release
  records its planner for later cross-party claims. The created migration
  changes in place; databases must be recreated.

- The library's recording contract is named agent practices, with 13
  numbered practices. The practices and their backstops keep their content.

- **Breaking:** Knowledge changes awaiting a person's decision become
  requests throughout the library API and MCP, with `PersonRequest` code
  names, `action`, `requested_by`, `requester_agent_name`,
  `changed_since_requested` and history's `request_key`, `person_request.*`
  errors, `RQ-` keys and the rewritten `space_person_request` schema. The
  created migration changes in place; a database that applied it must be
  recreated.

- **Breaking:** Task notes become checkpoints throughout the core API and
  MCP tools, with `Checkpoint` code names, `add_checkpoint`,
  `checkpoint.not_found` errors and the rewritten `space_checkpoint` schema.
  The created migration changes in place; a database that applied it must
  be recreated.

- **Breaking:** Task uploads become files throughout the library API, MCP
  tools and task fields, with `AgentFile` code names, `agent_file.*` errors,
  `FL-` keys and the rewritten `space_agent_file` schema. The created
  migration changes in place; a database that applied it must be recreated.

- **Breaking:** A product sets `tenant_id` on `Caller`, and its space-roles
  implementation reads `MembershipPage.tenant_id`; the `space` column
  becomes `tenant_id`. The created migration changes in place, and tenant
  isolation checks keep their behavior.

Version 0.1.0, the first version, not yet tagged.

- MCP adds `list_knowledge`, `get_knowledge`, `create_proposal`,
  `list_proposals` and `get_proposal`, completing the 14-tool catalog.
  Every MCP request observes a body limit derived from
  `KNOWLEDGE_FIELDS_MAX_JSON_BYTES`, plus allowances for a target name and
  the JSON-RPC envelope, tool name and task ID, so proposals accept 1 MiB
  of content even when every byte is JSON-escaped.
- Core adds paginated Knowledge history and deleted-entry lists, old-version
  reads with `knowledge.version_not_found`, and direct rollback for owners
  and admins. The new result types are `KnowledgeVersion`, with an optional
  `proposal_key`, and `DeletedKnowledgeEntry`.
  Rollback records `WriteOperation::RollBackKnowledgeEntry`,
  appends a content version, restores deleted entries and keeps their names.
- Core adds Knowledge proposal submission, paginated status and keyword lists,
  reads, approval and rejection, with task titles on agent submissions.
  Decisions record the approver and source proposal in each new version;
  writes record their own operations. Errors include `proposal.not_found`,
  `proposal.decided` and `proposal.own_party`.
- Core adds direct Knowledge create, change and delete operations,
  latest-version reads and paginated prefix or keyword lists, with
  separate name and key inputs. Writes record their own operations;
  errors include `knowledge.not_found` and `knowledge.name_taken`.
  `KNOWLEDGE_FIELDS_MAX_JSON_BYTES` exports the maximal JSON string
  payload derived from the entry input limits for entry points.
- **Breaking:** `Space` gains `caller_person`, the name of the caller's
  person, on create, list, read and change results. `list_spaces` returns
  the same field, accepted as `person` by `list_tasks`.
- **Breaking:** core writes use the composable `run_write` entry without a
  caller argument. Each operation records its own caller, and `create_space`
  takes the caller instead of an independent owner scope.
- **Breaking:** `register_artifact` takes `&mut Write` and returns an
  `ArtifactRegistration`; call `issue_upload` only after commit. Completion
  uses `prepare_artifact_completion` before the write and `complete_artifact`
  inside it, then resolves `ArtifactCompletion::into_result` after commit.
  `remove_abandoned_artifacts` also takes `&mut Write`.
- **Breaking:** an oversize completion commits a final refusal and queues
  file deletion after commit. Its response remains `artifact.too_large`,
  including when deletion fails; later reports return `artifact.refused`
  and require a new registration. Refused files qualify for orphan cleanup.
  Abandoned-registration cleanup retains refused registrations until task
  deletion.
- **Breaking:** the initial artifact migration includes `refused_at` and
  forbids a registration from being both completed and refused. Rebuild
  databases made before this untagged first release.
- **Breaking:** `DatabaseTransactions::commit_write` receives an optional
  write record. A repeated successful completion commits without a record;
  a newly refused completion records `WriteOperation::RefuseArtifact`.
- **Breaking:** public core error enums, `WriteOperation`, `LibrarySettings`
  and `LibraryInterfaces` are non-exhaustive; construct settings and
  interfaces with their builders and handle future enum variants.
- **Breaking:** `UnixMillisError` in types is non-exhaustive; handle future
  variants.
- **Breaking:** `TaskError` and `ArtifactError` route space access failures
  only through `TaskAccessError`; their outer `Space` variants are removed.
- **Breaking:** `TaskFilters::cursor_version` is private to the core domain.
- **Breaking:** migration's `sqlite` feature selects only the driver. Enable
  `entity-generation` for `open_entity_database` and its development binary.
- **Breaking:** the agent rules a product's skill restates change. Rule 5
  states the recording order, with a finished-step note even for a one-step
  task. Rule 6 uploads each file the work produces for the person to take
  away, also an unpushed one inside a Git folder, and the upload matches the
  final file.
  Rule 9 records only new work after re-authorization, with no task for the
  unrecorded stretch.
- **Breaking:** the agent rules a product's skill restates change. When the
  person asks for more on the same work after the agent ended its task in
  the same session, rule 12 reopens that task instead of creating one, also
  while another task is `in progress`, which ends first. Rule 3 lets the agent
  set it back, and its search for a lost task ID includes a task the agent
  ended in this session. Rule 12's backstop says the choice is not checked.
- **Breaking:** the agent rules a product's skill restates change. Rule 6
  uploads no change to a repository's own content, a file tracked there or
  meant to be committed, even when it is unpushed or the person calls it the
  deliverable: commits and pull requests deliver it, the agent commits or
  pushes only as the person or the repository's rules ask, and until then
  the result names the repository, branch and changed files.
- **Breaking:** agent rule 5 defines a step as each thing the person asks
  for, a check included, and each further step the plan names. Each
  reopening starts with a plan, which replaces the reopening note, and a
  continued task's work gets a step's note. Rule 13 records the fix by rule
  5. Rule 6's backstop names a repository change as unchecked.
- **Breaking:** the agent rules a product's skill restates change. Rules 4
  and 11 no longer skip Knowledge. Rule 4 reaches entries by name or by
  keyword search, and reads the rest of an entry a result holds only part of
  before relying on it. Rule 11 proposes after the result is written and the
  person confirms, from an `ended` task without reopening it, then adds the
  proposal's reference to Deliverables. A change the person asks for by name
  counts as confirmed, a session with no task tells the person instead, and
  an entry not read in full gets no content change.
  Rule 8 never proposes repository content, and rule 5's order places the
  proposal after the result.
- **Breaking:** the agent rules a product's skill restates change. Rule 11
  looks for a `pending` or `rejected` proposal about the same thing before
  the agent says anything to the person about a proposal. For a `pending`
  match the agent tells the person it already awaits approval and offers
  nothing; for a `rejected` one it tells the person the reason, and the
  person decides whether to propose again.
- Core parses stored role names through `SpaceRole::try_from(&str)` with
  `SpaceRoleError` for invalid names.
- Entity generation uses separate installer build directories for the two
  migration groups, allowing both generators to start together.
- `lorebay-lib-types`: the secret type, `sha256_hex`, the cursor codec and
  the conversion from `SystemTime` to Unix milliseconds.
- `lorebay-lib-core`: the library state and its settings, the five
  interfaces a product implements, the function that runs one write, one
  function per operation on spaces, tasks, notes and artifacts, the two
  cleanup rounds, and the reads of the highest space number and of a space
  key. The `sqlite` and `postgres` features select the database driver.
- `lorebay-lib-migration`: the library's `Migrator`, with its own `sqlite`
  and `postgres` features.
- `lorebay-lib-mcp`: the router of the MCP tools, which forwards the same
  two features to core.
- **Breaking:** `lorebay_storage::ByteStream` yields `bytes::Bytes` with
  `StorageError` in place of `Vec<u8>` with `anyhow::Error`.
- **Breaking:** `BlobStore` is reshaped: `get` and `put` give way to
  `create`, which refuses a taken location with `AlreadyExists` or
  `Conflict`; the multipart calls `create_multipart`, `put_part`, `complete`
  and `abort`; and `read`, which takes a byte limit and refuses a larger
  object with `TooLarge`. `delete` also aborts a multipart write left at its
  location. Every call fails with `StorageError` in place of
  `anyhow::Error`. `BlobPage` lists `BlobObject`s, each with its location
  and modification time. Implement the new calls in a Host's blob store.
- **Breaking:** `lorebay_storage::Config` gains `s3`, the `storage.s3.*`
  keys; build it with `Config::default()` or its builder.
- `lorebay-storage` adds `S3BlobStore`, a blob store in an S3-compatible
  bucket that writes every location once, and `write`, which streams bytes
  into a blob store as one object or a multipart write and aborts the
  multipart write on failure or when dropped.
- The renderer sidecar offers the `archive` kind: a `listing` that counts an
  archive's entries and lists up to 5,000, read by libarchive's `bsdtar`
  without unpacking them; a zip with an encrypted entry, or an archive with
  encrypted headers, answers `password_protected`.
  `lorebay_renderer::SIDECAR_KINDS` lists the kinds the sidecar image offers,
  for `RendererClient::new`; the sidecar refuses a kind or rendition outside
  them with `validation.failed`. The image's runtime is Debian trixie slim.
- The renderer sidecar offers the `media` kind: a video's poster `still`
  as JPEG, or PNG when the frame has transparency, a `sprite` sheet of up
  to 200 frames that each fit inside 160 × 90, and `playable` MP4 or M4A
  for video and audio whose own bytes don't play in every browser, by
  FFmpeg. Each media rendition's facts carry `duration_ms` and
  `plays_from_source`, and a sprite's `frame_interval_ms`. PDF stills stay
  PNG.
- `lorebay-notifications` and `lorebay-audit` write no row under a deleted
  tenant, account, space, record or file, and an email intent under one
  settles as skipped with reason `no_access`.
  `lorebay_notifications::purge_functions` purges a deleted scope's Inbox
  updates and email intents, holding their codes 90 days, and every row of a
  deleted account. A deletion's own audit entry is written in the deleting
  write, and a `file.version_deleted` event is audited only when its metadata
  sets `lorebay_core::OWNER_AUTHORIZED` (`owner_authorized`) to `true`.
- **Breaking:** `lorebay-notifications`' tables gain `record_id`,
  `outermost_id` and the batching window's `account_id`; recreate existing
  databases. `lorebay-notifications` and `lorebay-audit` need Storage's
  migrations, and a Host passes `AuditConsumer` to `EventLog::new` with every
  deletion kind in its `kinds`, so a deletion's own write records its entry.
- **Breaking:** `lorebay_audit::AuditGate::records` takes the connection to
  read through, a `sea_orm::DatabaseExecutor`: the deleting write's
  transaction, or the pool in the log consumer's read. A Host's gate
  implements it against that connection and reads its rows only through it.
- `lorebay-core` keeps a moment's names with `keep_moment_facts`, called in
  its write before the event's append, and answers them by event ID with
  `moment_facts` to a `FactsReader`: one of the moment's recipients, or an
  audit reader of its tenant. `hold_moment_facts` holds them until a given
  time. Event retention releases them once the event is gone and no hold
  keeps them; each `lorebay-audit` entry holds them until it expires.
- **Breaking:** Core's events migration creates `moment_fact`; recreate
  existing databases. `lorebay_notifications::RecipientDirectory` requires
  `moment_facts`, which the delivery worker and the digest read for each
  event-sourced send, retrying while the read fails.
  `lorebay_notifications::with_moment_facts` fills the names current reads
  no longer answer from kept ones.
- The renderer sidecar offers the `page` kind: a web page's `still`,
  taken by headless Chromium at 1,280 × 800 with no network and kept as
  PNG, and its `scriptless` copy. The copy is parsed with scripting
  disabled and loses its `script`, `link`, `base` and `http-equiv`
  `meta` elements, comments, `noscript` wrappers, `srcdoc`, `target`,
  `ping`, animations that set a link's target and escape characters. A
  style or other raw-text element whose text could read as markup is
  emptied, so a style that quotes a tag in a CSS string loses that text.
  The copy is parsed again, with scripting off and on, and the job fails
  if either parse finds any of them. Event handlers and `javascript:` URLs
  stay, so a Host shows the copy only with scripting off and as
  `text/html; charset=utf-8`.
- `lorebay-notifications` rebuilds the Inbox: `start_rebuild` adds a
  consumer instance that writes the next generation from the oldest retained
  event, with delivery intents only for events past the active instance's
  position, and `switch_generation` makes it active once it has caught up,
  keeping update IDs, codes and read state, and resyncs every live stream
  once it commits. A replayed email change needs no previous address. The
  switch fences the old instance at its next commit and refuses while either
  instance has unapplied parked events; `NotificationRetentionJob` then
  deletes the retired generation and its position. `notification_instances`
  lists the instances a process runs, each built with
  `NotificationConsumer::for_instance`. Odd generations run as the job
  `events.notifications` under `NOTIFICATIONS_LEASE`, and even ones as
  `events.notifications_rebuild` under `NOTIFICATIONS_REBUILD_LEASE`
  (key 10). `lorebay-core`'s `applied_position` and `partial_position` read
  a log consumer's position and the event it has partly applied,
  `retire_position` and `remove_position` retire and remove it,
  `unapplied_parks` counts its unapplied parked events, and
  `LogHandler::job_key` fixes the key its `LogConsumerJob` runs under. An
  idle `LogConsumerJob` run returns once its position is taken, retired or
  removed, freeing its lease.
- **Breaking:** `NOTIFICATIONS_GENERATION` is removed, and the notifications
  migration creates `notification_generation`; recreate existing databases.
- `lorebay_notifications::core_types()` adds `spaces.added`,
  `spaces.removed`, `tasks.failed`, `tasks.canceled`,
  `knowledge.out_of_date`, `agents.new_sign_in`, `agents.disconnected` and
  `tokens.stopped`. `TypeHandler::recipients` narrows a type to some of an
  event's recipients, and `TypeHandler::agent` names the agent an update is
  about. `RenderContext::names` also names tokens.
- **Breaking:** `lorebay_notifications::RecipientDirectory` requires
  `namespace_slugs`, which the delivery worker reads once per batch,
  retrying while the read fails, and `RenderContext` gains `slugs`, each
  namespace's slug for its web address.
- `lorebay_notifications::core_types()` adds `requests.waiting` and
  `requests.reminder`: the email of a Question, an Approval or a Blocking
  request waiting on a person, and its one reminder, outside the agent's
  hour. Request emails state what Core's read at send gives in
  `NotificationFacts::request`; the batched summary and the digest link to
  Waiting on you at `/inbox?namespace=<slug>`.
- **Breaking:** `lorebay_notifications::RecipientDirectory` requires
  `identical_questions`, which the consumer reads before its write when a
  batch asks a question of someone whose Waiting on you email is on while an
  earlier one may still wait on them; a failed read fails the batch's read,
  so Core retries it.
  `NotificationFacts` and `RenderContext` gain `request`, and `EmailPace`
  gains `Reminder`, which the registry accepts only for a Waiting on you
  type with `EmailRule::ByCategory`. A read for a `requests.waiting` or
  `requests.reminder` email that answers `Ready` without `request` retries.
- The renderer sidecar offers the `office` kind, by LibreOffice: a document's
  or deck's `still` and `pages`, `text` for documents, decks and spreadsheets,
  and `extract`, which answers `application/json` with the text, its hidden
  runs and where each page, slide or sheet starts, for sources up to
  100,000,000 bytes. An `extract` takes no hidden runs; a request that sends
  them answers `validation.failed`. An encrypted OOXML or ODF file answers
  `password_protected`. A document's or deck's `text` gives numbered lines of
  spans, marking the hidden runs the request sends, cut at 5,000 lines or
  1,000,000 bytes; a spreadsheet's gives each sheet's first 200 rows with
  those runs cut out of the cells, with facts `sheets` and the first sheet's
  `rows` and `columns`. A `text` whose text no longer hashes to the request's
  `text_sha256` answers `render.unrenderable` with reason `text_changed`, so
  the Host extracts again. A file whose text changes at every conversion, such
  as one with a cell computed from a cell that reads the clock, answers
  `text_changed` again after a fresh extract, so a Host retries at most once.
  A `text` or `extract` shows a date or time field that updates itself as
  `[date]` or `[time]`, and a cell whose formula calls `NOW()` or `TODAY()` as
  its formula, such as `=NOW()`, so those fields and cells read alike at every
  conversion. The image ships Noto CJK and color emoji fonts, so page and
  document stills draw Chinese, Japanese, Korean and emoji text.
- **Breaking:** `RenderRequest` gains `text_sha256`, the `text_sha256` of the
  extract a request's hidden runs came from, as 64 lowercase hex digits. A
  request with hidden runs and no hash, or with a hash in any other form,
  answers `validation.failed`. Add `text_sha256: None` to struct literals, or
  build `RenderRequest` with its builder.
- **Breaking:** `Facts` gains `slide_hashes`, each slide's 64-bit difference
  hash as 16 lowercase hex digits on the `pages` facts of a deck of up to 500
  slides; compare hashes by Hamming distance, since renders at different sizes
  differ by a few bits. Add `slide_hashes: None` to struct literals, or build
  `Facts` with its builder.
- `Extract`, `ExtractedRun` and `HiddenKind` describe an extract's answer; a
  hidden run's kind includes `hidden_style`, text the document itself marks
  hidden, that of hidden slides, sheets, rows and columns included. A hidden
  slide, which `pages` leaves out, has no place. `Extract.text_sha256` is the
  SHA-256 of the whole text as 64 lowercase hex digits. `Extract.places` is
  null for a document whose pages LibreOffice can't lay out within 40 seconds
  of the job's start; decks and spreadsheets always have places.
  `HiddenRun::overlaps` tells whether a run shares a byte with a range.
  `RendererClient::render` streams an extract's JSON and resolves its facts
  empty.
- **Breaking:** `Space.slug` replaces `key`; `NewSpace::new` and
  `SpaceChanges::new` take an optional slug; `SpaceError::SlugTaken` and
  `SpaceInputError::{InvalidSlug, SlugRequired}` are new; `SpaceReference`
  has no number; `PersonRequestSpace.slug` replaces `key`.
  `Membership.joined_at` replaces `space_number`, and `MembershipPage.after`,
  a `MembershipPosition`, replaces `after_number`; a `SpaceRoles` host pages
  by join time, then space ID. `OSS_TABLES` lists `space_slug`.
- **Breaking:** `add_space_member` returns `MemberAddition`, and
  `SpaceMemberError::AlreadyExists` is gone. Adding, changing and removing a
  space member run through the write entry and record `AddMember`,
  `ChangeMember` and `RemoveMember`, each naming the member's person.
- `read_namespace` resolves a current or retained tenant slug to the caller's
  own namespace.
- `PageQuery::cursor` returns the sent cursor, and `invalid_limit` and
  `invalid_cursor` build its refusals.
- **Breaking:** A Host Web API route under `/v1/namespaces` overlaps the OSS
  routes and is refused at startup; `/v1/users` is no longer an OSS route.
- `CallerPolicy` and its default `AllowAll`, set with
  `ServerBuilder::caller_policy`, answer every Core read and write that has a
  caller, before Core locks a row. A refusal reaches the caller as
  `CallerError::Refused`, with the policy's code and sentence: 403 for a rule,
  402 for a limit.
- **Breaking:** `Entitlements::allow` takes the write's transaction and a
  `WriteAsk`, is asked after the caller policy and only for the operations
  `EntitlementsCapabilities::operations` lists, and refuses with a `Refusal`.
  `limits` and `Limit` are removed.
- **Breaking:** `Entitlements` gains the storage calls `check_store`,
  `settle_store` and `free_bytes`. Core calls none of them; `Unlimited` and
  `AllowAll` allow every store and record nothing.
- `LibraryInterfaces` takes `caller_policy` and `entitlements`, each
  defaulting to `AllowAll`.
- **Breaking:** `WriteOperation::StartTask` records a task's start;
  `CreateTask` records a planned task.
- `lorebay-core` adds `read_task_by_id`, `read_person_request_by_id`,
  `revise_person_request_by_id` and `read_knowledge_entry_by_id`. Each finds
  an item by its ID alone in the caller's tenant and refuses what its
  space-scoped call refuses; an item in no space the caller can reach is the
  item's not found. Every Core call that takes a space slug takes the space's
  ID too.
- **Breaking:** `CallContext.space` and `WriteAsk.space` hold the space as
  the call names it, its slug or its ID, so a caller policy or Entitlements
  rule keyed on slugs also sees IDs; both are `None` on a call by item ID.
- **Breaking:** `Space`, `KnowledgeEntry`, `PersonRequestListItem`,
  `PersonRequestEntry`, `PersonRequestSpace`, `AgentFile` and
  `AgentFileRegistered` gain `id`, and `KnowledgeListItem` gains an optional
  `id`, none on a folder row.
- **Breaking:** `add_person` restores a removed person under the username it
  is given, where it answered `PersonError::IdTaken` for a username other
  than the stored one; another name still answers `IdTaken`. Users-file
  synchronization brings a removed person back under their account's
  current username, keeping their person ID and name.
- **Breaking:** `lorebay_core::get_agent_file_download` replaces
  `get_agent_file_download_url`. It takes the file's ID alone and returns its
  authenticated content address; a file in no space the caller can read is not
  found. `AgentFileStore` adds `space_id`, which no answer shows, and
  `PersonRequest` adds `from_task_id`.
- **Breaking:** Agent practices 1, 5 and 6, which a product's skill restates,
  change. Practice 1 passes the space's ID to the tools. Practice 5 no longer
  lists upload and download addresses as secrets, since they carry no
  credential. Practice 6 uploads with `upload_file`.
- `lorebay-core` adds `authorize_repeat`, `read_checkpoint`,
  `read_started_agent_file` with `StartedAgentFile`, `decode_task_id` and
  `encode_task_id`, makes `LibraryState::run_server_read` public, and splits
  `report_agent_file` into `prepare_agent_file_report`, which answers a
  `PreparedReport`, and `complete_agent_file`.
- **Breaking:** `CheckpointAdded` gains `id`, which no answer shows.
- `lorebay-http` adds `IdempotencyKey::parse_any`, for a key that may be any
  UUID, `IdempotencyCaller::agent`, for an agent known by its person and its
  name, and `find_outcome`, which looks a key up without claiming it.
- **Breaking:** Agent practice 9, which a product's skill restates, changes.
  Each write gets a new `idempotency_key`, and a write with no answer or a
  server error is repeated once with it before the server counts as
  unreachable, or again after `idempotency.in_progress`.
- The moon projects under `libs/` and `tests/e2e` name other Lorebay
  projects by package or crate name and reach their files through project
  inputs, so a Host's moon workspace can list them from a vendored copy. The
  Host's `.moon/tasks/` gives the inherited tasks the `{ project: "^" }`
  input. The entity, crate-layer and request-card checks and the journeys,
  which build `lorebayd`, the CLI and `@lorebay/app`, move to the root
  project, which a Host doesn't list.
- **Breaking:** `lorebay-auth`'s `consent_request_routes()` no longer serves
  `GET /namespaces/{namespace}/links/{token}`; Hosts mount the new
  `link_routes()` for it. `lorebay-problem` adds `retry_at` to `Problem` and
  `ProblemDocument`, and every auth refusal, `sign_in.locked`,
  `agent_sign_in.too_many_connects` and `tenant.slug_taken` included, renders
  through `apply_problems`.
  `Problem` now exceeds Clippy's `result_large_err` threshold, so functions
  returning `Result<_, Problem>` may need an `allow` or `expect`.
  `lorebay-http` adds `without_exit_codes` and `omit_exit_codes`, and
  `apply_problems` honors an `ExitCodes` response extension over its setting.

## 0.1.4

### Changed

- The CLI's human output prints times as RFC 3339 in UTC, and `task show`
  prints one row per file with its key, name, size, summary, agent name and
  times. Scripts parsing human output see new time and file formats;
  `--output json` is unchanged. `checkpoint delete` accepts the printed
  time as well as Unix milliseconds.
- CLI usage errors and command-group help span lines, as `--help` does.
  Server-supplied text still has control characters escaped; exit codes
  and JSON failures are unchanged.
- The Web API request submit routes refuse `null` for `target_name` and
  `target_key`, which were previously accepted as absent. MCP already
  refused these values.

### Fixed

- New `uploads/` and `agent_files/` directories are private and writable
  by the server user under any umask, with mode `0700`. Existing
  directories keep their modes; stored file content remains `0600`.
- Request body errors name the missing, wrongly typed, invalid or unknown
  field in `request.invalid_body`, including on the request submit routes.
  MCP reports every offending argument; the Web API reports the first
  field deserialization identifies. Non-object or unparseable bodies keep
  one `body` entry; messages do not repeat submitted values.
- Compose checks nginx's configuration and HTTPS readiness through to
  `lorebayd`, so `up --wait` waits for both services and `ps` reports both
  health states.
- Compose's nginx access log omits its health check's loopback
  `GET /readyz` requests; other requests are logged as before. Native
  installations' logging is unchanged.

## 0.1.3

### Breaking

- **Data directories:** directories written by `v0.1.0` through `v0.1.2`
  are refused at startup without changes. Delete the old data directory
  and restart with an empty one; the users file recreates the accounts.
  Old data is not migrated. `v0.1.3` is the first release whose data is kept.
- **Task lifecycle:** six states replace `in progress` and `ended`:
  `planned`, `working`, `waiting`, `done`, `failed` and `canceled`, with
  reasons and one holder. Only the holder writes; agents claim planned
  tasks, take over within their party and release tasks before work is
  recorded. Requests can wait for a decision and resume their task.
  MCP adds `claim_task` and `release_task`; task fields and filters use
  `state`. The CLI replaces `task close` with `task plan` and `task cancel`
  (with required `--reason`), and replaces `task list --status` with
  `--state`. Passing `--status` to `task list` is a usage error (exit 2).
  It adds `--claimable`; `--own-open` lists `working` and `waiting` tasks.
- **Results:** each write keeps a numbered result version with its agent,
  person and time. Updates name the `result_version` they replace; stale
  writes are refused with `task.result_changed`. The CLI adds `task results`
  to read the history; MCP and the Web API expose versions and history.
- **Requests and Knowledge:** requests can be revised while pending,
  keeping their key and latest revision. `outdated` replaces
  `changed_since_requested`; outdated requests cannot be approved.
  Decisions name the revision read, and direct Knowledge changes, deletion
  and rollback name the version replaced. Stale writes are refused.
  MCP adds `revise_request`; the CLI adds `request revise`, `--revision`
  for decisions and `--version` for direct Knowledge writes.
- **Skill:** agent practices cover planning, claims, takeover, waiting,
  ending and reopening, result versions and request revisions. Install
  the skill and CLI at the server's release.

### Added

- Checkpoints and files show the writing or registering agent's copied
  name. Tasks show the person, agent and time of the current state change;
  requests show their submitting and last revising agents.
- A reusable `tests/e2e` suite drives team journeys through the compiled
  CLI, web pages and MCP. Its nine journeys reach M8's team workflows,
  including refused operations; contract details stay in integration
  scenarios. A functional MCP scenario checks `claimable` task filtering.
- A new `tests/deploy` suite qualifies release files and native and Docker
  installations, running the same journeys after each install.
- The CLI's `request list` shows `Outdated`, and an outdated approval
  refusal names the steps to reconcile, revise and approve the request.
  Revision results expose `was_outdated` through MCP, the Web API and the
  CLI, reporting the request's state before revision.
- A `tests/skill` suite runs 13 M8 and earlier scenarios in real agent
  harnesses. It records skill-loading evidence and sanitized transcripts,
  checks end state and tool lists, preserves explicit rerun results, and
  requires the person's verdict.
- Testing rules keep deterministic milestone acceptance checks automated
  and require a full deployment-suite pass before deployment changes land.

## 0.1.2

### Added

- Native deployment on x86_64 Debian 12 and Ubuntu 24.04 with systemd and
  nginx, plus Docker Compose deployment with a non-root `lorebayd` image.
- Shared nginx HTTPS policy, per-caller rate limits, streamed uploads and
  downloads, and validated certificate replacement for both methods.
- `lorebayd readiness`, an HTTP probe used by the image's health check.
- Native x86_64 and aarch64 image smokes in pull request and release CI.
  Releases push both smoked images by digest before tagging their combined
  manifest, and attest the manifest, archives and deployment bundle.

### Fixed

- New data directories and SQLite database files are private to the server
  user, with modes `0700` and `0600` respectively.

## 0.1.1

The vocabulary release: task uploads are files, task entries are
checkpoints, Knowledge changes awaiting a decision are requests, people
in a space are space members, credentials are sign-ins, data belongs to a
tenant, and the skill states agent practices.

### Breaking

- **Clean break:** no old name keeps working. Old tools, commands,
  routes, fields, error codes, configuration keys, environment variables
  and key prefixes have no aliases. A data directory written by `v0.1.0`
  or earlier is refused at startup: delete it and start with an empty one;
  the users file recreates the accounts. No data is converted or moved.
- **MCP tools and fields:** `create_artifact`, `complete_artifact` and
  `get_artifact_url` become `create_file`, `complete_file` and
  `get_file_url`; `get_task` returns `files` instead of `artifacts`.
  `add_note` becomes `add_checkpoint`. `create_proposal`, `list_proposals`
  and `get_proposal` become `create_request`, `list_requests` and
  `get_request`. Requests use `action` instead of `kind`, `requested_by`
  instead of `proposed_by`, `requester_agent_name` instead of
  `proposer_agent_name`, and `changed_since_requested` instead of
  `changed_since_proposed`.
- **CLI commands and output:** `artifact`, `note`, `proposal` and
  `participant` become `file`, `checkpoint`, `request` and `member`.
  Task output says Files, the Scratchpad holds checkpoints, and credentials
  are sign-ins.
- **Web API routes, fields and error codes:** `/artifacts`, `/notes`,
  `/proposals` and `/participants` become `/files`, `/checkpoints`,
  `/requests` and `/members` under their existing space or task paths.
  `/api/v1/login-session` and its refresh route become `/api/v1/sign-in`
  and `/api/v1/sign-in/refresh`. Task and request fields follow MCP's
  names; Knowledge history uses `request_key` instead of `proposal_key`.
  `artifact.*`, `note.not_found`, `proposal.*` and `participant.*` become
  `agent_file.*`, `checkpoint.not_found`, `person_request.*` and
  `space_member.*`. Transport `file.*` and `request.*` errors keep their
  names.
- **Configuration and environment:** `artifact_cleanup_interval_seconds`
  and `abandoned_artifact_lifetime_seconds` become
  `file_cleanup_interval_seconds` and `abandoned_file_lifetime_seconds`;
  `LOREBAYD__ARTIFACT_CLEANUP_INTERVAL_SECONDS` and
  `LOREBAYD__ABANDONED_ARTIFACT_LIFETIME_SECONDS` become
  `LOREBAYD__FILE_CLEANUP_INTERVAL_SECONDS` and
  `LOREBAYD__ABANDONED_FILE_LIFETIME_SECONDS`.
- **Keys and stored content:** `FL-` and `RQ-` replace `AR-` and `PP-`, in
  keys and references. Uploaded content lives in
  `<data_directory>/agent_files/` instead of `artifacts/`.
- **Skill:** the contract is agent practices, with practices 1 through 13;
  its description opens "How to record your work for the person in
  Lorebay". Tool names, fields, commands, keys and references follow the
  renames above. Install the skill and CLI at the server's release.
- **Library public API and schema:** `AgentFile`, `Checkpoint` and
  `PersonRequest` replace the upload, task-entry and Knowledge-change
  types and their operations; fields and error codes follow the names
  above. Products set `Caller.tenant_id`, and space-role implementations
  read `MembershipPage.tenant_id`, instead of `owner_id`. The library's
  created migration is rewritten with `space_agent_file`,
  `space_checkpoint`, `space_person_request` and `space.tenant_id`; a
  product that applied it must recreate its database. Lorebay's created
  migration uses `member`, `agent_sign_in` and `person_sign_in`. The four
  library crates keep version `0.1.0`; this release has no `lib-v` tag.

### Fixed

- Upgrade `url` to 2.5.9 for
  [RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592.html),
  with its required `form_urlencoded` 1.2.3 dependency.

## 0.1.0

The first release of Lorebay: `lorebayd` for Linux on x86_64 and aarch64,
the `lorebay` CLI, and the skill for Claude Code and Codex. A data
directory made by a build before this release is refused at startup.
