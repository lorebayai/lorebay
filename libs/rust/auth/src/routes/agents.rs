use axum::{
    Json,
    extract::{Path, Query, State, rejection::PathRejection},
    http::StatusCode,
};
use lorebay_core::{PageOptions, SpaceError, resolve_caller_namespace as read_namespace};
use lorebay_http::{
    IDEMPOTENCY_IN_PROGRESS, IDEMPOTENCY_KEY_EXPIRED, IDEMPOTENCY_KEY_REUSED, IdempotencyError,
    IdempotencyKey, Page, PageQuery, RouteCall,
};
use lorebay_problem::{ErrorCode, Problem, ProblemDocument};
use sea_orm::TransactionTrait;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::AuthState;
use crate::domain::agents::{self, Agent, AgentError};
use crate::domain::caller::VerifiedCaller;
use crate::domain::named_agents::{self, AgentControl, JoinSpaceInput, NamedAgentError, NamedJoin};
use crate::problem::{
    AuthProblem, SPACE_SLUG_TAKEN, field_problem, internal_problem, not_found_problem,
};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentPath {
    namespace: String,
    agent: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct JoinPath {
    namespace: String,
    space: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ControlRequest {
    #[serde(default)]
    confirm: bool,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct JoinRequest {
    name: String,
    code: String,
    rename_of: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct JoinDecision {
    space: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamedAgentResponse {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AdmissionResponse {
    agent_id: String,
    space_id: String,
    state: String,
    request: Option<String>,
    waiting_on: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct JoinResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
    outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    join: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent: Option<NamedAgentResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    admission: Option<AdmissionResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentEffectsResponse {
    spaces: u64,
    working_tasks: u64,
    planned_assignments: u64,
    requests: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentControlResponse {
    outcome: String,
    agents: Vec<NamedAgentResponse>,
    connections: Vec<String>,
    effects: Option<AgentEffectsResponse>,
}

impl From<AgentControl> for AgentControlResponse {
    fn from(value: AgentControl) -> Self {
        Self {
            outcome: value.outcome,
            agents: value
                .agents
                .into_iter()
                .map(|agent| NamedAgentResponse {
                    id: agent.id,
                    name: agent.name,
                })
                .collect(),
            connections: value.connections,
            effects: value.effects.map(|effects| AgentEffectsResponse {
                spaces: effects.spaces,
                working_tasks: effects.working_tasks,
                planned_assignments: effects.planned_assignments,
                requests: effects.requests,
            }),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum SessionStartResponse {
    Named(Box<NamedStartResponse>),
    Pending {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notice: Option<String>,
        status: String,
        joins: Vec<AdmissionResponse>,
    },
    Selection {
        instruction: String,
        agents: Vec<NamedAgentResponse>,
    },
    Zero {
        connection: String,
        next_step: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamedStartResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
    agent: NamedAgentResponse,
    sponsor: NamedAgentResponse,
    binding: SessionBindingResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    waiting_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spaces: Option<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending: Vec<AdmissionResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    work: Option<Vec<serde_json::Value>>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionBindingResponse {
    connection: String,
    session: String,
    agent: String,
}

fn session_response(value: serde_json::Value) -> Result<SessionStartResponse, AuthProblem> {
    serde_json::from_value(value)
        .map_err(|error| internal_problem(&error, "session start response").into())
}

impl From<NamedJoin> for JoinResponse {
    fn from(value: NamedJoin) -> Self {
        Self {
            outcome: value.outcome,
            status: value.status,
            notice: value.notice,
            join: value.join,
            agent: value.agent.map(|agent| NamedAgentResponse {
                id: agent.id,
                name: agent.name,
            }),
            admission: value.admission.map(AdmissionResponse::from),
            short_link: value.short_link,
        }
    }
}

impl From<lorebay_core::AgentAdmission> for AdmissionResponse {
    fn from(value: lorebay_core::AgentAdmission) -> Self {
        Self {
            agent_id: value.agent_id,
            space_id: value.space_id,
            state: value.state,
            request: value.request,
            waiting_on: value.waiting_on,
        }
    }
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/agents",operation_id="list_agents",params(("namespace"=String,Path),PageQuery),responses((status=200,body=Page<Agent>)))]
pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
    page: PageQuery,
) -> Result<Json<Page<Agent>>, AuthProblem> {
    read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    let listed = agents::list(&state, &caller, agent_page(page))
        .await
        .map_err(agent_problem)?;
    Ok(Json(
        Page::builder()
            .items(listed.items)
            .next_cursor(listed.next_cursor)
            .build(),
    ))
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AgentControlRequest {
    #[serde(default)]
    confirm: bool,
    sponsor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DisconnectedAgentResponse {
    outcome: String,
    agent: Agent,
    connections: Vec<String>,
    effects: Option<AgentEffectsResponse>,
}

#[utoipa::path(post,path="/v1/namespaces/{namespace}/agents/{agent}/disconnect",operation_id="disconnect_agent",params(("namespace"=String,Path),("agent"=String,Path)),request_body=AgentControlRequest,responses((status=200,body=DisconnectedAgentResponse)))]
pub(crate) async fn disconnect(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<AgentPath>, PathRejection>,
    Json(input): Json<AgentControlRequest>,
) -> Result<Json<DisconnectedAgentResponse>, AuthProblem> {
    let Path(path) = path.map_err(|_| not_found_problem())?;
    read_namespace(&state.library, &caller.library_caller(), &path.namespace).await?;
    let result = named_agents::disconnect_agent_for_sponsor(
        &state,
        &caller,
        &path.agent,
        input.confirm,
        input.sponsor.as_deref(),
    )
    .await
    .map_err(named_problem)?;
    let agent = agents::read_agent(&state, &caller, &path.agent, input.sponsor.is_some())
        .await
        .map_err(agent_problem)?;
    let effects = AgentControlResponse::from(result.clone()).effects;
    Ok(Json(DisconnectedAgentResponse {
        outcome: result.outcome,
        agent,
        connections: result.connections,
        effects,
    }))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/sign-ins/{sign_in}/disconnect",
    operation_id = "disconnect_sign_in",
    params(("namespace" = String, Path), ("sign_in" = String, Path)),
    request_body = ControlRequest,
    responses(
        (status = 200, body = AgentControlResponse),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "idempotency.in_progress; server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn disconnect_sign_in(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path((namespace, sign_in)): Path<(String, String)>,
    key: Option<IdempotencyKey>,
    Json(input): Json<ControlRequest>,
) -> Result<Json<AgentControlResponse>, AuthProblem> {
    let tenant = read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    let keyed = key
        .map(|key| {
            named_agents::disconnect_sign_in_key(
                &state,
                &caller,
                (&tenant.id, &sign_in),
                &input,
                key,
            )
        })
        .transpose()
        .map_err(named_problem)?;
    Ok(Json(
        named_agents::disconnect_sign_in_keyed(
            &state,
            &caller,
            &sign_in,
            input.confirm,
            keyed.as_ref(),
        )
        .await
        .map_err(named_problem)?
        .into(),
    ))
}

#[utoipa::path(post,path="/v1/namespaces/{namespace}/spaces/{space}/join",operation_id="join_space",params(("namespace"=String,Path),("space"=String,Path)),request_body=JoinRequest,responses((status=200,body=JoinResponse),(status=202,body=JoinResponse)))]
pub(crate) async fn join(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<JoinPath>,
    key: Option<IdempotencyKey>,
    Json(request): Json<JoinRequest>,
) -> Result<(StatusCode, Json<JoinResponse>), AuthProblem> {
    read_namespace(&state.library, &caller.library_caller(), &path.namespace).await?;
    let VerifiedCaller::Agent(agent) = &caller else {
        return Err(lorebay_core::CallerError::AgentRequired.into());
    };
    let transaction = state
        .database
        .connection()
        .begin()
        .await
        .map_err(|error| internal_problem(&error, "join target read"))?;
    let target = lorebay_core::resolve_space(&transaction, &caller.library_caller(), &path.space)
        .await
        .map_err(|error| named_problem(NamedAgentError::Membership(error.into())))?;
    transaction
        .commit()
        .await
        .map_err(|error| internal_problem(&error, "join target read finish"))?;
    let input = JoinSpaceInput {
        name: request.name,
        join_code: request.code,
        target_space: Some(target.id.clone()),
        rename_of: request.rename_of,
    };
    let keyed = key
        .map(|key| {
            named_agents::join_space_key(
                &caller.library_caller(),
                &input,
                key,
                RouteCall::builder()
                    .method("POST")
                    .route("/v1/namespaces/{namespace}/spaces/{space}/join")
                    .tenant_id(Some(
                        uuid::Uuid::parse_str(&agent.tenant_id).map_err(anyhow::Error::from)?,
                    ))
                    .object_ids(vec![
                        uuid::Uuid::parse_str(&target.id).map_err(anyhow::Error::from)?,
                    ])
                    .build(),
                state.clock.now(),
            )
        })
        .transpose()
        .map_err(named_problem)?;
    let answer = named_agents::join_space(&state, agent, input, keyed)
        .await
        .map_err(named_problem)?;
    let status = if answer.outcome == "waiting" {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(answer.into())))
}

#[utoipa::path(post,path="/v1/namespaces/{namespace}/agents/{agent}/ok",operation_id="ok_agent",extensions(("x-internal" = json!(true))),params(("namespace"=String,Path),("agent"=String,Path)),request_body=JoinDecision,responses((status=200,body=AdmissionResponse),(status=403,description="caller.browser_only",body=ProblemDocument)))]
pub(crate) async fn approve(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<AgentPath>,
    Json(input): Json<JoinDecision>,
) -> Result<Json<AdmissionResponse>, AuthProblem> {
    decide_join(&state, &caller, path, input, true).await
}

#[utoipa::path(post,path="/v1/namespaces/{namespace}/agents/{agent}/decline",operation_id="decline_agent",extensions(("x-internal" = json!(true))),params(("namespace"=String,Path),("agent"=String,Path)),request_body=JoinDecision,responses((status=200,body=AdmissionResponse),(status=403,description="caller.browser_only",body=ProblemDocument)))]
pub(crate) async fn decline(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<AgentPath>,
    Json(input): Json<JoinDecision>,
) -> Result<Json<AdmissionResponse>, AuthProblem> {
    decide_join(&state, &caller, path, input, false).await
}

async fn decide_join(
    state: &AuthState,
    caller: &VerifiedCaller,
    path: AgentPath,
    input: JoinDecision,
    approve: bool,
) -> Result<Json<AdmissionResponse>, AuthProblem> {
    caller.web_session(&state.bases.web)?;
    let caller = caller.library_caller();
    read_namespace(&state.library, &caller, &path.namespace).await?;
    let pending = lorebay_core::read_agent_admissions(&state.library, &caller, &path.agent)
        .await
        .map_err(|error| named_problem(error.into()))?
        .into_iter()
        .find(|row| row.space_id == input.space)
        .and_then(|row| row.request)
        .ok_or_else(not_found_problem)?;
    let result = lorebay_core::decide_agent_join(&state.library, &caller, &pending, approve)
        .await
        .map_err(|error| named_problem(error.into()))?;
    Ok(Json(result.into()))
}

pub(super) fn named_problem(error: NamedAgentError) -> AuthProblem {
    let error = match error {
        NamedAgentError::Departure { sentence, source } => {
            return named_problem(*source).with_departure(&sentence);
        }
        NamedAgentError::Caller(error) => return error.into(),
        NamedAgentError::Membership(error) => return membership_problem(error),
        NamedAgentError::Space(error) => return space_problem(error),
        NamedAgentError::SpaceFailure(error) => return space_failure_problem(error),
        NamedAgentError::Idempotency(error) => return idempotency_problem(error),
        error => error,
    };
    let (code, status, exit_code) = match &error {
        NamedAgentError::InvalidName(_) => {
            return field_problem("name", "invalid", error.to_string()).into();
        }
        NamedAgentError::InvalidSession => {
            return lorebay_core::CallerError::InvalidSession.into();
        }
        NamedAgentError::NameTaken => ("agent.name_taken", 409, 1),
        NamedAgentError::NotFound => return not_found_problem().into(),
        NamedAgentError::OnlyOne => ("agent_sign_in.only_one", 409, 1),
        NamedAgentError::SponsorRequired => {
            return lorebay_core::CallerError::PersonRequired.into();
        }
        NamedAgentError::VendorMismatch => ("agent.name_other_vendor", 409, 1),
        NamedAgentError::Ended => ("agent_sign_in.ended", 401, 3),
        _ => return internal_problem(&error, "agent operation failed").into(),
    };
    Problem::builder()
        .code(ErrorCode {
            code,
            status,
            title: "Agent operation refused",
            exit_code,
        })
        .detail(error.to_string())
        .build()
        .into()
}

fn membership_problem(error: lorebay_core::AgentMembershipError) -> AuthProblem {
    if let Some(problem) = error.problem() {
        return problem.into();
    }
    match error {
        lorebay_core::AgentMembershipError::Space(error) => space_problem(error),
        error => internal_problem(&error, "agent membership failed").into(),
    }
}

fn space_problem(error: lorebay_core::SpaceAccessError) -> AuthProblem {
    if let Some(problem) = error.problem() {
        return problem.into();
    }
    match error {
        lorebay_core::SpaceAccessError::Tenant(error) => error.into(),
        error => internal_problem(&error, "space check failed").into(),
    }
}

fn space_failure_problem(error: SpaceError) -> AuthProblem {
    match error {
        SpaceError::Access(error) => space_problem(error),
        SpaceError::Caller(error) => error.into(),
        SpaceError::Tenant(error) => error.into(),
        SpaceError::Input(error) => {
            field_problem(error.field(), error.field_code(), error.to_string()).into()
        }
        SpaceError::InvalidCursor => {
            field_problem("cursor", "invalid", "Send a cursor this list returned.").into()
        }
        SpaceError::InvalidPageSize(_) => {
            field_problem("limit", "out_of_range", "Send a limit from 1 to 100.").into()
        }
        SpaceError::FeatureUnsupported => {
            lorebay_http::feature_unsupported("personal_spaces").into()
        }
        SpaceError::SlugTaken { ref suggestion, .. } => Problem::builder()
            .code(SPACE_SLUG_TAKEN)
            .detail(error.to_string())
            .suggestion(Some(suggestion.clone().into_boxed_str()))
            .build()
            .into(),
        error => internal_problem(&error, "space operation failed").into(),
    }
}

fn idempotency_problem(error: IdempotencyError) -> AuthProblem {
    let detail = error.to_string();
    let code = match error {
        IdempotencyError::InProgress => IDEMPOTENCY_IN_PROGRESS,
        IdempotencyError::KeyExpired => IDEMPOTENCY_KEY_EXPIRED,
        IdempotencyError::KeyReused => IDEMPOTENCY_KEY_REUSED,
        error => return internal_problem(&error, "join idempotency failed").into(),
    };
    Problem::builder().code(code).detail(detail).build().into()
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionQuery {
    agent_id: Option<String>,
    session_id: Option<String>,
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/session-start",operation_id="get_session_start",params(("namespace"=String,Path),("agent_id"=Option<String>,Query),("session_id"=Option<String>,Query)),responses((status=200,body=SessionStartResponse)))]
pub(crate) async fn session_start(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
    Query(query): Query<SessionQuery>,
) -> Result<Json<SessionStartResponse>, AuthProblem> {
    read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    Ok(Json(
        crate::get_session_start(
            &state,
            &caller.library_caller(),
            query.agent_id.as_deref(),
            query.session_id.as_deref(),
        )
        .await
        .map_err(named_problem)
        .and_then(session_response)?,
    ))
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/agents/{agent}/session-start",operation_id="get_agent_session_start",params(("namespace"=String,Path),("agent"=String,Path),("session_id"=Option<String>,Query)),responses((status=200,body=SessionStartResponse)))]
pub(crate) async fn agent_session_start(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<AgentPath>,
    Query(query): Query<SessionQuery>,
) -> Result<Json<SessionStartResponse>, AuthProblem> {
    read_namespace(&state.library, &caller.library_caller(), &path.namespace).await?;
    Ok(Json(
        crate::get_session_start(
            &state,
            &caller.library_caller(),
            Some(&path.agent),
            query.session_id.as_deref(),
        )
        .await
        .map_err(named_problem)
        .and_then(session_response)?,
    ))
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/agents/{agent}",operation_id="get_agent",params(("namespace"=String,Path),("agent"=String,Path)),responses((status=200,body=Agent)))]
pub(crate) async fn read(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<AgentPath>,
) -> Result<Json<Agent>, AuthProblem> {
    let namespace =
        read_namespace(&state.library, &caller.library_caller(), &path.namespace).await?;
    let mut agent = agents::read_agent(
        &state,
        &caller,
        &path.agent,
        namespace
            .permissions
            .iter()
            .any(|permission| permission == "manage_agents"),
    )
    .await
    .map_err(agent_problem)?;
    if matches!(caller, VerifiedCaller::Agent(_)) {
        agent.notice =
            lorebay_core::consume_departure_notice(&state.library, &caller.library_caller())
                .await
                .map_err(|error| internal_problem(error.as_ref(), "departure notice"))?
                .map(|notice| notice.sentence);
    }
    Ok(Json(agent))
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/sign-ins",operation_id="list_agent_sign_ins",params(("namespace"=String,Path),PageQuery),responses((status=200,body=Page<agents::AgentSignIn>)))]
pub(crate) async fn list_sign_ins(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
    page: PageQuery,
) -> Result<Json<Page<agents::AgentSignIn>>, AuthProblem> {
    read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    let result = agents::list_sign_ins(&state, &caller, agent_page(page))
        .await
        .map_err(agent_problem)?;
    Ok(Json(
        Page::builder()
            .items(result.items)
            .next_cursor(result.next_cursor)
            .build(),
    ))
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/sign-ins/{sign_in}",operation_id="get_agent_sign_in",params(("namespace"=String,Path),("sign_in"=String,Path)),responses((status=200,body=agents::AgentSignIn)))]
pub(crate) async fn read_sign_in(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path((namespace, id)): Path<(String, String)>,
) -> Result<Json<agents::AgentSignIn>, AuthProblem> {
    let namespace = read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    Ok(Json(
        agents::read_sign_in(
            &state,
            &caller,
            &id,
            namespace
                .permissions
                .iter()
                .any(|permission| permission == "manage_agents"),
        )
        .await
        .map_err(agent_problem)?,
    ))
}

fn agent_page(page: PageQuery) -> PageOptions {
    PageOptions::builder()
        .page_size(u64::from(page.limit()))
        .cursor(page.cursor().map(str::to_owned))
        .build()
}

fn agent_problem(error: AgentError) -> AuthProblem {
    match error {
        AgentError::Caller(error) => error.into(),
        AgentError::InvalidCursor => {
            field_problem("cursor", "invalid", "Send a cursor this list returned.").into()
        }
        AgentError::NotFound => not_found_problem().into(),
        error => internal_problem(&error, "agent read failed").into(),
    }
}

impl From<NamedAgentError> for Problem {
    fn from(error: NamedAgentError) -> Self {
        named_problem(error).into_problem()
    }
}
