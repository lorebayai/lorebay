use std::collections::BTreeMap;
use std::fmt::{Debug, Formatter, Result as FmtResult};

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, FromRequest, Request, State};
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use lorebay_core::{
    AccountCall, ActorChannel, Caller, CallerError, KnowledgeProposalVendor, LinkKind, OrgRole,
    PersonDeparturePreview, Preview, SpaceAccessError, TenantKind, WriteAsk, WriteOperation,
    WriteSubject, live_space_names_in, preview_person_departure, short_link_address,
    tenant_content_counts_in, tenants_by_id,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    HttpLimits, IdempotencyCaller, IdempotencyKey, KeyedWrite, ProblemResponse, RouteCall,
    SERVER_FEATURE_UNSUPPORTED, WriteOutcome, WriteResult, check_idempotency_headers, malformed,
    payload_too_large, record_server_error, server_internal, server_timeout,
};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_problem::{PreviewItem, PreviewWords, Problem, ProblemDocument, ProblemMembers};
use lorebay_types::unix_millis;
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::PersonAccount;
use crate::domain::access::AccessError;
use crate::domain::account_deletion::{
    AccountDeletionCheckError, AccountDeletionError, DeleteAccountChecked,
    check_account_goal_departures_read, delete_account_checked, give_deletion_hand_off,
    refuse_inactive_account,
};
use crate::domain::named_agents::build_keyed_write;
use crate::domain::people_admin::{merge_sponsored_agents, named_agent_work, named_requests};
use crate::oauth::no_store_headers;
use crate::problem::{
    ACCOUNT_CONFIRM_MISMATCH, AuthProblem, PERSON_USERS_FILE, field_not_accepted_message,
    field_problem, idempotency_problem, internal_problem, read_json, string_field_message,
};
use crate::repository::account::AccountRepository;
use crate::repository::account_person::{AccountPersonRepository, AccountPersonRow};
use crate::repository::agent::AgentRepository;
use crate::repository::agent_sign_in::{AgentSignInRepository, SignInKind};
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::{AuthState, PeopleSource, messages};

const DELETE_ACCOUNT_ROUTE: &str = "/v1/me/account";

/// Body for `DELETE /v1/me/account`. Omit `confirm` (or send an empty body) to preview.
#[derive(Clone, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeleteAccountRequest {
    /// Account email address, or Personal username when the store keeps no address.
    #[builder(default = None)]
    #[schema(nullable = false)]
    confirm: Option<String>,
}

impl Debug for DeleteAccountRequest {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.debug_struct("DeleteAccountRequest")
            .field("confirm", &self.confirm.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// Answer for a confirmed `DELETE /v1/me/account`.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountDeletionStarted {
    deletion_started_at: String,
}

/// Answer for a CLI `DELETE /v1/me/account` hand-off.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeletionHandOff {
    short_link: String,
}

