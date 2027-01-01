use std::sync::OnceLock;

use axum::Extension;
use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::routing::{delete, post};
use lorebay_core::{
    ActorChannel, AgentDeparture, AgentDepartureKey, AgentMembershipError, ArchivePreview,
    ArchivedAgent, CallTarget, Caller, FrozenGoal, ToolNaming, WriteCall, WriteOperation, Written,
    write_once,
};
use lorebay_core::{
    ConnectStep, FoundSpace, JoinPromptRequest, ListedSpace, NamespaceIdentity, NewSpace,
    OpenSpace, RemovalConfirmation, Space, SpaceAdders, SpaceChanges, SpaceGoalHealth,
    SpaceInputError, SpaceMemberPreview, SpaceRole, SpaceRoleCap, SpaceView, SpaceVisibility,
    TaskKeyword, change_space, create_space_as_owner_in, get_space_with_reach,
    join_space_as_owner_in, list_spaces_filtered, read_space, resolve_reach_space,
};
use lorebay_http::{ApiTime, Page, PageQuery, RequestLanguage, present};
use lorebay_http::{IdempotencyKey, KeyedWrite, OutcomeResponse, RecordedOutcome};
use lorebay_http::{WriteResult, validation_failed};
use lorebay_messages::{Locale, Message, message};
use lorebay_problem::{InvalidField, InvalidFieldDocument, ProblemDocument};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller, RecoveryCaller};
use crate::idempotency::{keyed_write, resolve_write_space};
use crate::messages;
use crate::pagination::{api_page, page_options};
use crate::person_requests::ControlWaitingResponse;
use crate::person_requests_actions::ask_for_change;
use crate::problems::{ApiProblem, text_problem};
use crate::space_members::{SpaceMemberResponse, member_outcome, repeat_member};
use crate::tasks::TaskSpaceResponse;
use crate::times::api_time;

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateSpaceRequest {
    name: String,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<bool>)]
    agent_ok: Option<Option<bool>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    agent_role: Option<Option<String>>,
    /// Open or private. Omit in a person's own org.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false, value_type = Option<SpaceVisibility>)]
    visibility: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeSpaceRequest {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    name: Option<String>,
    /// The About line, at most 120 characters by default; a server may set another; null clears it.
    #[serde(default, deserialize_with = "present")]
    #[serde(skip_serializing_if = "Option::is_none")]
    about: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    slug: Option<String>,
    #[serde(default)]
    agent_ok: Option<bool>,
    #[serde(default)]
    agent_role: Option<String>,
    /// Open or private. Omit in a person's own org.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false, value_type = Option<SpaceVisibility>)]
    visibility: Option<String>,
    /// Admin, contributor or viewer.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    joining_role: Option<String>,
    /// Leads or contributors. Omit in a person's own org.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false, value_type = Option<SpaceAdders>)]
    adders: Option<String>,
    /// When set by a person, refuses the change with `space.name_changed` if the space's name differs. Not accepted from agents.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    expected_name: Option<String>,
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
    /// Nonblank, NUL-free words (1 to 200 characters by default; a server may set another) to find spaces by name.
    #[param(min_length = 1)]
    q: Option<String>,
    #[param(inline)]
    #[serde(default)]
    view: SpaceView,
    /// Narrow both groups to the requested visibility.
    #[param(value_type = Option<SpaceVisibility>)]
    visibility: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceNamespaceResponse {
    id: String,
    slug: String,
}

/// People by the role their cap allows.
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
pub(crate) struct SpaceGoalHealthResponse {
    off_track: u64,
    blocked_goal: u64,
    at_risk: u64,
    update_missing: u64,
    on_track: u64,
}

impl From<SpaceGoalHealth> for SpaceGoalHealthResponse {
    fn from(health: SpaceGoalHealth) -> Self {
        Self::builder()
            .off_track(health.off_track)
            .blocked_goal(health.blocked_goal)
            .at_risk(health.at_risk)
            .update_missing(health.update_missing)
            .on_track(health.on_track)
            .build()
    }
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
    state: String,
    archived_by: Option<String>,
    archived_at: Option<ApiTime>,
    #[schema(required = true)]
    hold: Option<lorebay_core::SpaceHold>,
    held: bool,
    /// The About line, at most 120 characters by default; a server may set another, or null.
    #[schema(required = true)]
    about: Option<String>,
    #[schema(required = true, value_type = Option<SpaceVisibility>)]
    visibility: Option<&'static str>,
    settings: SpaceSettingsResponse,
    /// The space's short link, `/s/<token>` under the web base, or null where short links aren't released.
    #[schema(required = true)]
    short_link: Option<String>,
    /// The caller's authorized role.
    role: &'static str,
    #[schema(required = true)]
    space_role_cap: Option<SpaceRoleCapResponse>,
    caller_person: String,
    agent_ok: bool,
    agent_role: String,
    counts: SpaceCountsResponse,
    /// Up to four active people, by Space role (owner, admin, contributor, viewer), then name, then person ID. Agents are left out.
    member_preview: Vec<SpaceMemberPreviewResponse>,
    created_at: ApiTime,
    /// When the caller joined; only the space list fills it.
    #[serde(skip_serializing_if = "Option::is_none")]
    joined_at: Option<ApiTime>,
    /// When the space last changed; only the space list fills it, null before any change.
    #[serde(skip_serializing_if = "Option::is_none")]
    last_change_at: Option<Option<ApiTime>>,
    /// Active goals counted by health; only the space list fills it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    goal_health: Option<SpaceGoalHealthResponse>,
}

// Delivery declares `session_start` for every agent answer, so this schema leaves it out.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CreatedSpaceResponse {
    #[serde(flatten)]
    space: SpaceResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(ignore)]
    session_start: Option<Value>,
    /// On an agent's answer: the person already had this space, so nothing was created.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    existing: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
}

