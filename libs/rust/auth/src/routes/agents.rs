use axum::{
    Json,
    extract::{
        FromRequestParts, Path, Query, State,
        rejection::{PathRejection, QueryRejection},
    },
    http::{StatusCode, request::Parts},
};
use lorebay_core::{
    AgentMembershipError, PageOptions, SpaceError, resolve_caller_namespace as read_namespace,
};
use lorebay_http::{
    IdempotencyKey, Page, PageQuery, ProblemResponse, RouteCall, malformed, server_internal,
};
use lorebay_problem::{ErrorCode, Problem, ProblemDocument};
use sea_orm::TransactionTrait;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use crate::AuthState;
use crate::domain::agents::{
    self, Agent, AgentConnection, AgentDetail, AgentError, AgentListOptions, AgentListPage,
    AgentPromptKind, AgentPromptResponse, AgentSort, AgentStatus,
};
use crate::domain::caller::VerifiedCaller;
use crate::domain::named_agents::{self, AgentControl, JoinSpaceInput, NamedAgentError, NamedJoin};
use crate::problem::{
    AuthProblem, SPACE_SLUG_TAKEN, field_detail_problem, field_problem, idempotency_problem,
    internal_problem, not_found, not_found_problem, tenant_problem,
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
    name: Option<String>,
    code: String,
    rename_of: Option<String>,
    #[serde(default)]
    new_agent: bool,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct JoinDecision {
    space: String,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AgentDeclineRequest {
    #[serde(default)]
    space: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeclinedAgentResponse {
    outcome: String,
    agent: Agent,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waiting: Option<serde_json::Value>,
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
    let mut response: SessionStartResponse = serde_json::from_value(value)
        .map_err(|error| internal_problem(&error, "session start response"))?;
    if let SessionStartResponse::Named(named) = &mut response
        && let Some(spaces) = &mut named.spaces
    {
        for space in spaces {
            if let Some(millis) = space.get("created_at").and_then(serde_json::Value::as_i64) {
                let time = super::people::required_time(millis).map_err(|_| server_internal())?;
                space["created_at"] = serde_json::to_value(time)
                    .map_err(|error| internal_problem(&error, "session start space time"))?;
            }
        }
    }
    Ok(response)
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

#[derive(Clone, Debug, Default, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
pub(crate) struct ListAgentsQuery {
    #[param(required = false)]
    all: bool,
    sponsor: Option<String>,
    #[param(required = false, style = Form, explode = true, value_type = Vec<AgentStatus>)]
    status: Vec<String>,
    #[param(required = false, style = Form, explode = true, value_type = Vec<AgentConnection>)]
    connection: Vec<String>,
    #[param(required = false, style = Form, explode = true)]
    vendor: Vec<String>,
    #[param(required = false, style = Form, explode = true)]
    space: Vec<String>,
    q: Option<String>,
    #[param(inline, value_type = Option<AgentSort>)]
    sort: Option<String>,
}

impl<S: Send + Sync> FromRequestParts<S> for ListAgentsQuery {
    type Rejection = ProblemResponse;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Query(values) = Query::<Vec<(String, String)>>::from_request_parts(parts, state)
            .await
            .map_err(|_| ProblemResponse::from(malformed()))?;
        let mut query = Self::default();
        let mut seen_all = false;
        let mut seen_sponsor = false;
        let mut seen_q = false;
        let mut seen_sort = false;
        for (name, value) in values {
            match name.as_str() {
                "all" => {
                    if seen_all {
                        return Err(single_value_problem("all"));
                    }
                    seen_all = true;
                    query.all = match value.as_str() {
                        "true" => true,
                        "false" => false,
                        _ => {
                            return Err(
                                field_problem("all", "invalid", "Send `true` or `false`.").into()
                            );
                        }
                    };
                }
                "sponsor" => {
                    if seen_sponsor {
                        return Err(single_value_problem("sponsor"));
                    }
                    seen_sponsor = true;
                    query.sponsor = Some(value);
                }
                "status" => query.status.push(value),
                "connection" => query.connection.push(value),
                "vendor" => query.vendor.push(value),
                "space" => query.space.push(value),
                "q" => {
                    if seen_q {
                        return Err(single_value_problem("q"));
                    }
                    seen_q = true;
                    query.q = Some(value);
                }
                "sort" => {
                    if seen_sort {
                        return Err(single_value_problem("sort"));
                    }
                    seen_sort = true;
                    query.sort = Some(value);
                }
                _ => {}
            }
        }
        Ok(query)
    }
}

fn single_value_problem(field: &str) -> ProblemResponse {
    field_problem(field, "invalid", format!("Send one `{field}` value.")).into()
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/agents",
    operation_id = "list_agents",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        PageQuery,
        ListAgentsQuery,
    ),
    responses(
        (status = 200, body = AgentListPage),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
    page: Result<PageQuery, ProblemResponse>,
    query: Result<ListAgentsQuery, ProblemResponse>,
) -> Result<Json<AgentListPage>, ProblemResponse> {
    let Path(namespace) = path.map_err(|_| not_found())?;
    let namespace = read_namespace(&state.library, &caller.library_caller(), &namespace)
        .await
        .map_err(tenant_problem)?;
    let _ = caller
        .person()
        .map_err(|error| AuthProblem::from(error).into_problem())?;
    let page = page?;
    let query = query?;
    let can_manage = namespace
        .permissions
        .iter()
        .any(|permission| permission == "manage_agents");
    let options = AgentListOptions::builder()
        .page(agent_page(page))
        .all(query.all)
        .sponsor(query.sponsor)
        .status(query.status)
        .connection(query.connection)
        .vendor(query.vendor)
        .space(query.space)
        .q(query.q)
        .sort(query.sort)
        .build();
    let listed = agents::list(&state, &caller, options, (can_manage, &namespace.name))
        .await
        .map_err(|error| agent_problem(error).into_problem())?;
    Ok(Json(listed))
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

#[utoipa::path(post,path="/v1/namespaces/{namespace}/spaces/{space}/join",operation_id="join_space",params(("namespace"=String,Path),("space"=String,Path)),request_body=JoinRequest,responses(
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),(status=200,body=JoinResponse),(status=202,body=JoinResponse)))]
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
        new_agent: request.new_agent,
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

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/agents/{agent}/decline",
    operation_id = "decline_agent",
    params(("namespace" = String, Path), ("agent" = String, Path)),
    request_body = AgentDeclineRequest,
    responses(
        (status = 200, body = DeclinedAgentResponse),
        (status = 403, description = "caller.person_only or access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "agent.not_waiting", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn decline(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<AgentPath>,
    Json(input): Json<AgentDeclineRequest>,
) -> Result<Json<DeclinedAgentResponse>, AuthProblem> {
    caller.person()?;
    let library = caller.library_caller();
    read_namespace(&state.library, &library, &path.namespace).await?;
    let pending = lorebay_core::resolve_waiting_agent_join(
        &state.library,
        &library,
        &path.agent,
        input.space.as_deref(),
    )
    .await
    .map_err(|error| named_problem(error.into()))?;
    lorebay_core::decide_agent_join(&state.library, &library, &pending.request, false)
        .await
        .map_err(|error| {
            let error = match error {
                AgentMembershipError::NotWaiting(_) if input.space.is_none() => {
                    AgentMembershipError::NotWaiting(format!(
                        "{} isn't waiting for an OK.",
                        pending.agent.name
                    ))
                }
                error => error,
            };
            named_problem(error.into())
        })?;
    let agent = agents::read_decided_agent(&state, &caller, &pending.agent.id)
        .await
        .map_err(agent_problem)?;
    Ok(Json(DeclinedAgentResponse {
        outcome: "done".into(),
        agent,
    }))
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
        NamedAgentError::NotNamed(_) => ("agent.not_named", 422, 2),
        NamedAgentError::OnlyOne => ("agent_sign_in.only_one", 409, 1),
        NamedAgentError::SignInHasAgent(_) => ("agent.sign_in_has_agent", 409, 1),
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

#[derive(Clone, Debug, Default, Deserialize, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
pub(crate) struct GetAgentQuery {
    sponsor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/agents/{agent}",
    operation_id = "get_agent",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("agent" = String, Path, description = "The agent's ID or name"),
        GetAgentQuery,
    ),
    responses(
        (status = 200, body = AgentDetail),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; agent.disconnected; agent.no_space; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<AgentPath>, PathRejection>,
    query: Result<Query<GetAgentQuery>, QueryRejection>,
) -> Result<Json<AgentDetail>, ProblemResponse> {
    let Path(path) = path.map_err(|_| not_found())?;
    let namespace = read_namespace(&state.library, &caller.library_caller(), &path.namespace)
        .await
        .map_err(tenant_problem)?;
    let can_manage = namespace
        .permissions
        .iter()
        .any(|permission| permission == "manage_agents");
    let sponsor_query = match query {
        Ok(Query(query)) => Ok(query.sponsor),
        Err(_) => Err(()),
    };
    let agent = agents::read_agent_detail(
        &state,
        &caller,
        (&path.agent, sponsor_query),
        (can_manage, &namespace.name),
    )
    .await
    .map_err(|error| agent_problem(error).into_problem())?;
    Ok(Json(agent))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/agents/{agent}/prompt",
    operation_id = "get_agent_prompt",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("agent" = String, Path, description = "The agent's ID or name"),
        ("kind" = inline(AgentPromptKind), Query, description = "Prompt kind (`stop`, `follow_up`, `retry`, or `rename`)."),
        ("task" = Option<String>, Query, description = "Failed task ID or key; required when `kind` is `retry` and ignored otherwise."),
        ("name" = Option<String>, Query, description = "New agent name; required when `kind` is `rename` and ignored otherwise."),
    ),
    responses(
        (status = 200, body = AgentPromptResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.disconnected; agent.no_space; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn prompt(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<AgentPath>, PathRejection>,
    query: Result<Query<Vec<(String, String)>>, QueryRejection>,
) -> Result<Json<AgentPromptResponse>, ProblemResponse> {
    let Path(path) = path.map_err(|_| not_found())?;
    read_namespace(&state.library, &caller.library_caller(), &path.namespace)
        .await
        .map_err(tenant_problem)?;
    let query = query.map(|Query(pairs)| pairs).map_err(|_| ());
    let response = agents::read_agent_prompt(&state, &caller, &path.agent, query)
        .await
        .map_err(|error| agent_problem(error).into_problem())?;
    Ok(Json(response))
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
        AgentError::LibraryCaller(error) => error.into(),
        AgentError::Tenant(error) => error.into(),
        AgentError::InvalidCursor => {
            field_problem("cursor", "invalid", "Send a cursor this list returned.").into()
        }
        AgentError::InvalidFilter { field, detail } => {
            field_problem(field, "invalid", detail).into()
        }
        AgentError::InvalidInput {
            field,
            code,
            detail,
        } => field_detail_problem(field, code, detail).into(),
        AgentError::NotFound => not_found_problem().into(),
        error => internal_problem(&error, "agent read failed").into(),
    }
}

impl From<NamedAgentError> for Problem {
    fn from(error: NamedAgentError) -> Self {
        named_problem(error).into_problem()
    }
}
