use std::collections::BTreeMap;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use lorebay_core::{
    AgentMemberTarget, AskControlOperation, Caller, KnowledgeProposalVendor, LeaveRecipients,
    LibraryState, RemovalConfirmation, SpaceMember, SpaceMemberAgent, SpaceMemberAgentState,
    SpaceMemberCounts, SpaceMemberFilters, SpaceMemberFormer, SpaceMemberGroup, SpaceMemberKind,
    SpaceRole, SpaceVisibility, TaskKeyword, add_space_member_at_in, add_space_member_in,
    change_agent_member_role_confirmed_in, change_space_member_role_in, leave_space_in,
    list_space_members, read_space_agent_member, read_space_member, remove_space_member_in,
    resolve_add_member_space, resolve_control_member_ask, resolve_leave_space,
    resolve_space_agent_member, resolve_tenant_person_id, retry_stale_plan, write_add_member_once,
};
use lorebay_core::{CallTarget, WriteCall, WriteOperation, Written, write_once};
use lorebay_http::OutcomeResponse;
use lorebay_http::WriteResult;
use lorebay_http::{ApiTime, PageQuery, present};
use lorebay_http::{IdempotencyKey, RecordedOutcome};
use lorebay_messages::{Message, message};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::idempotency::{keyed_write, resolve_write_space};
use crate::messages;
use crate::pagination::page_options;
use crate::person_requests::ControlWaitingResponse;
use crate::person_requests_actions::ask_for_change;
use crate::problems::ApiProblem;
use crate::problems::text_problem;
use crate::spaces::{SpacePath, SpaceRoleCapResponse, SpaceRoleCountsResponse};
use crate::times::{api_time, optional_time};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AddMemberRequest {
    person: String,
    #[builder(default = None)]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    role: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RoleRequest {
    role: String,
    /// Person ID or username to take each goal, keyed by goal ID or key, when making a person a Viewer.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    goals: Option<BTreeMap<String, String>>,
    /// False previews making a member a Viewer. True with `confirmation` confirms it. Omission without `confirmation` applies a change to an agent member. An agent caller leaves it out.
    #[builder(default = None)]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    confirm: Option<bool>,
    /// The `confirmation` value returned by the Viewer preview.
    #[builder(default = None)]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    confirmation: Option<String>,
    /// The sponsor's username or person ID when the member is an agent.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sponsor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MemberPath {
    space: String,
    member: String,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ListMembersQuery {
    /// The membership kind, `person` or `agent`.
    kind: Option<String>,
    /// The role a person's cap allows, which may be below the `role` listed for them.
    role: Option<String>,
    q: Option<String>,
    #[param(value_type = Option<bool>)]
    former: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceMemberResponse {
    #[serde(rename = "type")]
    kind: &'static str,
    person_id: String,
    username: String,
    /// The person's display name, or the sponsor's for an agent.
    name: String,
    role: &'static str,
    #[schema(required = true)]
    space_role_cap: Option<SpaceRoleCapResponse>,
    through_reach: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceMembersResponse {
    items: Vec<SpaceMemberGroupResponse>,
    counts: SpaceMemberCountsResponse,
    #[schema(required = true, value_type = Option<SpaceVisibility>)]
    visibility: Option<&'static str>,
    next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpaceMemberCountsResponse {
    people: u64,
    agents: u64,
    by_role: SpaceRoleCountsResponse,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpaceMemberPersonResponse {
    id: String,
    username: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpaceMemberAgentIdentityResponse {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    vendor: Option<KnowledgeProposalVendor>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpaceMemberFormerResponse {
    joined_at: ApiTime,
    left_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpaceMemberGroupResponse {
    kind: &'static str,
    person: SpaceMemberPersonResponse,
    role: &'static str,
    #[schema(required = true)]
    space_role_cap: Option<SpaceRoleCapResponse>,
    through_reach: bool,
    joined_at: ApiTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    former: Option<SpaceMemberFormerResponse>,
    agents: Vec<SpaceMemberAgentResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpaceMemberAgentResponse {
    kind: &'static str,
    agent: SpaceMemberAgentIdentityResponse,
    role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    state: Option<&'static str>,
    joined_at: Option<ApiTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    former: Option<SpaceMemberFormerResponse>,
}

impl From<SpaceMember> for SpaceMemberResponse {
    fn from(space_member: SpaceMember) -> Self {
        Self::builder()
            .kind(if space_member.agent_name.is_some() {
                "agent"
            } else {
                "human"
            })
            .person_id(space_member.person_id)
            .username(space_member.username)
            .name(space_member.name)
            .role(space_member.role.as_str())
            .space_role_cap(space_member.space_role_cap.map(Into::into))
            .through_reach(space_member.through_reach)
            .agent_name(space_member.agent_name)
            .agent_id(space_member.agent_id)
            .build()
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/members",
    operation_id = "list_members",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
        ListMembersQuery,
    ),
    responses(
        (status = 200, body = SpaceMembersResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    page: PageQuery,
    ApiQuery(query): ApiQuery<ListMembersQuery>,
) -> Result<Json<SpaceMembersResponse>, ApiProblem> {
    let kind = match query.kind.as_deref() {
        Some("person") => Some(SpaceMemberKind::Person),
        Some("agent") => Some(SpaceMemberKind::Agent),
        Some(_) => {
            return Err(ApiProblem::invalid(
                "kind",
                "invalid",
                message!(messages, "web-api-validation-failed-member-kind"),
            ));
        }
        None => None,
    };
    let former = match query.former.as_deref() {
        None | Some("false") => false,
        Some("true") => true,
        Some(_) => {
            return Err(ApiProblem::invalid(
                "former",
                "invalid",
                message!(messages, "web-api-validation-failed-member-former"),
            ));
        }
    };
    let filters = SpaceMemberFilters {
        kind,
        former,
        role: query.role.as_deref().map(parse_role).transpose()?,
        q: query
            .q
            .map(TaskKeyword::try_from)
            .transpose()
            .map_err(|error| text_problem("q", error))?,
    };
    let page = list_space_members(
        state.library(),
        &caller,
        &path.space,
        page_options(&page),
        filters,
    )
    .await?;
    Ok(Json(SpaceMembersResponse {
        items: page
            .items
            .into_iter()
            .map(group_response)
            .collect::<Result<Vec<_>, _>>()?,
        counts: counts_response(page.counts),
        visibility: page.visibility.map(lorebay_core::SpaceVisibility::as_str),
        next_cursor: page.next_cursor,
    }))
}

fn counts_response(counts: SpaceMemberCounts) -> SpaceMemberCountsResponse {
    SpaceMemberCountsResponse {
        people: counts.people,
        agents: counts.agents,
        by_role: SpaceRoleCountsResponse::builder()
            .owner(counts.by_role.owner)
            .admin(counts.by_role.admin)
            .contributor(counts.by_role.contributor)
            .viewer(counts.by_role.viewer)
            .build(),
    }
}

fn group_response(group: SpaceMemberGroup) -> Result<SpaceMemberGroupResponse, ApiProblem> {
    Ok(SpaceMemberGroupResponse {
        kind: group.kind,
        person: SpaceMemberPersonResponse {
            id: group.person.id,
            username: group.person.username,
            name: group.person.name,
        },
        role: group.role.as_str(),
        space_role_cap: group.space_role_cap.map(Into::into),
        through_reach: group.through_reach,
        joined_at: api_time(group.joined_at)?,
        former: group.former.map(former_response).transpose()?,
        agents: group
            .agents
            .into_iter()
            .map(agent_response)
            .collect::<Result<Vec<_>, _>>()?,
    })
}

fn agent_response(agent: SpaceMemberAgent) -> Result<SpaceMemberAgentResponse, ApiProblem> {
    Ok(SpaceMemberAgentResponse {
        kind: agent.kind,
        agent: SpaceMemberAgentIdentityResponse {
            id: agent.agent.id,
            name: agent.agent.name,
            vendor: agent.agent.vendor,
        },
        role: agent.role.as_str(),
        joined_at: optional_time(agent.joined_at)?,
        state: agent.state.map(|state| match state {
            SpaceMemberAgentState::Active => "active",
            SpaceMemberAgentState::Pending => "pending",
        }),
        former: agent.former.map(former_response).transpose()?,
    })
}

fn former_response(former: SpaceMemberFormer) -> Result<SpaceMemberFormerResponse, ApiProblem> {
    Ok(SpaceMemberFormerResponse {
        joined_at: api_time(former.joined_at)?,
        left_at: api_time(former.left_at)?,
    })
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/members",
    operation_id = "add_member",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = AddMemberRequest,
    responses(
        (status = 200, description = "Person is already a space member", body = WriteResult<SpaceMemberResponse>),
        (status = 201, description = "Person added to the space", body = WriteResult<SpaceMemberResponse>),
        (status = 202, description = "An agent's call raises an Approval for its person", body = ControlWaitingResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "member.not_in_tenant; space.archived; space.held; tenant.personal_namespace", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn add<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<AddMemberRequest>,
) -> Result<Response, ApiProblem> {
    let role = request.role.as_deref().map(parse_role).transpose()?;
    if caller.is_agent() {
        let route = (path.space.as_str(), key, MEMBERS_ROUTE);
        let arguments = serde_json::to_value(&request).map_err(anyhow::Error::from)?;
        return ask_for_change(
            state.library(),
            &caller,
            ("POST", Some(route.0), route.1, route.2),
            Vec::new(),
            ("add_member", arguments),
        )
        .await
        .map_err(ApiProblem::from);
    }
    let added = retry_stale_plan(
        state.library().settings().core.write_tries,
        || add_attempt(state.library(), &caller, (&path.space, key), &request, role),
        ApiProblem::is_stale_plan,
    )
    .await?;
    Ok(added.into_response())
}

async fn add_attempt(
    library: &LibraryState,
    caller: &Caller,
    (reference, key): (&str, Option<IdempotencyKey>),
    request: &AddMemberRequest,
    role: Option<SpaceRole>,
) -> Result<(StatusCode, Json<WriteResult<SpaceMemberResponse>>), ApiProblem> {
    let pinned = if key.is_some() {
        Some(resolve_add_member_space(library, caller, reference, role).await?)
    } else {
        None
    };
    let route = ("POST", MEMBERS_ROUTE, pinned.into_iter().collect());
    let keyed = keyed_write(caller, key, route, Some(request))?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::AddMember,
        target: CallTarget::Space(reference),
    };
    let written = write_add_member_once(library, call, (pinned, role), async |write| {
        let (addition, person_id) = if let Some(id) = pinned {
            add_space_member_at_in(write, caller, (reference, id), &request.person, role).await?
        } else {
            add_space_member_in(write, caller, reference, (&request.person, None), role).await?
        };
        let status = if addition.added { 201 } else { 200 };
        let space = pinned.map(|id| id.to_string()).unwrap_or_default();
        Ok::<_, ApiProblem>((addition, member_outcome(key, status, &space, person_id)?))
    })
    .await?;
    let (status, member) = match written {
        Written::First(addition) => (
            if addition.added {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            addition.member,
        ),
        Written::Repeated(outcome) => repeat_member(library, caller, &outcome).await?,
    };
    Ok((status, Json(WriteResult::done(member.into()))))
}

#[utoipa::path(
    patch,
    path = "/v1/namespaces/{namespace}/spaces/{space}/members/{member}",
    operation_id = "change_member",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("member" = String, Path, description = "The person's username or ID, or the agent's name or ID when a sponsor is supplied"),
    ),
    request_body = RoleRequest,
    responses(
        (status = 200, body = WriteResult<SpaceMemberResponse>),
        (status = 202, description = "An agent's call raises an Approval for its person", body = ControlWaitingResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.last_owner; goal.owner_required; goal.offer_not_allowed; goal.state_invalid; request.preview_changed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed, with the effects in `preview` when making a person a Viewer requires confirmation or when making an agent a Viewer with `confirm: false`; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<MemberPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<RoleRequest>,
) -> Result<Response, ApiProblem> {
    if caller.is_agent() {
        return change_as_agent(&state, &caller, (&path, key), &request).await;
    }
    if let Some(sponsor) = request.sponsor.as_deref() {
        let target = AgentMemberTarget {
            agent: &path.member,
            sponsor,
            resolved: None,
        };
        let member = change_agent(
            state.library(),
            &caller,
            (&path.space, target),
            key,
            &request,
        )
        .await?;
        return Ok(member_response(member));
    }
    change_person(&state, &caller, &path, key, request).await
}

async fn change_as_agent<S: WebApiState>(
    state: &S,
    caller: &Caller,
    (path, key): (&MemberPath, Option<IdempotencyKey>),
    request: &RoleRequest,
) -> Result<Response, ApiProblem> {
    if request.goals.is_some() {
        #[expect(
            clippy::disallowed_methods,
            reason = "only an agent reads this refusal"
        )]
        let detail = Message::verbatim("Agents cannot send goals.");
        return Err(ApiProblem::invalid("goals", "unsupported", detail));
    }
    member_as_agent(
        state,
        caller,
        (path, key),
        ("PATCH", "change_member"),
        request,
    )
    .await
}

async fn change_person<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &MemberPath,
    key: Option<IdempotencyKey>,
    request: RoleRequest,
) -> Result<Response, ApiProblem> {
    let role = parse_role(&request.role)?;
    let (space, person, ids) = resolve_member_write(state, caller, path, key).await?;
    let person_target = (person.as_str(), ids.get(1).copied());
    let call = ("PATCH", MEMBER_ROUTE, ids.clone());
    let confirmation =
        RemovalConfirmation::from_wire(request.confirm, request.confirmation.clone());
    let keyed = keyed_write(caller, key, call, Some(&request))?;
    let goals = request.goals.unwrap_or_default();
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ChangeMember,
        target: CallTarget::Space(&space),
    };
    let member = match write_once(state.library(), call, async |write| {
        let change = (role, confirmation.clone(), &goals);
        let member =
            change_space_member_role_in(write, caller, &space, person_target, change).await?;
        Ok::<_, ApiProblem>((
            member,
            RecordedOutcome {
                status: 200_u16,
                result_ids: ids,
                erasure_entry_id: None,
            },
        ))
    })
    .await?
    {
        Written::First(member) => member,
        Written::Repeated(outcome) => {
            read_space_member(
                state.library(),
                caller,
                &outcome.result_ids[0].to_string(),
                &outcome.result_ids[1].to_string(),
            )
            .await?
        }
    };
    Ok(member_response(member))
}

fn member_response(member: SpaceMember) -> Response {
    Json(WriteResult::done(SpaceMemberResponse::from(member))).into_response()
}

async fn member_as_agent<S: WebApiState>(
    state: &S,
    caller: &Caller,
    (path, key): (&MemberPath, Option<IdempotencyKey>),
    (method, operation): (&'static str, &'static str),
    body: &impl Serialize,
) -> Result<Response, ApiProblem> {
    let mut arguments = member_arguments(&path.member, body)?;
    if key.is_none() {
        let route = (path.space.as_str(), key, MEMBER_ROUTE);
        return ask_for_change(
            state.library(),
            caller,
            (method, Some(route.0), route.1, route.2),
            Vec::new(),
            (operation, arguments),
        )
        .await
        .map_err(ApiProblem::from);
    }
    let ask_args = arguments
        .as_object()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Member request is not an object"))?;
    let input = AskControlOperation {
        operation: operation.to_owned(),
        arguments: ask_args,
    };
    let (space_id, person_id, agent_id) =
        resolve_control_member_ask(state.library(), caller, &path.space, input).await?;
    let space = space_id.to_string();
    let extra_ids = set_member_ask_ids(&mut arguments, person_id, agent_id)?;
    let route = (method, space.as_str(), key, MEMBER_ROUTE);
    ask_for_change(
        state.library(),
        caller,
        (route.0, Some(route.1), route.2, route.3),
        extra_ids,
        (operation, arguments),
    )
    .await
    .map_err(ApiProblem::from)
}

/// Replaces name references in a member approval ask with their resolved IDs.
fn set_member_ask_ids(
    arguments: &mut Value,
    person_id: Uuid,
    agent_id: Option<Uuid>,
) -> Result<Vec<Uuid>, ApiProblem> {
    let fields = arguments
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("Member request is not an object"))?;
    let mut ids = vec![person_id];
    if let Some(agent_id) = agent_id {
        fields.insert("sponsor".to_owned(), person_id.to_string().into());
        fields.insert("member".to_owned(), agent_id.to_string().into());
        ids.push(agent_id);
    } else {
        fields.insert("member".to_owned(), person_id.to_string().into());
    }
    Ok(ids)
}

/// An agent's call names the member in the path, so the ask carries it with the body.
fn member_arguments(member: &str, body: &impl Serialize) -> Result<Value, ApiProblem> {
    let mut arguments = serde_json::to_value(body).map_err(anyhow::Error::from)?;
    let fields = arguments
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("Member request is not an object"))?;
    fields.insert("member".to_owned(), member.into());
    Ok(arguments)
}

async fn change_agent(
    library: &LibraryState,
    caller: &Caller,
    (space, mut target): (&str, AgentMemberTarget<'_>),
    key: Option<IdempotencyKey>,
    request: &RoleRequest,
) -> Result<SpaceMember, ApiProblem> {
    let role = parse_role(&request.role)?;
    let operation = WriteOperation::ChangeMember;
    let (space, ids) =
        resolve_agent_change_target(library, caller, space, &mut target, key.is_some()).await?;
    let keyed = keyed_write(
        caller,
        key,
        ("PATCH", MEMBER_ROUTE, ids.clone()),
        Some(request),
    )?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::Space(&space),
    };
    let confirmation = agent_role_confirmation(request);
    let written = write_once(library, call, async |write| {
        let member = change_agent_member_role_confirmed_in(
            write,
            caller,
            &space,
            target,
            (role, confirmation.clone()),
        )
        .await?;
        Ok::<_, ApiProblem>((
            member,
            RecordedOutcome {
                status: 200,
                result_ids: ids,
                erasure_entry_id: None,
            },
        ))
    })
    .await?;
    agent_change_outcome(library, caller, written).await
}

async fn resolve_agent_change_target(
    library: &LibraryState,
    caller: &Caller,
    space: &str,
    target: &mut AgentMemberTarget<'_>,
    keyed: bool,
) -> Result<(String, Vec<Uuid>), ApiProblem> {
    if !keyed {
        return Ok((space.to_owned(), Vec::new()));
    }
    let space = resolve_write_space(library, caller, space, WriteOperation::ChangeMember).await?;
    let (sponsor, agent) =
        resolve_space_agent_member(library, caller, &space, target.agent, target.sponsor).await?;
    target.resolved = Some((sponsor, agent));
    let space_id = Uuid::parse_str(&space).map_err(anyhow::Error::from)?;
    Ok((space, vec![space_id, sponsor, agent]))
}

fn agent_role_confirmation(request: &RoleRequest) -> RemovalConfirmation {
    match (request.confirm, request.confirmation.as_deref()) {
        (None, None) => RemovalConfirmation::Approved,
        (Some(true), Some(token)) => RemovalConfirmation::Confirmed(token.to_owned()),
        _ => RemovalConfirmation::Preview,
    }
}

async fn agent_change_outcome(
    library: &LibraryState,
    caller: &Caller,
    written: Written<SpaceMember>,
) -> Result<SpaceMember, ApiProblem> {
    match written {
        Written::First(member) => Ok(member),
        Written::Repeated(outcome) => {
            let [space, sponsor, agent] = outcome.result_ids.as_slice() else {
                return Err(
                    anyhow::anyhow!("Recorded agent role change has invalid result IDs").into(),
                );
            };
            Ok(read_space_agent_member(
                library,
                caller,
                &space.to_string(),
                &sponsor.to_string(),
                &agent.to_string(),
            )
            .await?)
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoveMemberRequest {
    /// Person ID or username to take each goal, keyed by goal ID or key.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub goals: Option<BTreeMap<String, String>>,
    /// Person ID or username to take open requests.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub requests: Option<String>,
    /// True with `confirmation` confirms the removal. An agent leaves it out.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    pub confirm: Option<bool>,
    /// The `confirmation` value returned by the removal preview.
    #[builder(default = None)]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    pub confirmation: Option<String>,
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/spaces/{space}/members/{member}",
    operation_id = "remove_member",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("member" = String, Path, description = "The member's username or ID"),
    ),
    request_body = RemoveMemberRequest,
    responses(
        (status = 200, body = OutcomeResponse),
        (status = 202, description = "An agent's call raises an Approval for its person", body = ControlWaitingResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.last_owner; goal.owner_required; goal.offer_not_allowed; goal.state_invalid; request.preview_changed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn remove<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<MemberPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<RemoveMemberRequest>,
) -> Result<Response, ApiProblem> {
    if caller.is_agent() {
        return remove_as_agent(&state, &caller, (&path, key), &request).await;
    }
    let (space, person, ids) = resolve_member_write(&state, &caller, &path, key).await?;
    let person_target = (
        &person[..],
        key.map(|_| Uuid::parse_str(&person))
            .transpose()
            .map_err(anyhow::Error::from)?,
    );
    let call = ("DELETE", MEMBER_ROUTE, ids);
    let confirmation =
        RemovalConfirmation::from_wire(request.confirm, request.confirmation.clone());
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RemoveMember,
        target: CallTarget::Space(&space),
    };
    let recipients = LeaveRecipients {
        goals: request.goals.unwrap_or_default(),
        requests: request.requests,
    };
    write_once(state.library(), call, async |write| {
        remove_space_member_in(
            write,
            &caller,
            &space,
            person_target,
            (confirmation.clone(), &recipients),
        )
        .await?;
        Ok::<_, ApiProblem>((
            (),
            RecordedOutcome {
                status: 200_u16,
                result_ids: vec![],
                erasure_entry_id: None,
            },
        ))
    })
    .await?;
    Ok(Json(OutcomeResponse::done()).into_response())
}

async fn remove_as_agent<S: WebApiState>(
    state: &S,
    caller: &Caller,
    (path, key): (&MemberPath, Option<IdempotencyKey>),
    request: &RemoveMemberRequest,
) -> Result<Response, ApiProblem> {
    if request.requests.is_some() {
        #[expect(
            clippy::disallowed_methods,
            reason = "only an agent reads this refusal"
        )]
        let detail = Message::verbatim("Agents cannot send requests.");
        return Err(ApiProblem::invalid("requests", "unsupported", detail));
    }
    if request.goals.is_some() {
        #[expect(
            clippy::disallowed_methods,
            reason = "only an agent reads this refusal"
        )]
        let detail = Message::verbatim("Agents cannot send goals.");
        return Err(ApiProblem::invalid("goals", "unsupported", detail));
    }
    member_as_agent(
        state,
        caller,
        (path, key),
        ("DELETE", "remove_member"),
        request,
    )
    .await
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct LeaveSpaceRequest {
    /// Person ID or username to take each goal, keyed by goal ID or key.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub goals: Option<BTreeMap<String, String>>,
    /// Person ID or username to take open requests.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub requests: Option<String>,
    /// True with `confirmation` confirms leaving the space. Without it, a person gets a preview of what changes.
    /// An agent leaves it out to raise an Approval; sending either boolean fails with 422 and no preview.
    #[builder(default = None)]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    pub confirm: Option<bool>,
    /// The `confirmation` value returned by the leave preview.
    #[builder(default = None)]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    pub confirmation: Option<String>,
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/leave",
    operation_id = "leave_space",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = LeaveSpaceRequest,
    responses(
        (status = 200, body = OutcomeResponse),
        (status = 202, description = "An agent's call raises an Approval for its person", body = ControlWaitingResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.last_owner; goal.owner_required; request.preview_changed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed (with leave preview for people only; no preview for agent calls); idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn leave<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<LeaveSpaceRequest>,
) -> Result<Response, ApiProblem> {
    if caller.is_agent() {
        let route = (path.space.as_str(), key, LEAVE_ROUTE);
        let arguments = serde_json::to_value(&request).map_err(anyhow::Error::from)?;
        return ask_for_change(
            state.library(),
            &caller,
            ("POST", Some(route.0), route.1, route.2),
            Vec::new(),
            ("leave_space", arguments),
        )
        .await
        .map_err(ApiProblem::from);
    }
    let library = state.library();
    let (space, ids) = if key.is_some() {
        let space = resolve_leave_space(library, &caller, &path.space).await?;
        let id = Uuid::parse_str(&space).map_err(anyhow::Error::from)?;
        (space, vec![id])
    } else {
        (path.space, Vec::new())
    };
    let confirmation =
        RemovalConfirmation::from_wire(request.confirm, request.confirmation.clone());
    let keyed = keyed_write(&caller, key, ("POST", LEAVE_ROUTE, ids), Some(&request))?;
    let recipients = LeaveRecipients {
        goals: request.goals.unwrap_or_default(),
        requests: request.requests,
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::LeaveSpace,
        target: CallTarget::Space(&space),
    };
    write_once(library, call, async |write| {
        leave_space_in(write, &caller, &space, &recipients, confirmation.clone()).await?;
        Ok::<_, ApiProblem>((
            (),
            RecordedOutcome {
                status: 200_u16,
                result_ids: vec![],
                erasure_entry_id: None,
            },
        ))
    })
    .await?;
    Ok(Json(OutcomeResponse::done()).into_response())
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/leave",
            post(leave::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/members",
            get(list::<S>).post(add::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/members/{member}",
            patch(change::<S>).delete(remove::<S>),
        )
}

fn parse_role(role: &str) -> Result<SpaceRole, ApiProblem> {
    SpaceRole::try_from(role).map_err(|_| {
        ApiProblem::invalid(
            "role",
            "invalid",
            message!(messages, "web-api-validation-failed-member-role"),
        )
    })
}

const LEAVE_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/leave";
const MEMBERS_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/members";
const MEMBER_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/members/{member}";

async fn resolve_member_write<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    path: &MemberPath,
    key: Option<IdempotencyKey>,
) -> Result<(String, String, Vec<Uuid>), ApiProblem> {
    if key.is_none() {
        return Ok((path.space.clone(), path.member.clone(), Vec::new()));
    }
    let space = resolve_write_space(
        state.library(),
        caller,
        &path.space,
        WriteOperation::ChangeMember,
    )
    .await?;
    let person = resolve_tenant_person_id(state.library(), caller, &path.member).await?;
    let ids = vec![
        Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
        person,
    ];
    Ok((space, person.to_string(), ids))
}

pub(crate) async fn repeat_member(
    state: &lorebay_core::LibraryState,
    caller: &lorebay_core::Caller,
    outcome: &RecordedOutcome,
) -> Result<(StatusCode, SpaceMember), ApiProblem> {
    let member = read_space_member(
        state,
        caller,
        &outcome.result_ids[0].to_string(),
        &outcome.result_ids[1].to_string(),
    )
    .await?;
    Ok((
        StatusCode::from_u16(outcome.status).map_err(anyhow::Error::from)?,
        member,
    ))
}

pub(crate) fn member_outcome(
    key: Option<IdempotencyKey>,
    status: u16,
    space: &str,
    person_id: Uuid,
) -> anyhow::Result<RecordedOutcome> {
    let result_ids = if key.is_some() {
        vec![Uuid::parse_str(space)?, person_id]
    } else {
        Vec::new()
    };
    Ok(RecordedOutcome::builder()
        .status(status)
        .result_ids(result_ids)
        .build())
}
