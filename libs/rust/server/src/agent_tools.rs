use std::sync::Arc;

use futures_util::FutureExt;
use lorebay_auth::{AuthState, JoinSpaceInput, NamedAgentError, create_space_key, join_space_key};
use lorebay_core::{Caller, TenantKind};
use lorebay_http::{IdempotencyKey, RouteCall, validation_failed};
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
    detail: impl Into<String>,
) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code(code)
        .detail(detail)
        .build()
}

fn validation_failure(errors: Vec<InvalidField>) -> anyhow::Error {
    let mut problem = validation_failed(errors);
    if problem.errors.len() == 1 {
        problem.detail = problem.errors[0].detail.clone();
    }
    McpToolFailure::from(problem).into()
}

fn parse_create_arguments(caller: &Caller, value: Value) -> anyhow::Result<CreateArguments> {
    let Value::Object(mut map) = value else {
        return Err(validation_failure(vec![invalid_field(
            "body",
            "invalid",
            "`body` must be a JSON object.",
        )]));
    };
    let mut errors: Vec<InvalidField> = map
        .keys()
        .filter(|key| {
            !matches!(
                key.as_str(),
                "name" | "slug" | "session_id" | "visibility" | "idempotency_key"
            )
        })
        .map(|unknown| {
            invalid_field(
                unknown.clone(),
                "invalid",
                format!("Unknown argument `{unknown}`."),
            )
        })
        .collect();
    let name = take_required_string(&mut map, "name", &mut errors);
    let slug = take_optional_string(&mut map, "slug", &mut errors);
    let session_id = take_optional_string(&mut map, "session_id", &mut errors);
    let visibility = take_create_visibility(caller, &mut map, &mut errors);
    let idempotency_key = take_idempotency_key(map.remove("idempotency_key"), &mut errors);
    if !errors.is_empty() {
        return Err(validation_failure(errors));
    }
    let name = name.ok_or_else(|| anyhow::anyhow!("validated space name missing"))?;
    Ok(CreateArguments {
        name,
        slug,
        session_id,
        visibility,
        idempotency_key,
    })
}

fn take_required_string(
    map: &mut serde_json::Map<String, Value>,
    field: &'static str,
    errors: &mut Vec<InvalidField>,
) -> Option<String> {
    if !map.contains_key(field) {
        errors.push(invalid_field(
            field,
            "required",
            format!("`{field}` is required."),
        ));
        return None;
    }
    take_optional_string(map, field, errors)
}

fn take_idempotency_key(
    value: Option<Value>,
    errors: &mut Vec<InvalidField>,
) -> Option<IdempotencyKey> {
    let value = value?;
    if let Some(key) = value.as_str().and_then(IdempotencyKey::parse_any) {
        return Some(key);
    }
    errors.push(invalid_field(
        "idempotency_key",
        "invalid",
        "`idempotency_key` must be a UUID.",
    ));
    None
}

fn take_optional_string(
    map: &mut serde_json::Map<String, Value>,
    field: &'static str,
    errors: &mut Vec<InvalidField>,
) -> Option<String> {
    match map.remove(field) {
        None => None,
        Some(Value::String(value)) => Some(value),
        Some(_) => {
            errors.push(invalid_field(
                field,
                "invalid",
                format!("`{field}` must be a string."),
            ));
            None
        }
    }
}

fn take_create_visibility(
    caller: &Caller,
    map: &mut serde_json::Map<String, Value>,
    errors: &mut Vec<InvalidField>,
) -> Option<String> {
    let visibility = take_optional_string(map, "visibility", errors)?;
    if caller.tenant_kind == TenantKind::Personal {
        errors.push(invalid_field(
            "visibility",
            "invalid",
            "Spaces in a Personal namespace don't have visibility.",
        ));
    } else if !matches!(visibility.as_str(), "open" | "private") {
        errors.push(invalid_field(
            "visibility",
            "invalid",
            "`visibility` must be open or private.",
        ));
    }
    Some(visibility)
}

async fn create_call(state: &AuthState, caller: Caller, value: Value) -> anyhow::Result<Value> {
    let args = parse_create_arguments(&caller, value)?;
    let input = lorebay_core::NewSpace::from_mcp(args.name.clone(), args.slug.clone()).map_err(
        |error| {
            validation_failure(vec![invalid_field(
                error.field(),
                error.field_code(),
                error.to_string(),
            )])
        },
    )?;
    if args.visibility.is_some() {
        return Err(McpToolFailure::from(lorebay_http::feature_unsupported("visibility")).into());
    }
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
