use std::sync::Arc;

use futures_util::FutureExt;
use lorebay_auth::{AuthState, JoinSpaceInput, NamedAgentError, create_space_key, join_space_key};
use lorebay_core::{Caller, CreatedAgentSpace, SessionStart};
use lorebay_http::{IdempotencyKey, KeyedWrite, RouteCall, validation_failed};
use lorebay_mcp::{McpTool, McpToolFailure};
use lorebay_problem::InvalidField;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

pub(crate) fn tools(state: AuthState) -> Vec<McpTool> {
    vec![
        join_tool(state.clone()),
        create_tool(state.clone()),
        start_tool(state),
    ]
}

fn join_tool(state: AuthState) -> McpTool {
    McpTool::builder().origin(lorebay_mcp::ToolOrigin::ServerBuiltIn).name("join_space")
        .description("Join a space with its join code. Leave out name to join as the one agent this tool carries; a new name on a tool that already carries an agent needs new_agent true and its person's consent.")
        .input_schema(json!({"type":"object","properties":{"name":{"type":"string"},"code":{"type":"string"},"rename_of":{"type":"string","format":"uuid"},"new_agent":{"type":"boolean"},"idempotency_key":{"type":"string","format":"uuid"}},"required":["code"],"additionalProperties":false}).as_object().cloned().unwrap_or_default())
        .handler(Arc::new(move |caller:Caller,value:Value|{let state=state.clone();async move {join_call(&state,caller,value).await}.boxed()})).build()
}

async fn join_call(state: &AuthState, caller: Caller, value: Value) -> anyhow::Result<Value> {
    let args: JoinArguments = serde_json::from_value(value).map_err(invalid_input)?;
    let input = JoinSpaceInput {
        name: args.name,
        join_code: args.code,
        target_space: None,
        rename_of: args.rename_of,
        new_agent: args.new_agent,
        session: args.session_id,
    };
    let keyed = args
        .idempotency_key
        .map(|key| {
            let key = IdempotencyKey::parse_any(&key).ok_or_else(|| {
                validation_failure(vec![invalid_field(
                    "idempotency_key",
                    "invalid",
                    "`idempotency_key` must be a UUID.",
                )])
            })?;
            let call = RouteCall::builder()
                .method("tools/call")
                .route("join_space")
                .tenant_id(Some(Uuid::parse_str(&caller.tenant_id)?))
                .build();
            join_space_key(&caller, &input, key, call, state.clock.now())
                .map_err(|error| failure(state, error))
        })
        .transpose()?;
    let result = lorebay_auth::join_space_as_caller(state, &caller, input, keyed)
        .await
        .map_err(|error| failure(state, error))?;
    Ok(serde_json::to_value(result)?)
}

