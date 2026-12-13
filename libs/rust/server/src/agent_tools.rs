use std::sync::Arc;

use futures_util::FutureExt;
use lorebay_auth::{AuthState, JoinSpaceInput, NamedAgentError, create_space_key, join_space_key};
use lorebay_core::{Caller, TenantKind};
use lorebay_http::{IdempotencyKey, RouteCall};
use lorebay_mcp::{McpTool, McpToolFailure};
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
    failure.notice = notice.filter(|sentence| {
        !sentence.is_empty() && failure.detail != *sentence && !failure.detail.starts_with(sentence)
    });
    failure.into()
}

fn invalid_input(error: serde_json::Error) -> anyhow::Error {
    McpToolFailure::builder()
        .code("request.invalid_body")
        .detail(error.to_string())
        .build()
        .into()
}

#[derive(Clone, Debug)]
struct CreateArguments {
    name: String,
    slug: Option<String>,
    session_id: Option<String>,
    visibility: Option<String>,
    idempotency_key: Option<IdempotencyKey>,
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
            validation_error(
                input_error.field(),
                input_error.field_code(),
                input_error.to_string(),
            )
        }
        NamedAgentError::SpaceFailure(error) => error.into(),
        NamedAgentError::Database(error) => lorebay_core::SpaceError::Database(error).into(),
        NamedAgentError::Internal(error) => lorebay_core::SpaceError::Internal(error).into(),
        other => failure(state, other),
    }
}

fn validation_error(
    field: impl Into<String>,
    code: impl Into<String>,
    detail: impl Into<String>,
) -> anyhow::Error {
    let detail = detail.into();
    McpToolFailure::builder()
        .code("validation.failed")
        .detail(detail.clone())
        .errors(vec![
            lorebay_problem::InvalidField::builder()
                .field(field)
                .code(code)
                .detail(detail)
                .build(),
        ])
        .build()
        .into()
}

fn parse_create_arguments(value: Value) -> anyhow::Result<CreateArguments> {
    let Value::Object(mut map) = value else {
        return Err(validation_error(
            "body",
            "invalid",
            "Expected a JSON object.",
        ));
    };
    if let Some(unknown) = map.keys().find(|key| {
        !matches!(
            key.as_str(),
            "name" | "slug" | "session_id" | "visibility" | "idempotency_key"
        )
    }) {
        return Err(validation_error(
            unknown.clone(),
            "invalid",
            format!("Unknown argument `{unknown}`."),
        ));
    }
    let name = match map.remove("name") {
        None | Some(Value::Null) => {
            return Err(validation_error(
                "name",
                "required",
                "Provide a space name.",
            ));
        }
        Some(Value::String(name)) => name,
        Some(_) => {
            return Err(validation_error(
                "name",
                "invalid",
                "name must be a string.",
            ));
        }
    };
    let slug = optional_string(&mut map, "slug")?;
    let session_id = optional_string(&mut map, "session_id")?;
    let visibility = optional_string(&mut map, "visibility")?;
    let idempotency_key = parse_idempotency_key(map.remove("idempotency_key"))?;
    Ok(CreateArguments {
        name,
        slug,
        session_id,
        visibility,
        idempotency_key,
    })
}

fn parse_idempotency_key(value: Option<Value>) -> anyhow::Result<Option<IdempotencyKey>> {
    value
        .map(|value| {
            value
                .as_str()
                .and_then(IdempotencyKey::parse_any)
                .ok_or_else(|| {
                    validation_error(
                        "idempotency_key",
                        "invalid",
                        "`idempotency_key` must be a UUID.",
                    )
                })
        })
        .transpose()
}

fn optional_string(
    map: &mut serde_json::Map<String, Value>,
    field: &'static str,
) -> anyhow::Result<Option<String>> {
    match map.remove(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => Err(validation_error(
            field,
            "invalid",
            format!("{field} must be a string."),
        )),
    }
}

fn check_create_visibility(caller: &Caller, visibility: Option<&str>) -> anyhow::Result<()> {
    let Some(vis) = visibility else {
        return Ok(());
    };
    if caller.tenant_kind == TenantKind::Personal {
        return Err(validation_error(
            "visibility",
            "invalid",
            "Spaces in a Personal namespace don't have visibility.",
        ));
    }
    if !matches!(vis, "open" | "private") {
        return Err(validation_error(
            "visibility",
            "invalid",
            "visibility must be open or private.",
        ));
    }
    Err(McpToolFailure::from(lorebay_http::feature_unsupported("visibility")).into())
}

async fn create_call(state: &AuthState, caller: Caller, value: Value) -> anyhow::Result<Value> {
    let args = parse_create_arguments(value)?;
    let input = lorebay_core::NewSpace::from_mcp(args.name.clone(), args.slug.clone())
        .map_err(|error| validation_error(error.field(), error.field_code(), error.to_string()))?;
    check_create_visibility(&caller, args.visibility.as_deref())?;
    let keyed = args
        .idempotency_key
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
    let (space, fresh_caller) = lorebay_auth::create_space_for_agent(state, &caller, input, keyed)
        .await
        .map_err(|error| create_failure(state, error))?;
    let session_start = lorebay_auth::get_space_session_start(
        state,
        &fresh_caller,
        &space.space.id,
        args.session_id.as_deref(),
    )
    .await
    .map_err(|error| create_failure(state, error))?;
    Ok(json!({"outcome":"done", "space":space, "session_start":session_start}))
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
