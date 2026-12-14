use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::routing::{delete, post};
use lorebay_core::{
    NewSpace, Space, SpaceChanges, SpaceRole, TaskKeyword, change_space, create_space_as_owner,
    list_spaces, read_space,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Deserializer, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::knowledge::present_nullable_string;
use crate::pagination::{api_page, page_options};
use crate::problems::{ApiProblem, text_problem};
use crate::tasks::TaskSpaceResponse;
use crate::times::api_time;

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateSpaceRequest {
    name: String,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    agent_ok: Option<bool>,
    #[serde(default)]
    agent_role: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeSpaceRequest {
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    name: Option<String>,
    /// The About line, at most 120 characters; null clears it.
    #[serde(default, deserialize_with = "present_nullable_string")]
    about: Option<Option<String>>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    slug: Option<String>,
    #[serde(default)]
    agent_ok: Option<bool>,
    #[serde(default)]
    agent_role: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpacePath {
    pub(crate) space: String,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ListSpacesQuery {
    /// Nonblank, NUL-free words (1 to 200 characters) to find spaces by name.
    #[param(min_length = 1, max_length = 200)]
    q: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceNamespaceResponse {
    id: String,
    slug: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceRoleCountsResponse {
    owner: u64,
    admin: u64,
    contributor: u64,
    viewer: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceCountsResponse {
    people: u64,
    agents: u64,
    by_role: SpaceRoleCountsResponse,
    tasks: u64,
    knowledge: u64,
    files: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceResponse {
    id: String,
    slug: String,
    namespace: SpaceNamespaceResponse,
    name: String,
    /// The About line, at most 120 characters, or null.
    #[schema(required = true)]
    about: Option<String>,
    /// `owner`, `admin`, `contributor` or `viewer`.
    role: &'static str,
    caller_person: String,
    agent_ok: bool,
    agent_role: String,
    counts: SpaceCountsResponse,
    created_at: ApiTime,
}

impl TryFrom<Space> for SpaceResponse {
    type Error = ApiProblem;

    fn try_from(space: Space) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(space.id)
            .slug(space.slug)
            .namespace(
                SpaceNamespaceResponse::builder()
                    .id(space.namespace.id)
                    .slug(space.namespace.slug)
                    .build(),
            )
            .name(space.name)
            .about(space.about)
            .role(space.role.as_str())
            .caller_person(space.caller_person)
            .agent_ok(space.agent_ok)
            .agent_role(space.agent_role)
            .counts(
                SpaceCountsResponse::builder()
                    .people(space.counts.people)
                    .agents(space.counts.agents)
                    .by_role(
                        SpaceRoleCountsResponse::builder()
                            .owner(space.counts.by_role.owner)
                            .admin(space.counts.by_role.admin)
                            .contributor(space.counts.by_role.contributor)
                            .viewer(space.counts.by_role.viewer)
                            .build(),
                    )
                    .tasks(space.counts.tasks)
                    .knowledge(space.counts.knowledge)
                    .files(space.counts.files)
                    .build(),
            )
            .created_at(api_time(space.created_at)?)
            .build())
    }
}

impl TryFrom<CreateSpaceRequest> for NewSpace {
    type Error = ApiProblem;

    fn try_from(request: CreateSpaceRequest) -> Result<Self, Self::Error> {
        Self::new(request.name, request.slug)?
            .agent_joining(
                request.agent_ok.unwrap_or(false),
                agent_role(request.agent_role.as_deref())?.unwrap_or(SpaceRole::Contributor),
            )
            .map_err(Into::into)
    }
}

impl TryFrom<ChangeSpaceRequest> for SpaceChanges {
    type Error = ApiProblem;

    fn try_from(request: ChangeSpaceRequest) -> Result<Self, Self::Error> {
        Self::new(
            request.name,
            request.about,
            request.slug,
            request.agent_ok,
            agent_role(request.agent_role.as_deref())?,
        )
        .map_err(Into::into)
    }
}

fn agent_role(value: Option<&str>) -> Result<Option<SpaceRole>, ApiProblem> {
    value
        .map(|value| {
            SpaceRole::try_from(value)
                .map_err(|error| ApiProblem::invalid("agent_role", "invalid", error.to_string()))
        })
        .transpose()
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct JoinPromptResponse {
    space: TaskSpaceResponse,
    join_code: String,
    mcp_address: String,
    prompt: String,
    connect_step: Option<String>,
    connected_tool: Option<String>,
}

impl From<lorebay_core::SpaceJoinPrompt> for JoinPromptResponse {
    fn from(prompt: lorebay_core::SpaceJoinPrompt) -> Self {
        Self {
            space: prompt.space.into(),
            join_code: prompt.join_code,
            mcp_address: prompt.mcp_address,
            prompt: prompt.prompt,
            connect_step: prompt.connect_step,
            connected_tool: prompt.connected_tool,
        }
    }
}

#[derive(Clone, Debug, serde::Deserialize, utoipa::IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct JoinPromptQuery {
    tool: Option<String>,
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/spaces/{space}/join-prompt",operation_id="get_join_prompt",params(JoinPromptQuery,("namespace"=String,Path),("space"=String,Path)),responses((status=200,body=JoinPromptResponse),(status=422,description="validation.failed",body=ProblemDocument)))]
pub(crate) async fn join_prompt<S: WebApiState>(
    State(state): State<S>,
    ApiQuery(query): ApiQuery<JoinPromptQuery>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
) -> Result<Json<JoinPromptResponse>, ApiProblem> {
    let live_tools = state
        .live_agent_tools(&caller.tenant_id, caller.person_id())
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()))?;
    Ok(Json(
        lorebay_core::get_space_join_prompt_for_tool(
            state.library(),
            &caller,
            &path.space,
            query.tool.as_deref(),
            &live_tools,
        )
        .await?
        .into(),
    ))
}

#[utoipa::path(post,path="/v1/namespaces/{namespace}/spaces/{space}/rotate-join-code",operation_id="rotate_join_code",params(("namespace"=String,Path),("space"=String,Path)),responses((status=200,body=JoinPromptResponse)))]
pub(crate) async fn rotate_join_code<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
) -> Result<Json<JoinPromptResponse>, ApiProblem> {
    Ok(Json(
        lorebay_core::rotate_space_join_code(state.library(), &caller, &path.space)
            .await?
            .into(),
    ))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces",
    operation_id = "create_space",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
    ),
    request_body = CreateSpaceRequest,
    responses(
        (status = 201, body = SpaceResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.slug_taken", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiJson(request): ApiJson<CreateSpaceRequest>,
) -> Result<(StatusCode, Json<SpaceResponse>), ApiProblem> {
    let space = create_space_as_owner(state.library(), &caller, request.try_into()?).await?;
    Ok((StatusCode::CREATED, Json(space.try_into()?)))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces",
    operation_id = "list_spaces",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ListSpacesQuery,
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<SpaceResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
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
    page: PageQuery,
    ApiQuery(query): ApiQuery<ListSpacesQuery>,
) -> Result<Json<Page<SpaceResponse>>, ApiProblem> {
    let q = query
        .q
        .map(TaskKeyword::try_from)
        .transpose()
        .map_err(|error| text_problem("q", error))?;
    let page = list_spaces(state.library(), &caller, page_options(&page), q.as_ref()).await?;
    Ok(Json(api_page::<Space, SpaceResponse>(page)?))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}",
    operation_id = "get_space",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    responses(
        (status = 200, body = SpaceResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
) -> Result<Json<SpaceResponse>, ApiProblem> {
    let space = read_space(state.library(), &caller, &path.space).await?;
    Ok(Json(space.try_into()?))
}

#[utoipa::path(
    patch,
    path = "/v1/namespaces/{namespace}/spaces/{space}",
    operation_id = "change_space",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = ChangeSpaceRequest,
    responses(
        (status = 200, body = SpaceResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.slug_taken", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiJson(request): ApiJson<ChangeSpaceRequest>,
) -> Result<Json<SpaceResponse>, ApiProblem> {
    let changes = request.try_into()?;
    let space = state
        .library()
        .run_write(async |write| change_space(write, &caller, &path.space, changes).await)
        .await?;
    Ok(Json(space.try_into()?))
}

fn present_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/agents/{agent}",
            delete(remove_agent::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/join-prompt",
            get(join_prompt::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/rotate-join-code",
            post(rotate_join_code::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces",
            get(list::<S>).post(create::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}",
            get(read::<S>).patch(change::<S>),
        )
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSpacePath {
    space: String,
    agent: String,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoveAgentRequest {
    sponsor: Option<String>,
    #[serde(default)]
    confirm: bool,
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
pub(crate) struct AgentIdentityResponse {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RemoveAgentResponse {
    outcome: String,
    agent: AgentIdentityResponse,
    space: TaskSpaceResponse,
    effects: AgentEffectsResponse,
}

#[utoipa::path(delete,path="/v1/namespaces/{namespace}/spaces/{space}/agents/{agent}",operation_id="remove_agent",params(("namespace"=String,Path),("space"=String,Path),("agent"=String,Path)),request_body=RemoveAgentRequest,responses((status=200,body=RemoveAgentResponse)))]
pub(crate) async fn remove_agent<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<AgentSpacePath>,
    ApiJson(request): ApiJson<RemoveAgentRequest>,
) -> Result<Json<RemoveAgentResponse>, ApiProblem> {
    let result = lorebay_core::remove_agent_for_sponsor(
        state.library(),
        &caller,
        &path.space,
        lorebay_core::RemoveAgentInput::builder()
            .agent(path.agent)
            .sponsor(request.sponsor)
            .confirm(request.confirm)
            .build(),
    )
    .await?;
    Ok(Json(RemoveAgentResponse {
        outcome: result.outcome,
        agent: AgentIdentityResponse {
            id: result.agent.id,
            name: result.agent.name,
        },
        space: result.space.into(),
        effects: AgentEffectsResponse {
            spaces: result.effects.spaces,
            working_tasks: result.effects.working_tasks,
            planned_assignments: result.effects.planned_assignments,
            requests: result.effects.requests,
        },
    }))
}