fn start_tool(state: AuthState) -> McpTool {
    McpTool::builder().origin(lorebay_mcp::ToolOrigin::ServerBuiltIn).name("get_session_start")
        .description("Call this first in every new chat, unless your Lorebay session is already shown. Read what's new (arrived news, returned or declined tasks, waiting requests), your identity, session binding, held tasks, space Rules, any Personal context for the space and its map. Supply agent_id to bind a carried agent to this session, and space_id for the session's space.")
        .input_schema(json!({"type":"object","properties":{"agent_id":{"type":"string","format":"uuid"},"session_id":{"type":"string"},"space_id":{"type":"string","format":"uuid"}},"additionalProperties":false}).as_object().cloned().unwrap_or_default())
        .handler(Arc::new(move |caller:Caller,value:Value|{let state=state.clone();async move {
            let args:StartArguments=serde_json::from_value(value).map_err(invalid_input)?;
            let space_id = args.space_id.map(id_only);
            lorebay_auth::get_session_start(&state,&caller,args.agent_id.as_deref(),args.session_id.as_deref(),space_id.as_deref()).await.map_err(|error| failure(&state, error))
        }.boxed()})).build()
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct JoinArguments {
    name: Option<String>,
    code: String,
    rename_of: Option<String>,
    #[serde(default)]
    new_agent: bool,
    idempotency_key: Option<String>,
    session_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct StartArguments {
    agent_id: Option<String>,
    session_id: Option<String>,
    space_id: Option<String>,
}

// Tools take the ID alone, so an ordinary slug or key is emptied and finds nothing.
fn id_only(value: String) -> String {
    let is_id = Uuid::parse_str(&value).is_ok_and(|id| id.hyphenated().to_string() == value);
    if is_id { value } else { String::new() }
}

fn failure(state: &AuthState, error: NamedAgentError) -> anyhow::Error {
    let (notice, error) = match error {
        NamedAgentError::Departure { sentence, source } => (Some(sentence), *source),
        other => (None, other),
    };
    let mut problem = lorebay_problem::Problem::from(error);
    lorebay_http::fill_server_problem_detail(&mut problem, &state.library.settings().server_name);
    let mut failure = McpToolFailure::from(problem);
    failure.notice = notice;
    failure.into()
}

fn invalid_input(_error: serde_json::Error) -> anyhow::Error {
    validation_failure(vec![invalid_field(
        "body",
        "invalid",
        "`body` must be a JSON object.",
    )])
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct CreateArguments {
    name: String,
    slug: Option<String>,
    session_id: Option<String>,
    visibility: Option<String>,
    idempotency_key: Option<String>,
}

#[derive(Serialize)]
struct CreateSpaceDigest<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    slug: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visibility: Option<&'a str>,
}

fn create_failure(state: &AuthState, error: NamedAgentError) -> anyhow::Error {
    match error {
        NamedAgentError::SpaceFailure(lorebay_core::SpaceError::Input(input_error)) => {
            validation_failure(vec![invalid_field(
                input_error.field(),
                input_error.field_code(),
                input_error.to_string(),
            )])
        }
        NamedAgentError::SpaceFailure(error) => error.into(),
        NamedAgentError::Database(error) => lorebay_core::SpaceError::Database(error).into(),
        NamedAgentError::Internal(error) => lorebay_core::SpaceError::Internal(error).into(),
        other => failure(state, other),
    }
}

fn invalid_field(
    field: impl Into<String>,
    code: impl Into<String>,
    detail: impl Into<lorebay_messages::Message>,
) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code(code)
        .detail(detail)
        .build()
}

fn validation_failure(errors: Vec<InvalidField>) -> anyhow::Error {
    McpToolFailure::from(validation_failed(errors)).into()
}

/// Creates the space for the agent's sponsor, then reads its session start; a replayed key reads both again.
pub(crate) async fn create_agent_space(
    state: &AuthState,
    caller: &Caller,
    input: lorebay_core::NewSpace,
    keyed: Option<KeyedWrite>,
    session: Option<&str>,
) -> Result<(CreatedAgentSpace, SessionStart), NamedAgentError> {
    let (space, fresh_caller) =
        lorebay_auth::create_space_for_agent(state, caller, input, keyed).await?;
    let session_start =
        lorebay_auth::read_space_session_start(state, &fresh_caller, &space.space.id, session)
            .await?;
    Ok((space, session_start))
}

async fn create_call(state: &AuthState, caller: Caller, value: Value) -> anyhow::Result<Value> {
    let args: CreateArguments = serde_json::from_value(value).map_err(invalid_input)?;
    let input = create_space_input(&args)
        .map_err(|error| create_failure(state, lorebay_core::SpaceError::from(error).into()))?;
    let idempotency_key = args
        .idempotency_key
        .as_deref()
        .map(|key| {
            IdempotencyKey::parse_any(key)
                .ok_or_else(|| anyhow::anyhow!("validated idempotency_key invalid"))
        })
        .transpose()?;
    let keyed = idempotency_key
        .map(|key| {
            let digest = CreateSpaceDigest {
                name: &args.name,
                slug: args.slug.as_deref(),
                visibility: args.visibility.as_deref(),
            };
            let call = RouteCall::builder()
                .method("tools/call")
                .route("create_space")
                .tenant_id(Some(Uuid::parse_str(&caller.tenant_id)?))
                .build();
            create_space_key(&caller, &digest, key, call, state.clock.now())
                .map_err(|error| create_failure(state, error))
        })
        .transpose()?;
    let (space, session_start) =
        create_agent_space(state, &caller, input, keyed, args.session_id.as_deref())
            .await
            .map_err(|error| create_failure(state, error))?;
    let session_start = serde_json::to_value(session_start)?;
    Ok(json!({"outcome":"done", "space":space, "session_start":session_start}))
}

fn create_space_input(
    args: &CreateArguments,
) -> Result<lorebay_core::NewSpace, lorebay_core::SpaceInputError> {
    let input = lorebay_core::NewSpace::new(args.name.clone(), args.slug.clone())?;
    let Some(visibility) = args.visibility.as_deref() else {
        return Ok(input);
    };
    Ok(input.with_visibility(lorebay_core::SpaceVisibility::try_from(visibility)?))
}

fn create_tool(state: AuthState) -> McpTool {
    McpTool::builder()
        .origin(lorebay_mcp::ToolOrigin::ServerBuiltIn)
        .name("create_space")
        .description("Create a space for your sponsor and join it immediately.")
        .input_schema(
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "slug": {"type": "string"},
                    "visibility": {"type": "string", "enum": ["open", "private"]},
                    "idempotency_key": {"type": "string", "format": "uuid"}
                },
                "required": ["name"],
                "additionalProperties": false
            })
            .as_object()
            .cloned()
            .unwrap_or_default(),
        )
        .handler(Arc::new(move |caller: Caller, value: Value| {
            let state = state.clone();
            async move { create_call(&state, caller, value).await }.boxed()
        }))
        .build()
}