type CreateAnswer = (StatusCode, Json<WriteResult<CreatedSpaceResponse>>);

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceMemberPreviewResponse {
    /// The person's ID.
    id: String,
    name: String,
}

impl From<SpaceMemberPreview> for SpaceMemberPreviewResponse {
    fn from(person: SpaceMemberPreview) -> Self {
        Self {
            id: person.id,
            name: person.name,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceSettingsResponse {
    joining_role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, value_type = Option<SpaceAdders>)]
    adders: Option<&'static str>,
    agent_ok: bool,
    agent_role: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FoundSpaceResponse {
    id: String,
    slug: String,
    name: String,
    visibility: SpaceVisibility,
}

impl From<FoundSpace> for FoundSpaceResponse {
    fn from(space: FoundSpace) -> Self {
        Self {
            id: space.id,
            slug: space.slug,
            name: space.name,
            visibility: space.visibility,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OpenSpaceResponse {
    id: String,
    slug: String,
    name: String,
    visibility: SpaceVisibility,
    #[schema(required = true)]
    about: Option<String>,
    counts: OpenSpaceCountsResponse,
    /// Always empty: only members see who is in a space.
    member_preview: Vec<SpaceMemberPreviewResponse>,
    /// True on an individual read. Omitted on a list item.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    joinable: Option<bool>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OpenSpaceCountsResponse {
    people: u64,
    agents: u64,
}

impl From<OpenSpace> for OpenSpaceResponse {
    fn from(space: OpenSpace) -> Self {
        Self {
            id: space.identity.id,
            slug: space.identity.slug,
            name: space.identity.name,
            visibility: space.identity.visibility,
            about: space.about,
            counts: OpenSpaceCountsResponse {
                people: space.counts.people,
                agents: space.counts.agents,
            },
            member_preview: Vec::new(),
            joinable: space.joinable,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum ListedSpaceResponse {
    Found(FoundSpaceResponse),
    Member(Box<SpaceResponse>),
    Open(OpenSpaceResponse),
}

impl TryFrom<ListedSpace> for ListedSpaceResponse {
    type Error = ApiProblem;

    fn try_from(space: ListedSpace) -> Result<Self, Self::Error> {
        Ok(match space {
            ListedSpace::Member(space) => Self::Member(Box::new(space.try_into()?)),
            ListedSpace::Found(space) => Self::Found(space.into()),
            ListedSpace::Open(space) => Self::Open(space.into()),
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceRoleCapResponse {
    /// `owner`, `admin`, `contributor` or `viewer`.
    role: &'static str,
    set_by: String,
}

impl From<SpaceRoleCap> for SpaceRoleCapResponse {
    fn from(cap: SpaceRoleCap) -> Self {
        Self::builder()
            .role(cap.role.as_str())
            .set_by(cap.set_by)
            .build()
    }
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
            .state(space.state)
            .archived_by(space.archived_by)
            .archived_at(space.archived_at)
            .hold(space.hold)
            .held(space.held)
            .about(space.about)
            .visibility(space.visibility.map(SpaceVisibility::as_str))
            .settings(SpaceSettingsResponse {
                joining_role: space.settings.joining_role.as_str(),
                adders: space.settings.adders.map(SpaceAdders::as_str),
                agent_ok: space.settings.agent_ok,
                agent_role: space.settings.agent_role,
            })
            .short_link(space.short_link)
            .role(space.role.as_str())
            .space_role_cap(space.space_role_cap.map(Into::into))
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
            .member_preview(
                space
                    .member_preview
                    .into_iter()
                    .map(Into::into)
                    .collect::<Vec<_>>(),
            )
            .created_at(api_time(space.created_at)?)
            .joined_at(space.joined_at.map(api_time).transpose()?)
            .last_change_at(space.last_change_at)
            .goal_health(space.goal_health.map(Into::into))
            .build())
    }
}

impl TryFrom<CreateSpaceRequest> for NewSpace {
    type Error = ApiProblem;

    fn try_from(request: CreateSpaceRequest) -> Result<Self, Self::Error> {
        let input = Self::new(request.name, request.slug)?.agent_joining(
            request.agent_ok.flatten().unwrap_or(false),
            agent_role(request.agent_role.flatten().as_deref())?.unwrap_or(SpaceRole::Contributor),
        )?;
        with_visibility(input, request.visibility.as_deref())
    }
}

/// An agent's create: a name that sets no slug is not refused.
fn agent_input(request: CreateSpaceRequest) -> Result<NewSpace, ApiProblem> {
    let input = NewSpace::for_agent(request.name, request.slug)?;
    with_visibility(input, request.visibility.as_deref())
}

fn with_visibility(input: NewSpace, visibility: Option<&str>) -> Result<NewSpace, ApiProblem> {
    let visibility = visibility.map(SpaceVisibility::try_from).transpose()?;
    Ok(match visibility {
        Some(visibility) => input.with_visibility(visibility),
        None => input,
    })
}

impl TryFrom<ChangeSpaceRequest> for SpaceChanges {
    type Error = ApiProblem;

    fn try_from(request: ChangeSpaceRequest) -> Result<Self, Self::Error> {
        let visibility = request
            .visibility
            .as_deref()
            .map(SpaceVisibility::try_from)
            .transpose()?;
        let joining_role = request
            .joining_role
            .as_deref()
            .map(|value| {
                SpaceRole::try_from(value).map_err(|_| SpaceInputError::InvalidJoiningRole)
            })
            .transpose()?;
        let adders = request
            .adders
            .as_deref()
            .map(SpaceAdders::try_from)
            .transpose()?;
        let changes = Self::with_access(
            request.name,
            request.about,
            request.slug,
            (request.agent_ok, agent_role(request.agent_role.as_deref())?),
            (visibility, joining_role, adders),
        )?;
        Ok(match request.expected_name {
            Some(expected) => changes.with_expected_name(expected),
            None => changes,
        })
    }
}

fn agent_role(value: Option<&str>) -> Result<Option<SpaceRole>, ApiProblem> {
    value
        .map(|value| {
            SpaceRole::try_from(value).map_err(|_| {
                ApiProblem::invalid(
                    "agent_role",
                    "invalid",
                    message!(messages, "web-api-validation-failed-space-role"),
                )
            })
        })
        .transpose()
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct JoinPromptResponse {
    namespace: NamespaceIdentity,
    space: TaskSpaceResponse,
    join_code: String,
    mcp_address: String,
    prompt: String,
    /// The message to paste into Claude Code, Codex or Antigravity; null for every other tool.
    connect_message: Option<String>,
    connect_step: Option<String>,
    /// The server's connection note, when available for the web session.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    connect_note: Option<String>,
    connected_tool: Option<String>,
    /// The tool the person last named here.
    last_named_tool: Option<String>,
    /// Every live tool the person has connected, most recent first; web answers only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    connected_tools: Option<Vec<String>>,
    /// The request a person copies into Claude Code or Codex, while Lorebay suggests the plugin there.
    plugin_request: Option<String>,
    /// The request for `connected_tools[0]` when `connected_tool` names a different tool; web answers only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    recent_plugin_request: Option<String>,
}

impl From<lorebay_core::SpaceJoinPrompt> for JoinPromptResponse {
    fn from(prompt: lorebay_core::SpaceJoinPrompt) -> Self {
        Self {
            namespace: prompt.namespace,
            space: prompt.space.into(),
            join_code: prompt.join_code,
            mcp_address: prompt.mcp_address,
            prompt: prompt.prompt,
            connect_message: prompt.connect_message,
            connect_step: prompt.connect_step,
            connect_note: prompt.connect_note,
            connected_tool: prompt.connected_tool,
            last_named_tool: prompt.last_named_tool,
            connected_tools: None,
            plugin_request: None,
            recent_plugin_request: None,
        }
    }
}

#[derive(Clone, Debug, serde::Deserialize, utoipa::IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct JoinPromptQuery {
    tool: Option<String>,
    /// Give the connect step even when the tool is already connected.
    #[param(required = false)]
    #[serde(default)]
    connect_step: bool,
    /// False leaves the person's last named tool as it was.
    keep_tool: Option<bool>,
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/spaces/{space}/join-prompt",operation_id="get_join_prompt",params(JoinPromptQuery,("namespace"=String,Path,description="The namespace's slug or ID"),("space"=String,Path)),responses((status=200,body=JoinPromptResponse),(status=403,description="caller.person_only",body=ProblemDocument),(status=422,description="validation.failed",body=ProblemDocument)))]
pub(crate) async fn join_prompt<S: WebApiState>(
    State(state): State<S>,
    ApiQuery(query): ApiQuery<JoinPromptQuery>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    language: Option<Extension<RequestLanguage>>,
) -> Result<(HeaderMap, Json<JoinPromptResponse>), ApiProblem> {
    caller.person()?;
    let language = join_prompt_language(language);
    let live_tools = live_tools(&state, &caller).await?;
    let named = lorebay_core::get_space_join_prompt_for_tool(
        state.library(),
        &caller,
        &path.space,
        query.request(language.locale()),
        &live_tools,
    )
    .await;
    let mut prompt: JoinPromptResponse = match named {
        // A page with no tool to preset still shows the prompt.
        Err(AgentMembershipError::InvalidTool)
            if query.tool.is_none() && caller.channel == Some(ActorChannel::Web) =>
        {
            lorebay_core::get_space_join_prompt(state.library(), &caller, &path.space).await?
        }
        named => named?,
    }
    .into();
    if caller.channel == Some(ActorChannel::Web) {
        prompt.connected_tools = Some(live_tools);
    }
    let (plugin_request, recent_plugin_request) = offered_plugin_requests(
        &state,
        &caller,
        prompt.connected_tool.as_deref(),
        prompt.connected_tools.as_deref(),
    )
    .await?;
    prompt.plugin_request = plugin_request;
    prompt.recent_plugin_request = recent_plugin_request;
    let mut headers = HeaderMap::new();
    language.apply(&mut headers);
    Ok((headers, Json(prompt)))
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountJoinPromptResponse {
    namespace: NamespaceIdentity,
    mcp_address: String,
    /// The prompt for a connected tool to make a space; null for someone who may not.
    prompt: Option<String>,
    /// The same as a message for Claude Code, Codex or Antigravity; null for every other tool.
    connect_message: Option<String>,
    connect_step: Option<String>,
    /// The server's connection note, when available for the web session.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    connect_note: Option<String>,
    connected_tool: Option<String>,
    /// The tool the person last named here.
    last_named_tool: Option<String>,
    /// Every live tool the person has connected, most recent first; web answers only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    connected_tools: Option<Vec<String>>,
    /// The request a person copies into Claude Code or Codex, while Lorebay suggests the plugin there.
    plugin_request: Option<String>,
    /// The request for `connected_tools[0]` when `connected_tool` names a different tool; web answers only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    recent_plugin_request: Option<String>,
    /// Whether the person is in any space of the namespace.
    in_space: bool,
}

impl From<lorebay_core::AccountJoinPrompt> for AccountJoinPromptResponse {
    fn from(prompt: lorebay_core::AccountJoinPrompt) -> Self {
        Self {
            namespace: prompt.namespace,
            mcp_address: prompt.mcp_address,
            prompt: prompt.prompt,
            connect_message: prompt.connect_message,
            connect_step: prompt.connect_step,
            connect_note: prompt.connect_note,
            connected_tool: prompt.connected_tool,
            last_named_tool: prompt.last_named_tool,
            connected_tools: None,
            plugin_request: None,
            recent_plugin_request: None,
            in_space: prompt.in_space,
        }
    }
}

impl JoinPromptQuery {
    fn request(&self, locale: Locale) -> JoinPromptRequest<'_> {
        JoinPromptRequest::builder()
            .tool(self.tool.as_deref())
            .locale(locale)
            .connect_step(if self.connect_step {
                ConnectStep::Always
            } else {
                ConnectStep::UnlessLive
            })
            .naming(if self.keep_tool == Some(false) {
                ToolNaming::Look
            } else {
                ToolNaming::Keep
            })
            .build()
    }
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/join-prompt",operation_id="get_account_join_prompt",params(JoinPromptQuery,("namespace"=String,Path,description="The namespace's slug or ID")),responses((status=200,body=AccountJoinPromptResponse),(status=403,description="caller.person_only",body=ProblemDocument),(status=422,description="validation.failed",body=ProblemDocument)))]
pub(crate) async fn account_join_prompt<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiQuery(query): ApiQuery<JoinPromptQuery>,
    language: Option<Extension<RequestLanguage>>,
) -> Result<(HeaderMap, Json<AccountJoinPromptResponse>), ApiProblem> {
    let language = join_prompt_language(language);
    let is_web = caller.channel == Some(ActorChannel::Web);
    let seen = OnceLock::new();
    let live_tools = async {
        let tools = state
            .live_agent_tools(&caller.tenant_id, caller.person_id())
            .await?;
        if is_web {
            let _ = seen.set(tools.clone());
        }
        Ok(tools)
    };
    let mut prompt: AccountJoinPromptResponse = lorebay_core::get_account_join_prompt(
        state.library(),
        &caller,
        query.request(language.locale()),
        live_tools,
    )
    .await?
    .into();
    prompt.connected_tools = seen.into_inner();
    let (plugin_request, recent_plugin_request) = offered_plugin_requests(
        &state,
        &caller,
        prompt.connected_tool.as_deref(),
        prompt.connected_tools.as_deref(),
    )
    .await?;
    prompt.plugin_request = plugin_request;
    prompt.recent_plugin_request = recent_plugin_request;
    let mut headers = HeaderMap::new();
    language.apply(&mut headers);
    Ok((headers, Json(prompt)))
}

pub(crate) fn join_prompt_language(
    language: Option<Extension<RequestLanguage>>,
) -> RequestLanguage {
    language.map_or_else(
        || RequestLanguage::builder().asked(None).build(),
        |Extension(language)| language,
    )
}

async fn offered_plugin_requests<S: WebApiState>(
    state: &S,
    caller: &Caller,
    connected_tool: Option<&str>,
    connected_tools: Option<&[String]>,
) -> Result<(Option<String>, Option<String>), ApiProblem> {
    let plugin = offered_plugin_request(state, caller, connected_tool).await?;
    let recent_tool = connected_tools
        .and_then(|tools| tools.first())
        .map(String::as_str)
        .filter(|tool| Some(*tool) != connected_tool);
    let recent = match recent_tool {
        Some(tool) => offered_plugin_request(state, caller, Some(tool)).await?,
        None => None,
    };
    Ok((plugin, recent))
}

/// The request a page offers where the connected tool hasn't run the plugin.
async fn offered_plugin_request<S: WebApiState>(
    state: &S,
    caller: &Caller,
    connected_tool: Option<&str>,
) -> Result<Option<String>, ApiProblem> {
    let Some(tool) = connected_tool.filter(|tool| lorebay_core::has_plugin(tool)) else {
        return Ok(None);
    };
    let suggested = state
        .plugin_suggested(&caller.tenant_id, caller.person_id(), tool)
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()))?;
    let source_ref = &state.library().settings().source_ref;
    Ok(suggested.then(|| lorebay_core::plugin_request(tool, source_ref)))
}

async fn live_tools<S: WebApiState>(state: &S, caller: &Caller) -> Result<Vec<String>, ApiProblem> {
    state
        .live_agent_tools(&caller.tenant_id, caller.person_id())
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()))
}

#[utoipa::path(post,path="/v1/namespaces/{namespace}/spaces/{space}/rotate-join-code",operation_id="rotate_join_code",params(("namespace"=String,Path,description="The namespace's slug or ID"),("space"=String,Path)),responses((status = 409, description = "space.held", body = ProblemDocument, content_type = "application/problem+json"),(status=503,description="idempotency.in_progress",body=ProblemDocument,headers(("Retry-After"=u64,description="Seconds before retrying"))),(status=422,description="idempotency.key_reused; idempotency.key_expired",body=ProblemDocument),(status=200,body=WriteResult<JoinPromptResponse>),(status=202,description="An agent's call raises an Approval for its person",body=ControlWaitingResponse)))]
pub(crate) async fn rotate_join_code<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
) -> Result<Response, ApiProblem> {
    if caller.is_agent() {
        let route = (path.space.as_str(), key, ROTATE_ROUTE);
        return ask_for_change(
            state.library(),
            &caller,
            ("POST", Some(route.0), route.1, route.2),
            Vec::new(),
            ("rotate_join_code", json!({})),
        )
        .await
        .map_err(ApiProblem::from);
    }
    let space = if key.is_some() {
        resolve_write_space(
            state.library(),
            &caller,
            &path.space,
            WriteOperation::RotateJoinCode,
        )
        .await?
    } else {
        path.space.clone()
    };
    let call = (
        "POST",
        ROTATE_ROUTE,
        if key.is_some() {
            vec![Uuid::parse_str(&space).map_err(anyhow::Error::from)?]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, None::<&()>)?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RotateJoinCode,
        target: CallTarget::Space(&space),
    };
    write_once(state.library(), call, async |write| {
        let id = lorebay_core::rotate_space_join_code_in(write, &caller, &space).await?;
        Ok::<_, ApiProblem>((
            (),
            RecordedOutcome {
                status: 200_u16,
                result_ids: vec![id],
                erasure_entry_id: None,
            },
        ))
    })
    .await?;
    let prompt = lorebay_core::get_space_join_prompt(state.library(), &caller, &space).await?;
    Ok(Json(WriteResult::done(JoinPromptResponse::from(prompt))).into_response())
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces",
    operation_id = "create_space",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
    ),
    request_body = CreateSpaceRequest,
    responses(
        (status = 201, body = WriteResult<CreatedSpaceResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.disconnected; space.sponsor_removed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.slug_taken", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    RecoveryCaller(caller, notice): RecoveryCaller,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<CreateSpaceRequest>,
) -> Result<CreateAnswer, ApiProblem> {
    let call = ("POST", SPACES_ROUTE, vec![]);
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::CreateSpace,
        target: CallTarget::None,
    };
    if caller.is_agent() {
        let notice = notice.map(|notice| notice.sentence);
        return create_as_agent(&state, &caller, request, keyed, notice.as_deref())
            .await
            .map_err(|error| error.with_departure(notice.as_deref()));
    }
    let input = request.try_into()?;
    caller.person()?;
    let space = match write_once(state.library(), call, async |write| {
        let space = create_space_as_owner_in(write, &caller, input).await?;
        let outcome = RecordedOutcome {
            status: 201_u16,
            result_ids: vec![Uuid::parse_str(&space.id).map_err(anyhow::Error::from)?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((space, outcome))
    })
    .await?
    {
        Written::First(space) => space,
        Written::Repeated(outcome) => {
            read_space(state.library(), &caller, &outcome.result_ids[0].to_string()).await?
        }
    };
    created(space, (None, None), None, None)
}

async fn create_as_agent<S: WebApiState>(
    state: &S,
    caller: &Caller,
    request: CreateSpaceRequest,
    keyed: Option<KeyedWrite>,
    notice: Option<&str>,
) -> Result<CreateAnswer, ApiProblem> {
    let refused: Vec<InvalidField> = [
        ("agent_ok", request.agent_ok.is_some()),
        ("agent_role", request.agent_role.is_some()),
    ]
    .into_iter()
    .filter(|(_, sent)| *sent)
    .map(|(field, _)| {
        #[expect(
            clippy::disallowed_methods,
            reason = "only an agent reads this refusal"
        )]
        let detail = Message::verbatim("An agent's create takes name, slug and visibility.");
        InvalidField::builder()
            .field(field)
            .code("invalid")
            .detail(detail)
            .build()
    })
    .collect();
    if !refused.is_empty() {
        return Err(validation_failed(refused).into());
    }
    let (created_space, session_start) = state
        .create_space_as_agent(caller, agent_input(request)?, keyed)
        .await
        .map_err(|problem| ApiProblem::from(*problem))?;
    created(
        created_space.space,
        (Some(created_space.address), Some(created_space.existing)),
        Some(session_start),
        notice.map(str::to_owned),
    )
}

fn created(
    space: Space,
    (address, existing): (Option<String>, Option<bool>),
    session_start: Option<Value>,
    notice: Option<String>,
) -> Result<CreateAnswer, ApiProblem> {
    let response = CreatedSpaceResponse::builder()
        .space(SpaceResponse::try_from(space)?)
        .address(address)
        .session_start(session_start)
        .existing(existing)
        .notice(notice)
        .build();
    Ok((StatusCode::CREATED, Json(WriteResult::done(response))))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces",
    operation_id = "list_spaces",
    description = "Lists memberships followed by outside spaces. Cursors are bound to the caller, namespace, view, words and visibility.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ListSpacesQuery,
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<ListedSpaceResponse>),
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
    page: PageQuery,
    ApiQuery(query): ApiQuery<ListSpacesQuery>,
) -> Result<Json<Page<ListedSpaceResponse>>, ApiProblem> {
    let q = query
        .q
        .map(TaskKeyword::try_from)
        .transpose()
        .map_err(|error| text_problem("q", error))?;
    let visibility = query
        .visibility
        .as_deref()
        .map(SpaceVisibility::try_from)
        .transpose()?;
    let page = list_spaces_filtered(
        state.library(),
        &caller,
        page_options(&page),
        q.as_ref(),
        (query.view, visibility),
    )
    .await?;
    Ok(Json(api_page::<ListedSpace, ListedSpaceResponse>(page)?))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}",
    operation_id = "get_space",
    description = "Returns a membership, a joinable Open summary or an identity found through Reach.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    responses(
        (status = 200, body = ListedSpaceResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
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
) -> Result<Json<ListedSpaceResponse>, ApiProblem> {
    let space = get_space_with_reach(state.library(), &caller, &path.space).await?;
    Ok(Json(space.try_into()?))
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct JoinAsOwnerRequest {
    #[serde(default)]
    confirm: bool,
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/join-as-owner",
    operation_id = "join_space_as_owner",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = JoinAsOwnerRequest,
    responses(
        (status = 200, description = "Raised to Owner or already an Owner", body = WriteResult<SpaceMemberResponse>),
        (status = 201, description = "Joined as an Owner", body = WriteResult<SpaceMemberResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed with join preview; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn join_as_owner<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<JoinAsOwnerRequest>,
) -> Result<(StatusCode, Json<WriteResult<SpaceMemberResponse>>), ApiProblem> {
    let (library, reference) = (state.library(), path.space.as_str());
    let operation = WriteOperation::JoinSpaceAsOwner;
    let (space, ids) = if key.is_some() {
        let space = resolve_reach_space(library, &caller, reference).await?;
        let id = Uuid::parse_str(&space).map_err(anyhow::Error::from)?;
        (space, vec![id])
    } else {
        (reference.to_owned(), Vec::new())
    };
    let keyed = keyed_write(
        &caller,
        key,
        ("POST", JOIN_AS_OWNER_ROUTE, ids),
        Some(&request),
    )?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::Space(&space),
    };
    let written = write_once(library, call, async |write| {
        let result = join_space_as_owner_in(write, &caller, &space, request.confirm).await?;
        let status = if result.joined {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        };
        let person_id = Uuid::parse_str(caller.person_id()).map_err(anyhow::Error::from)?;
        let outcome = member_outcome(key, status.as_u16(), &space, person_id)?;
        Ok::<_, ApiProblem>(((status, result.member), outcome))
    })
    .await?;
    let (status, member) = match written {
        Written::First(result) => result,
        Written::Repeated(outcome) => repeat_member(library, &caller, &outcome).await?,
    };
    Ok((status, Json(WriteResult::done(member.into()))))
}

#[utoipa::path(
    patch,
    path = "/v1/namespaces/{namespace}/spaces/{space}",
    operation_id = "change_space",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = ChangeSpaceRequest,
    responses(
        (status = 200, body = WriteResult<SpaceResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 202, description = "An agent's call raises an Approval for its person", body = ControlWaitingResponse),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.name_changed; space.slug_taken; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ChangeSpaceRequest>,
) -> Result<Response, ApiProblem> {
    if caller.is_agent() {
        return ask_space_change(state.library(), &caller, (&path.space, key), &request).await;
    }
    let changes = request.clone().try_into()?;
    let space = if key.is_some() {
        resolve_write_space(
            state.library(),
            &caller,
            &path.space,
            WriteOperation::ChangeSpace,
        )
        .await?
    } else {
        path.space.clone()
    };
    let call = (
        "PATCH",
        SPACE_ROUTE,
        if key.is_some() {
            vec![Uuid::parse_str(&space).map_err(anyhow::Error::from)?]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ChangeSpace,
        target: CallTarget::Space(&space),
    };
    let space = match write_once(state.library(), call, async |write| {
        let space = change_space(write, &caller, &space, changes).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![Uuid::parse_str(&space.id).map_err(anyhow::Error::from)?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((space, outcome))
    })
    .await?
    {
        Written::First(space) => space,
        Written::Repeated(outcome) => {
            read_space(state.library(), &caller, &outcome.result_ids[0].to_string()).await?
        }
    };
    Ok(Json(WriteResult::done(SpaceResponse::try_from(space)?)).into_response())
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ArchiveSpaceRequest {
    #[serde(default)]
    #[builder(default = false)]
    confirm: bool,
    /// The `confirmation` value returned by the archive preview.
    #[builder(default = None)]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    confirmation: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ArchivePreviewRecord {
    agents_disconnected: u64,
    tasks_canceled: u64,
    planned_tasks_returned: u64,
    requests_withdrawn: u64,
    goals_frozen: u64,
    agents: Vec<ArchivedAgent>,
    goals: Vec<FrozenGoal>,
}

impl From<ArchivePreview> for ArchivePreviewRecord {
    fn from(preview: ArchivePreview) -> Self {
        Self {
            agents_disconnected: preview.agents_disconnected,
            tasks_canceled: preview.tasks_canceled,
            planned_tasks_returned: preview.planned_tasks_returned,
            requests_withdrawn: preview.requests_withdrawn,
            goals_frozen: preview.goals_frozen,
            agents: preview.agents,
            goals: preview.goals,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ArchiveHostLine {
    kind: String,
    line: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
#[expect(dead_code, reason = "OpenAPI schema only; Host emits host_line")]
pub(crate) enum ArchivePreviewItem {
    HostLine(ArchiveHostLine),
    Record(ArchivePreviewRecord),
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ArchiveConfirmProblem {
    #[serde(rename = "type")]
    kind: String,
    title: String,
    status: u16,
    code: String,
    detail: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    errors: Vec<InvalidFieldDocument>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exit_code: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    preview: Option<Vec<ArchivePreviewItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    confirmation: Option<String>,
}

async fn ask_space_change(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    (space, key): (&str, Option<IdempotencyKey>),
    request: &ChangeSpaceRequest,
) -> Result<Response, ApiProblem> {
    if request.expected_name.is_some() {
        #[expect(
            clippy::disallowed_methods,
            reason = "only an agent reads this refusal"
        )]
        let detail = Message::verbatim("Agents cannot send expected_name.");
        return Err(ApiProblem::invalid("expected_name", "unsupported", detail));
    }
    let route = (space, key, SPACE_ROUTE);
    let arguments = serde_json::to_value(request).map_err(anyhow::Error::from)?;
    ask_for_change(
        library,
        caller,
        ("PATCH", Some(route.0), route.1, route.2),
        Vec::new(),
        ("change_space", arguments),
    )
    .await
    .map_err(ApiProblem::from)
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/archive", operation_id = "archive_space",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path)), request_body = ArchiveSpaceRequest,
    responses((status = 200, body = WriteResult<SpaceResponse>),
        (status = 202, description = "An agent's call asks its person to archive the space; confirm is ignored", body = ControlWaitingResponse),
        (status = 403, description = "access.role_not_allowed: an agent's person isn't an Owner", body = ProblemDocument), (status = 404, body = ProblemDocument),
        (status = 409, description = "request.preview_changed; space.archived: an agent's ask for an archived space", body = ProblemDocument),
        (status = 422, description = "validation.failed, with the preview when confirm is false; idempotency.key_reused; idempotency.key_expired", body = ArchiveConfirmProblem, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 501, description = "server.feature_unsupported: no approval page for an agent's ask", body = ProblemDocument),
        (status = 503, body = ProblemDocument, headers(("Retry-After" = u64, description = "Seconds before retrying"))))) ]
pub(crate) async fn archive<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ArchiveSpaceRequest>,
) -> Result<Response, ApiProblem> {
    if caller.is_agent() {
        let ask = (path.space.as_str(), key, ARCHIVE_ROUTE);
        return ask_for_change(
            state.library(),
            &caller,
            ("POST", Some(ask.0), ask.1, ask.2),
            Vec::new(),
            ("archive_space", json!({})),
        )
        .await
        .map_err(ApiProblem::from);
    }
    write_space_state(state.library(), &caller, &path.space, key, Some(request))
        .await
        .map(IntoResponse::into_response)
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/restore", operation_id = "restore_space",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path)),
    responses((status = 200, body = WriteResult<SpaceResponse>),
        (status = 403, body = ProblemDocument), (status = 404, body = ProblemDocument),
        (status = 409, description = "space.held", body = ProblemDocument, content_type = "application/problem+json"), (status = 422, body = ProblemDocument),
        (status = 503, body = ProblemDocument, headers(("Retry-After" = u64, description = "Seconds before retrying"))))) ]
pub(crate) async fn restore<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
) -> Result<Json<WriteResult<SpaceResponse>>, ApiProblem> {
    write_space_state(state.library(), &caller, &path.space, key, None).await
}

async fn write_space_state(
    state: &lorebay_core::LibraryState,
    caller: &lorebay_core::Caller,
    target: &str,
    key: Option<IdempotencyKey>,
    request: Option<ArchiveSpaceRequest>,
) -> Result<Json<WriteResult<SpaceResponse>>, ApiProblem> {
    let (operation, route) = if request.is_some() {
        (WriteOperation::ArchiveSpace, ARCHIVE_ROUTE)
    } else {
        (WriteOperation::RestoreSpace, RESTORE_ROUTE)
    };
    let (space, ids) = if key.is_some() {
        let space = resolve_write_space(state, caller, target, operation).await?;
        let id = Uuid::parse_str(&space).map_err(anyhow::Error::from)?;
        (space, vec![id])
    } else {
        (target.to_owned(), Vec::new())
    };
    let keyed = keyed_write(caller, key, ("POST", route, ids), request.as_ref())?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::Space(&space),
    };
    let result = write_once(state, call, async |write| {
        let result = match request {
            Some(request) => {
                let confirmation =
                    RemovalConfirmation::from_wire(Some(request.confirm), request.confirmation);
                lorebay_core::archive_space_in(write, caller, &space, confirmation).await?
            }
            None => lorebay_core::restore_space_in(write, caller, &space).await?,
        };
        let id = Uuid::parse_str(&result.id).map_err(anyhow::Error::from)?;
        Ok::<_, ApiProblem>((
            result,
            RecordedOutcome {
                status: 200,
                result_ids: vec![id],
                erasure_entry_id: None,
            },
        ))
    })
    .await?;
    let space = match result {
        Written::First(space) => space,
        Written::Repeated(recorded) => {
            read_space(state, caller, &recorded.result_ids[0].to_string()).await?
        }
    };
    Ok(Json(WriteResult::done(space.try_into()?)))
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteSpaceRequest {
    #[serde(default)]
    #[builder(default = false)]
    confirm: bool,
    #[builder(default = None)]
    name: Option<String>,
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/spaces/{space}",
    operation_id = "delete_space",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = DeleteSpaceRequest,
    responses(
        (status = 200, body = OutcomeResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.not_archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn remove<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<DeleteSpaceRequest>,
) -> Result<Json<OutcomeResponse>, ApiProblem> {
    let state = state.library();
    let operation = WriteOperation::DeleteSpace;
    let (space, ids) = if key.is_some() {
        let space = resolve_write_space(state, &caller, &path.space, operation).await?;
        let id = Uuid::parse_str(&space).map_err(anyhow::Error::from)?;
        (space, vec![id])
    } else {
        (path.space, Vec::new())
    };
    let keyed = keyed_write(&caller, key, ("DELETE", SPACE_ROUTE, ids), Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::Space(&space),
    };
    write_once(state, call, async |write| {
        let id = lorebay_core::delete_space_in(
            write,
            &caller,
            &space,
            request.confirm,
            request.name.as_deref(),
        )
        .await?;
        Ok::<_, ApiProblem>((
            (),
            RecordedOutcome {
                status: 200,
                result_ids: vec![id],
                erasure_entry_id: None,
            },
        ))
    })
    .await?;
    Ok(Json(OutcomeResponse::done()))
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/archive",
            post(archive::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/restore",
            post(restore::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/agents/{agent}",
            delete(remove_agent::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/join-as-owner",
            post(join_as_owner::<S>),
        )
        .route(
            "/namespaces/{namespace}/join-prompt",
            get(account_join_prompt::<S>),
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
            get(read::<S>).patch(change::<S>).delete(remove::<S>),
        )
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSpacePath {
    space: String,
    agent: String,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoveAgentRequest {
    sponsor: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    confirm: Option<bool>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentEffectsResponse {
    spaces: u64,
    working_tasks: u64,
    planned_assignments: u64,
    requests: u64,
    released_goals: u64,
    canceled_task_keys: Vec<AgentEffectKeyResponse>,
    returned_task_keys: Vec<AgentEffectKeyResponse>,
    withdrawn_request_keys: Vec<AgentEffectKeyResponse>,
    released_goal_keys: Vec<AgentEffectKeyResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentEffectKeyResponse {
    space_id: String,
    key: String,
    /// The task's, request's or goal's title; given only where the caller may read it.
    title: String,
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

impl From<AgentDepartureKey> for AgentEffectKeyResponse {
    fn from(value: AgentDepartureKey) -> Self {
        Self {
            space_id: value.space_id,
            key: value.key,
            title: value.title,
        }
    }
}

impl From<AgentDeparture> for AgentEffectsResponse {
    fn from(effects: AgentDeparture) -> Self {
        Self {
            spaces: effects.spaces,
            working_tasks: effects.working_tasks,
            planned_assignments: effects.planned_assignments,
            requests: effects.requests,
            released_goals: effects.released_goals,
            canceled_task_keys: effects
                .canceled_task_keys
                .into_iter()
                .map(Into::into)
                .collect(),
            returned_task_keys: effects
                .returned_task_keys
                .into_iter()
                .map(Into::into)
                .collect(),
            withdrawn_request_keys: effects
                .withdrawn_request_keys
                .into_iter()
                .map(Into::into)
                .collect(),
            released_goal_keys: effects
                .released_goal_keys
                .into_iter()
                .map(Into::into)
                .collect(),
        }
    }
}

#[utoipa::path(delete,path="/v1/namespaces/{namespace}/spaces/{space}/agents/{agent}",operation_id="remove_agent",params(("namespace"=String,Path,description="The namespace's slug or ID"),("space"=String,Path),("agent"=String,Path)),request_body=RemoveAgentRequest,responses((status = 409, description = "space.held", body = ProblemDocument, content_type = "application/problem+json"),(status=503,description="idempotency.in_progress",body=ProblemDocument,headers(("Retry-After"=u64,description="Seconds before retrying"))),(status=422,description="idempotency.key_reused; idempotency.key_expired",body=ProblemDocument),(status=200,body=RemoveAgentResponse),(status=202,description="An agent asks its person to approve; nothing changes yet")))]
pub(crate) async fn remove_agent<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<AgentSpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<RemoveAgentRequest>,
) -> Result<Response, ApiProblem> {
    if caller.is_agent() {
        let mut arguments = serde_json::to_value(&request).map_err(anyhow::Error::from)?;
        arguments["agent"] = json!(path.agent);
        return ask_for_change(
            state.library(),
            &caller,
            ("DELETE", Some(path.space.as_str()), key, REMOVE_AGENT_ROUTE),
            Vec::new(),
            ("remove_agent", arguments),
        )
        .await
        .map_err(ApiProblem::from);
    }
    remove_agent_as_person(state.library(), &caller, (&path, key), request).await
}

async fn remove_agent_as_person(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    (path, key): (&AgentSpacePath, Option<IdempotencyKey>),
    request: RemoveAgentRequest,
) -> Result<Response, ApiProblem> {
    let space = if key.is_some() {
        lorebay_core::read_agent_removal_space(
            library,
            caller,
            &path.space,
            &path.agent,
            request.sponsor.as_deref(),
        )
        .await?
        .id
    } else {
        path.space.clone()
    };
    let call = (
        "DELETE",
        REMOVE_AGENT_ROUTE,
        if key.is_some() {
            vec![
                Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&path.agent).map_err(|_| ApiProblem::not_found())?,
            ]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(
        caller,
        key,
        call,
        Some(&json!({"confirm": request.confirm.unwrap_or_default(), "sponsor": request.sponsor})),
    )?;
    let result = lorebay_core::remove_agent_for_sponsor_keyed(
        library,
        caller,
        &space,
        lorebay_core::RemoveAgentInput::builder()
            .agent(path.agent.clone())
            .sponsor(request.sponsor)
            .confirm(request.confirm.unwrap_or_default())
            .build(),
        keyed.as_ref(),
    )
    .await?;
    let effects = lorebay_core::readable_agent_departure(library, caller, result.effects).await?;
    Ok(Json(RemoveAgentResponse {
        outcome: result.outcome,
        agent: AgentIdentityResponse {
            id: result.agent.id,
            name: result.agent.name,
        },
        space: result.space.into(),
        effects: effects.into(),
    })
    .into_response())
}

const SPACES_ROUTE: &str = "/v1/namespaces/{namespace}/spaces";
const SPACE_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}";
const JOIN_AS_OWNER_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/join-as-owner";
const ARCHIVE_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/archive";
const RESTORE_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/restore";
const ROTATE_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/rotate-join-code";
const REMOVE_AGENT_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/agents/{agent}";
