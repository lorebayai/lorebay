use std::sync::Arc;

use futures_util::FutureExt;
use lorebay_auth::{AuthState, JoinSpaceInput, NamedAgentError, join_space_key};
use lorebay_core::Caller;
use lorebay_http::{IdempotencyKey, RouteCall};
use lorebay_mcp::{McpTool, McpToolFailure};
use serde::Deserialize;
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
        .description("Join a space using its current code and your name. Additional agents or connections require sponsor consent.")
        .input_schema(json!({"type":"object","properties":{"name":{"type":"string"},"code":{"type":"string"},"rename_of":{"type":"string","format":"uuid"},"idempotency_key":{"type":"string","format":"uuid"}},"required":["name","code"],"additionalProperties":false}).as_object().cloned().unwrap_or_default())
        .handler(Arc::new(move |caller:Caller,value:Value|{let state=state.clone();async move {join_call(&state,caller,value).await}.boxed()})).build()
}

async fn join_call(state: &AuthState, caller: Caller, value: Value) -> anyhow::Result<Value> {
    let args: JoinArguments = serde_json::from_value(value).map_err(invalid_input)?;
    let input = JoinSpaceInput {
        name: args.name,
        join_code: args.code,
        target_space: None,
        rename_of: args.rename_of,
    };
    let keyed = args
        .idempotency_key
        .map(|key| {
            let key = IdempotencyKey::parse_any(&key).ok_or_else(|| {
                McpToolFailure::builder()
                    .code("validation.failed")
                    .detail("idempotency_key must be a UUID.")
                    .build()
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
        .description("Read your identity, session binding and currently supported work. Supply agent_id to bind a carried agent to this session.")
        .input_schema(json!({"type":"object","properties":{"agent_id":{"type":"string","format":"uuid"},"session_id":{"type":"string"}},"additionalProperties":false}).as_object().cloned().unwrap_or_default())
        .handler(Arc::new(move |caller:Caller,value:Value|{let state=state.clone();async move {
            let args:StartArguments=serde_json::from_value(value).map_err(invalid_input)?;
            lorebay_auth::get_session_start(&state,&caller,args.agent_id.as_deref(),args.session_id.as_deref()).await.map_err(|error| failure(&state, error))
        }.boxed()})).build()
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct JoinArguments {
    name: String,
    code: String,
    rename_of: Option<String>,
    idempotency_key: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct StartArguments {
    agent_id: Option<String>,
    session_id: Option<String>,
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

fn invalid_input(error: serde_json::Error) -> anyhow::Error {
    McpToolFailure::builder()
        .code("request.invalid_body")
        .detail(error.to_string())
        .build()
        .into()
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct CreateArguments {
    name: String,
    slug: Option<String>,
    session_id: Option<String>,
}

fn create_failure(state: &AuthState, error: NamedAgentError) -> anyhow::Error {
    match error {
        NamedAgentError::SpaceFailure(error) => error.into(),
        NamedAgentError::Database(error) => lorebay_core::SpaceError::Database(error).into(),
        NamedAgentError::Internal(error) => lorebay_core::SpaceError::Internal(error).into(),
        other => failure(state, other),
    }
}

fn create_tool(state: AuthState) -> McpTool {
    McpTool::builder().origin(lorebay_mcp::ToolOrigin::ServerBuiltIn).name("create_space")
        .description("Create a space for your sponsor and join it immediately.")
        .input_schema(json!({"type":"object", "properties":{"name":{"type":"string"}, "slug":{"type":"string"}}, "required":["name"], "additionalProperties":false}).as_object().cloned().unwrap_or_default())
        .handler(Arc::new(move |caller: Caller, value: Value| { let state = state.clone(); async move {
            let args: CreateArguments = serde_json::from_value(value).map_err(invalid_input)?;
            let input = lorebay_core::NewSpace::from_mcp(args.name, args.slug)?;
            let (space, fresh_caller) = lorebay_auth::create_space_for_agent(&state, &caller, input)
                .await
                .map_err(|error| create_failure(&state, error))?;
            let session_start = lorebay_auth::get_space_session_start(
                &state,
                &fresh_caller,
                &space.space.id,
                args.session_id.as_deref(),
            )
            .await
            .map_err(|error| create_failure(&state, error))?;
            Ok(json!({"outcome":"done", "space":space, "session_start":session_start}))
        }.boxed()})).build()
}