#[utoipa::path(
    delete, path = "/v1/me/account", operation_id = "delete_account",
    params(
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7 required when confirming deletion"),
    ),
    request_body(content = Option<DeleteAccountRequest>, description = "Omit body or `confirm` to preview without changing anything"),
    responses(
        (status = 200, body = WriteResult<AccountDeletionStarted>, headers(("Cache-Control" = String, description = "private, no-store"))),
        (status = 202, description = "From a CLI sign-in: the step-up page's link; nothing is deleted", body = WriteResult<DeletionHandOff>, headers(("Cache-Control" = String, description = "private, no-store"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; session.ended; caller.account_deleted; caller.account_stopped", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Host Entitlements refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; session.fresh_sign_in_required; session.second_step_required; Host caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "server.configured_admin; person.users_file; goal.owner_required", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed with preview (including each org agent's vendor alongside harness); account.confirm_mismatch; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json", headers(("Cache-Control" = String, description = "private, no-store"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported (including when the step-up page is not served for a CLI sign-in)", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
)]
pub(crate) async fn delete(
    State(state): State<AuthState>,
    caller: Result<PersonAccount, AuthProblem>,
    headers: HeaderMap,
    request: Request,
) -> Result<Response, AuthProblem> {
    let caller = caller?;
    if caller.cli_tenant_id.is_some() {
        return cli_delete_hand_off(&state, caller.account_id, caller.session_id).await;
    }
    let confirm = read_confirm(request, &state).await?;
    let kept = state.library.settings().core.write_replay;
    let Some(confirm) = confirm else {
        check_idempotency_headers(&headers, kept)?;
        return preview_response(&state, caller.account_id).await;
    };
    let (Some(key), _) = check_idempotency_headers(&headers, kept)? else {
        return Err(field_problem(
            "Idempotency-Key",
            "required",
            message!(messages, "auth-validation-failed-idempotency-key-header"),
        )
        .into());
    };
    let write = delete_keyed_write(&state, caller.account_id, &confirm, key)?;
    let input = DeleteAccountChecked::builder()
        .account_id(caller.account_id)
        .session_id(caller.session_id)
        .confirm(confirm)
        .write(write)
        .build();
    let started_at = delete_account_checked(&state, input)
        .await
        .map_err(deletion_problem)?;
    let body = AccountDeletionStarted::builder()
        .deletion_started_at(started_at.to_rfc3339())
        .build();
    Ok((no_store_headers(), Json(WriteResult::done(body))).into_response())
}

async fn cli_delete_hand_off(
    state: &AuthState,
    account_id: Uuid,
    session_id: Uuid,
) -> Result<Response, AuthProblem> {
    let settings = state.library.settings();
    if !settings.decision_pages.step_up {
        return Err(Problem::builder()
            .code(SERVER_FEATURE_UNSUPPORTED)
            .detail(message!(
                messages,
                "account-delete-step-up-page-unsupported"
            ))
            .build()
            .into());
    }
    let token = give_deletion_hand_off(state, account_id, session_id)
        .await
        .map_err(deletion_problem)?;
    let short_link = short_link_address(&settings.web_base, LinkKind::StepUpHandOff, &token);
    let body: WriteResult<DeletionHandOff> = WriteResult::builder()
        .outcome(WriteOutcome::Waiting)
        .result(DeletionHandOff::builder().short_link(short_link).build())
        .build();
    Ok((StatusCode::ACCEPTED, no_store_headers(), Json(body)).into_response())
}

async fn read_confirm(
    mut request: Request,
    state: &AuthState,
) -> Result<Option<String>, AuthProblem> {
    let headers = request.headers().clone();
    let limits = HttpLimits::of(request.extensions());
    DefaultBodyLimit::max(limits.body_limit).apply(&mut request);
    let bytes = Bytes::from_request(request, state).await.map_err(|error| {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            AuthProblem::from(ProblemResponse::from(payload_too_large(limits.body_limit)))
        } else {
            AuthProblem::from(malformed())
        }
    })?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let mut request = Request::new(Body::from(bytes));
    *request.headers_mut() = headers;
    request.extensions_mut().insert(limits);
    let body: Value = read_json(request, state).await?;
    let Value::Object(mut fields) = body else {
        return Err(field_problem(
            "confirm",
            "invalid",
            message!(messages, "auth-validation-failed-json-object"),
        )
        .into());
    };
    let confirm = match fields.remove("confirm") {
        None => None,
        Some(Value::String(value)) => Some(value),
        Some(_) => return Err(field_problem("confirm", "invalid", string_field_message()).into()),
    };
    if let Some(extra) = fields.keys().next() {
        return Err(field_problem(extra, "invalid", field_not_accepted_message(extra)).into());
    }
    Ok(confirm)
}

fn delete_keyed_write(
    state: &AuthState,
    account_id: Uuid,
    confirm: &str,
    key: IdempotencyKey,
) -> Result<KeyedWrite, AuthProblem> {
    let payload = json!({ "confirm": confirm });
    build_keyed_write(
        IdempotencyCaller::Account(account_id),
        &payload,
        key,
        RouteCall::builder()
            .method("DELETE")
            .route(DELETE_ACCOUNT_ROUTE)
            .object_ids([account_id])
            .build(),
        state.clock.now(),
    )
    .map_err(|error| internal_problem(error.as_ref(), "account deletion claim").into())
}

async fn preview_response(state: &AuthState, account_id: Uuid) -> Result<Response, AuthProblem> {
    let preview = state
        .library
        .run_server_read::<Result<Vec<PreviewItem>, AuthProblem>, _>(async |handle| {
            let tx = handle.transaction();
            Ok(build_preview(state, tx, account_id).await)
        })
        .await
        .map_err(|error: anyhow::Error| {
            internal_problem(error.as_ref(), "account deletion preview")
        })??;
    let mut problem = field_problem(
        "confirm",
        "required",
        message!(messages, "auth-validation-failed-delete-account-confirm"),
    );
    problem.preview = Some(preview);
    Ok((
        [(CACHE_CONTROL, HeaderValue::from_static("private, no-store"))],
        ProblemResponse::from(problem),
    )
        .into_response())
}

async fn build_preview(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<Vec<PreviewItem>, AuthProblem> {
    let call = AccountCall {
        account_id,
        operation: WriteOperation::DeleteAccount.into(),
        channel: ActorChannel::Web,
    };
    state
        .library
        .allow_account_call(tx, &call)
        .await
        .map_err(|error| internal_problem(error.as_ref(), "account deletion policy"))?
        .map_err(AuthProblem::from)?;
    let Some(account) = AccountRepository::builder()
        .connection(tx)
        .build()
        .by_id(account_id)
        .await
        .map_err(|error| internal_problem(&error, "account lookup"))?
    else {
        return Err(account_access_problem(AccessError::AccountDeleted));
    };
    refuse_inactive_account(tx, account_id)
        .await
        .map_err(account_access_problem)?;
    let ask = WriteAsk {
        operation: WriteOperation::DeleteAccount,
        caller: None,
        space_id: None,
        subject: Some(WriteSubject::Account(account_id)),
    };
    let server = state
        .library
        .preview_entitlements(tx, &ask)
        .await
        .map_err(|error| internal_problem(error.as_ref(), "account deletion entitlements"))?;
    let mut items = vec![personal_preview(state, tx, account.namespace_tenant_id).await?];
    let (orgs, live_orgs) =
        org_previews(state, tx, account_id, account.namespace_tenant_id).await?;
    items.extend(orgs);
    append_host_preview(state, tx, &live_orgs, server, &mut items).await?;
    Ok(items)
}

async fn append_host_preview(
    state: &AuthState,
    tx: &DatabaseTransaction,
    live_orgs: &[(Uuid, Uuid)],
    server: Preview,
    items: &mut Vec<PreviewItem>,
) -> Result<(), AuthProblem> {
    for line in server.lines {
        items.push(PreviewItem::Worded {
            record: BTreeMap::from([("kind".to_owned(), json!("host_line"))]),
            words: BTreeMap::from([("line", PreviewWords::Line(line))]),
        });
    }
    if let Some(refusal) = server.refusal {
        items.push(refusal.account_deletion_preview_item());
    } else if state.people_source == PeopleSource::UsersFile {
        items.push(blocker_preview_item(
            PERSON_USERS_FILE.code,
            message!(messages, "person-users-file-self"),
        ));
    } else if let Err(error) = check_account_goal_departures_read(state, tx, live_orgs).await {
        match error {
            AccountDeletionError::Access(SpaceAccessError::GoalOwnerRequired) => {
                if let Some(problem) = SpaceAccessError::GoalOwnerRequired.problem() {
                    items.push(blocker_preview_item(problem.code.code, problem.detail));
                }
            }
            other => return Err(internal_problem(&other, "account deletion goal preview").into()),
        }
    }
    Ok(())
}

fn blocker_preview_item(code: &str, sentence: lorebay_messages::Message) -> PreviewItem {
    PreviewItem::Worded {
        record: BTreeMap::from([
            ("kind".to_owned(), json!("host_refusal")),
            ("code".to_owned(), json!(code)),
        ]),
        words: BTreeMap::from([("sentence", PreviewWords::Line(sentence))]),
    }
}

async fn personal_preview(
    state: &AuthState,
    tx: &DatabaseTransaction,
    personal: Uuid,
) -> Result<PreviewItem, AuthProblem> {
    let counts = tenant_content_counts_in(tx, &personal.to_string())
        .await
        .map_err(|error| internal_problem(&error, "personal deletion counts"))?;
    let spaces: Vec<_> = live_space_names_in(tx, personal)
        .await
        .map_err(|error| internal_problem(&error, "personal deletion spaces"))?
        .into_iter()
        .map(|(id, name, slug)| json!({"id": id, "slug": slug, "name": name}))
        .collect();
    let now = unix_millis(state.clock.now())
        .map_err(|error| internal_problem(&error, "personal agent clock"))?;
    let agents = AgentRepository::builder()
        .connection(tx)
        .build()
        .count_live_in_tenant(personal, now)
        .await
        .map_err(|error| internal_problem(&error, "personal agent count"))?;
    Ok(record(
        "namespace",
        [
            ("spaces", json!(counts.spaces)),
            ("space_names", json!(spaces)),
            ("goals", json!(counts.goals)),
            ("files", json!(counts.files)),
            ("agents", json!(agents)),
            ("tokens", json!(0)),
        ],
    ))
}

async fn org_previews(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account_id: Uuid,
    personal: Uuid,
) -> Result<(Vec<PreviewItem>, Vec<(Uuid, Uuid)>), AuthProblem> {
    let mut rows = AccountPersonRepository::builder()
        .connection(tx)
        .build()
        .account_people(account_id)
        .await
        .map_err(|error| internal_problem(&error, "account org links"))?;
    rows.retain(|row| row.tenant_id != personal && row.removed_at.is_none());
    if rows.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let ids: Vec<_> = rows.iter().map(|row| row.tenant_id.to_string()).collect();
    let tenants = tenants_by_id(tx, &ids)
        .await
        .map_err(|error| internal_problem(&error, "account org names"))?;
    rows.retain(|row| tenants.contains_key(&row.tenant_id.to_string()));
    if rows.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let tenant_ids: Vec<_> = rows.iter().map(|row| row.tenant_id).collect();
    let tool_counts = AgentSignInRepository::builder()
        .connection(tx)
        .build()
        .count_non_ended_by_tenant_kind(account_id, &tenant_ids, SignInKind::Tool)
        .await
        .map_err(|error| internal_problem(&error, "org tool sign-in counts"))?;
    let cli_counts = PersonSignInRepository::builder()
        .connection(tx)
        .build()
        .count_unended_by_tenant(account_id, &tenant_ids)
        .await
        .map_err(|error| internal_problem(&error, "org cli sign-in counts"))?;
    let mut items = Vec::with_capacity(rows.len());
    let mut live_orgs = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(tenant) = tenants.get(&row.tenant_id.to_string()) else {
            continue;
        };
        let counts = (
            tool_counts.get(&row.tenant_id).copied().unwrap_or(0),
            cli_counts.get(&row.tenant_id).copied().unwrap_or(0),
        );
        let item = org_preview_for_row(
            state,
            tx,
            account_id,
            &row,
            ((&tenant.name, &tenant.slug), counts),
        )
        .await?;
        items.push(item);
        live_orgs.push((row.tenant_id, row.person_id));
    }
    Ok((items, live_orgs))
}

async fn org_preview_for_row(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account_id: Uuid,
    row: &AccountPersonRow,
    (org, (sign_ins, cli_sign_ins)): ((&str, &str), (u64, u64)),
) -> Result<PreviewItem, AuthProblem> {
    let org_role = row.role.as_deref().and_then(OrgRole::parse);
    let org_caller = Caller::builder()
        .account_id(Some(account_id.to_string()))
        .person_id(row.person_id.to_string())
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_id(row.tenant_id.to_string())
        .tenant_kind(TenantKind::Org)
        .org_role(org_role)
        .channel(Some(ActorChannel::Web))
        .build();
    single_org_preview(
        state,
        tx,
        (&org_caller, row.tenant_id, row.person_id),
        (org, sign_ins, cli_sign_ins),
    )
    .await
}

async fn single_org_preview(
    state: &AuthState,
    tx: &DatabaseTransaction,
    (caller, tenant_uuid, person_uuid): (&Caller, Uuid, Uuid),
    ((org_name, org_slug), sign_ins, cli_sign_ins): ((&str, &str), u64, u64),
) -> Result<PreviewItem, AuthProblem> {
    let mut departure = preview_person_departure(&state.library, tx, caller, &caller.person_id)
        .await
        .map_err(|error| internal_problem(error.as_ref(), "org departure preview"))?;
    let now = DateTime::<Utc>::from(state.clock.now());
    let vendors = merge_sponsored_agents(tx, tenant_uuid, person_uuid, now, &mut departure.agents)
        .await
        .map_err(|error| internal_problem(error.as_ref(), "org sponsored agents"))?;
    let agents = render_org_agents(&departure, &vendors);
    let private_work = departure.private_work.as_ref().map(|work| {
        json!({
            "tasks_canceled": work.tasks_canceled,
            "planned_tasks_returned": work.planned_tasks_returned,
            "requests_withdrawn": work.requests_withdrawn,
            "goals_released": work.goals_released,
            "spaces": work.spaces,
        })
    });
    let passing = render_passing_requests(&departure);
    let withdrawn = render_withdrawn_requests(&departure);
    let passing_goals = render_passing_goals(&departure);
    let space_owners = render_space_owners(&departure);
    Ok(record(
        "org",
        [
            ("namespace_id", json!(tenant_uuid.to_string())),
            ("name", json!(org_name)),
            ("slug", json!(org_slug)),
            ("sign_ins", json!(sign_ins)),
            ("cli_sign_ins", json!(cli_sign_ins)),
            ("tokens", json!(0)),
            ("stays_as_former_member", json!(true)),
            ("passing_requests", json!(passing)),
            ("withdrawn_requests", json!(withdrawn)),
            ("passing_goals", json!(passing_goals)),
            ("space_owners", json!(space_owners)),
            ("agents", json!(agents)),
            ("private_work", json!(private_work)),
        ],
    ))
}

fn render_org_agents(
    departure: &PersonDeparturePreview,
    vendors: &BTreeMap<String, KnowledgeProposalVendor>,
) -> Vec<Value> {
    let slugs = &departure.visible_space_slugs;
    departure
        .agents
        .iter()
        .map(|agent| {
            let vendor = vendors.get(&agent.agent_id);
            let harness = vendor.map(|vendor| vendor.name.as_str()).unwrap_or("");
            let mut withdrawn = named_agent_work(&agent.withdrawn_requests, slugs);
            withdrawn.extend(named_requests(&agent.outside_withdrawn_requests, slugs));
            json!({
                "id": agent.agent_id,
                "name": agent.agent_name,
                "harness": harness,
                "vendor": vendor,
                "tasks_canceled": agent.tasks_canceled,
                "planned_tasks_returned": agent.planned_tasks_returned,
                "goals_released": agent.goals_released,
                "requests": agent.requests_withdrawn,
                "canceled_tasks": named_agent_work(&agent.canceled_tasks, slugs),
                "returned_tasks": named_agent_work(&agent.returned_tasks, slugs),
                "released_goals": named_agent_work(&agent.released_goals, slugs),
                "withdrawn_requests": withdrawn,
            })
        })
        .collect()
}

fn render_passing_requests(departure: &PersonDeparturePreview) -> Vec<Value> {
    departure
        .passing_requests
        .iter()
        .map(|group| {
            json!({
                "space_id": group.space_id,
                "space_name": group.space_name,
                "space_slug": departure.visible_space_slugs.get(&group.space_id),
                "count": group.count,
                "recipient": group.recipient.as_ref().map(|person| {
                    json!({ "id": person.id, "username": person.username, "name": person.name })
                }),
            })
        })
        .collect()
}

fn render_withdrawn_requests(departure: &PersonDeparturePreview) -> Vec<Value> {
    let slugs = &departure.visible_space_slugs;
    departure
        .withdrawn_requests
        .iter()
        .map(|group| {
            json!({
                "space_id": group.space_id,
                "space_name": group.space_name,
                "space_slug": group.space_id.as_ref().and_then(|id| slugs.get(id)),
                "count": group.count,
                "requests": named_requests(&group.requests, slugs).collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn render_passing_goals(departure: &PersonDeparturePreview) -> Vec<Value> {
    departure
        .passing_goals
        .iter()
        .map(|goal| {
            json!({
                "space_id": goal.space_id,
                "space_name": goal.space_name,
                "space_slug": departure.visible_space_slugs.get(&goal.space_id),
                "goal_id": goal.goal_id,
                "key": goal.key,
                "title": goal.title,
                "recipient": {
                    "id": goal.recipient.id,
                    "username": goal.recipient.username,
                    "name": goal.recipient.name,
                },
            })
        })
        .collect()
}

fn render_space_owners(departure: &PersonDeparturePreview) -> Vec<Value> {
    departure
        .space_owners
        .iter()
        .map(|space| {
            let owners: Vec<_> = space
                .owners
                .iter()
                .map(|person| {
                    json!({ "id": person.id, "username": person.username, "name": person.name })
                })
                .collect();
            json!({
                "space_id": space.space_id,
                "space_name": space.space_name,
                "space_slug": departure.visible_space_slugs.get(&space.space_id),
                "private": space.private,
                "gains_access": space.gains_access,
                "gaining_owner_ids": space.gaining_owner_ids,
                "owners": owners,
            })
        })
        .collect()
}

fn record<const N: usize>(kind: &str, fields: [(&str, Value); N]) -> PreviewItem {
    let mut map = BTreeMap::new();
    map.insert("kind".to_owned(), json!(kind));
    for (name, value) in fields {
        map.insert(name.to_owned(), value);
    }
    PreviewItem::Record(map)
}

fn deletion_problem(error: AccountDeletionCheckError) -> AuthProblem {
    match error {
        AccountDeletionCheckError::AccountAccess(error) => account_access_problem(error),
        AccountDeletionCheckError::Caller(error) => error.into(),
        AccountDeletionCheckError::GoalDeparture(SpaceAccessError::GoalOwnerRequired) => {
            SpaceAccessError::GoalOwnerRequired.problem().map_or_else(
                || internal_problem(&SpaceAccessError::GoalOwnerRequired, "goal departure").into(),
                AuthProblem::from,
            )
        }
        AccountDeletionCheckError::GoalDeparture(error) => {
            internal_problem(&error, "account deletion goal departure").into()
        }
        AccountDeletionCheckError::UsersFile => Problem::builder()
            .code(PERSON_USERS_FILE)
            .detail(message!(messages, "person-users-file-self"))
            .build()
            .into(),
        AccountDeletionCheckError::ConfirmMismatch { expected } => {
            let members = Map::from_iter([("address".to_owned(), Value::from(expected.clone()))]);
            match ProblemMembers::try_from(members) {
                Ok(members) => Problem::builder()
                    .code(ACCOUNT_CONFIRM_MISMATCH)
                    .detail(message!(
                        messages,
                        "account-confirm-mismatch",
                        target = MessageValue::Text(expected)
                    ))
                    .members(members)
                    .build()
                    .into(),
                Err(error) => internal_problem(&error, "account confirmation mismatch").into(),
            }
        }
        AccountDeletionCheckError::SessionEnded => CallerError::SessionEnded.into(),
        AccountDeletionCheckError::Idempotency(error) => idempotency_problem(error),
        AccountDeletionCheckError::JournalAfterCommit(error) => {
            record_server_error(
                "account deletion committed before journal append",
                format_args!("{error:?}"),
            );
            if is_database_timeout(error.as_ref()) {
                server_timeout().into()
            } else {
                server_internal().into()
            }
        }
        AccountDeletionCheckError::Unavailable(error) => {
            internal_problem(error.as_ref(), "account deletion").into()
        }
    }
}

fn account_access_problem(error: AccessError) -> AuthProblem {
    match error {
        AccessError::AccountDeleted => CallerError::AccountDeleted.into(),
        AccessError::AccountStopped => CallerError::AccountStopped.into(),
        other => internal_problem(&other, "account access").into(),
    }
}
