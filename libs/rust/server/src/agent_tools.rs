use std::slice::from_ref;
use std::sync::Arc;

use futures_util::FutureExt;
use lorebay_auth::{
    AuthState, JoinSpaceInput, NamedAgentError, create_space_key, join_space_key, named_space_key,
};
use lorebay_core::{
    Caller, CreatedAgentSpace, NamespaceIdentity, NewSpace, SessionStart, SpaceVisibility,
    TenantError, TenantKind,
};
use lorebay_http::{IdempotencyKey, KeyedWrite, RouteCall, validation_failed};
use lorebay_mcp::{McpTool, McpToolFailure};
use lorebay_problem::InvalidField;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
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
        .description("Read your identity, session binding, held tasks, waiting requests, space Rules, any Personal context for the space and its map. Supply agent_id to bind a carried agent to this session, and space_id for the session's space.")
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
    agent_name: Option<String>,
    namespace: Option<String>,
}

#[derive(Serialize)]
struct CreateSpaceDigest<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    slug: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visibility: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_name: Option<&'a str>,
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
        NamedAgentError::InvalidName(detail) => {
            validation_failure(vec![invalid_field("agent_name", "invalid", detail)])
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
    McpToolFailure::from(validation_failed(errors)).into()
}

/// Creates the space for the agent's sponsor, then reads its session start; a replayed key reads both again.
pub(crate) async fn create_agent_space(
    state: &AuthState,
    caller: &Caller,
    input: NewSpace,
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
    if let Some(namespace) = args.namespace.as_deref() {
        check_namespace(state, &caller, namespace).await?;
    }
    let input = create_space_input(&args)
        .map_err(|error| create_failure(state, lorebay_core::SpaceError::from(error).into()))?;
    let keyed = create_keyed(state, &caller, &args)?;
    let session = args.session_id.as_deref();
    // A sign-in with no agent may only find a space or be refused, unless it names one.
    let created = if args.agent_name.is_some() || caller.agent.is_none() {
        let named = (args.agent_name.as_deref(), session);
        create_named_space(state, caller, named, input, keyed).await
    } else {
        create_agent_space(state, &caller, input, keyed, session).await
    };
    let (space, session_start) = created.map_err(|error| create_failure(state, error))?;
    let namespace = &session_start.namespace.identity;
    Ok(json!({
        "outcome": "done",
        "space": space,
        "existing": space.existing,
        "namespace": {"id": namespace.id, "slug": namespace.slug, "name": namespace.name},
        "message": created_message(&space, namespace),
        "session_start": serde_json::to_value(session_start)?,
    }))
}

/// Refuses a create that names any other namespace than the connection's, or none that exists.
async fn check_namespace(state: &AuthState, caller: &Caller, asked: &str) -> anyhow::Result<()> {
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let found = match lorebay_core::resolve_tenant(&transaction, asked).await {
        Ok(tenant) => Some(tenant.id),
        Err(TenantError::NotFound) => None,
        Err(error) => return Err(error.into()),
    };
    if found.as_ref() == Some(&caller.tenant_id) {
        return Ok(());
    }
    let person = lorebay_core::person_by_id(&transaction, &caller.tenant_id, &caller.person_id)
        .await?
        .ok_or(TenantError::NotFound)?
        .name;
    let tenant = lorebay_core::tenants_by_id(&transaction, from_ref(&caller.tenant_id))
        .await?
        .remove(&caller.tenant_id)
        .ok_or(TenantError::NotFound)?;
    let own = lorebay_core::namespace_name(caller.tenant_kind, tenant.name).name;
    let detail = format!(
        "This connection works in {own} only, not in the organization you named. Nothing was created. Use that organization's own Lorebay connection. If there is none, ask {person} to copy its message from Lorebay."
    );
    Err(validation_failure(vec![invalid_field(
        "namespace",
        "other_namespace",
        detail,
    )]))
}

fn create_keyed(
    state: &AuthState,
    caller: &Caller,
    args: &CreateArguments,
) -> anyhow::Result<Option<KeyedWrite>> {
    let Some(key) = args.idempotency_key.as_deref() else {
        return Ok(None);
    };
    let key = IdempotencyKey::parse_any(key)
        .ok_or_else(|| anyhow::anyhow!("validated idempotency_key invalid"))?;
    let digest = CreateSpaceDigest {
        name: &args.name,
        slug: args.slug.as_deref(),
        visibility: args.visibility.as_deref(),
        agent_name: args.agent_name.as_deref(),
    };
    let call = RouteCall::builder()
        .method("tools/call")
        .route("create_space")
        .tenant_id(Some(Uuid::parse_str(&caller.tenant_id)?))
        .build();
    let now = state.clock.now();
    let keyed = if args.agent_name.is_some() {
        named_space_key(caller, &digest, key, call, now)
    } else if caller.agent.is_some() {
        create_space_key(caller, &digest, key, call, now)
    } else {
        // Without an agent or its name there is nothing to make, so there is nothing to replay.
        return Ok(None);
    };
    keyed
        .map(Some)
        .map_err(|error| create_failure(state, error))
}

async fn create_named_space(
    state: &AuthState,
    caller: Caller,
    (agent_name, session): (Option<&str>, Option<&str>),
    input: NewSpace,
    keyed: Option<KeyedWrite>,
) -> Result<(CreatedAgentSpace, SessionStart), NamedAgentError> {
    let caller = Caller {
        agent_session_key: session.map(str::to_owned),
        ..caller
    };
    let (space, fresh_caller) =
        lorebay_auth::create_space_as_named(state, &caller, agent_name, input, keyed).await?;
    let session_start =
        lorebay_auth::read_space_session_start(state, &fresh_caller, &space.space.id, session)
            .await?;
    Ok((space, session_start))
}

/// What the agent tells its person about the space.
fn created_message(created: &CreatedAgentSpace, namespace: &NamespaceIdentity) -> String {
    let space = &created.space.name;
    let person = &created.space.caller_person;
    let organization = &namespace.name;
    let link = created
        .space
        .short_link
        .as_ref()
        .unwrap_or(&created.address);
    if created.existing {
        format!(
            "{space} already exists: {link}. Keep working there, or choose another name to make a new one."
        )
    } else if namespace.kind == TenantKind::Personal {
        format!(
            "{space} is ready in {person}'s own spaces: {link}. Only {person} and their agents can see it."
        )
    } else if created.space.visibility == Some(SpaceVisibility::Private) {
        format!(
            "{space} is ready in {organization}: {link}. {person} owns it, and only people added to it can see it."
        )
    } else {
        format!(
            "{space} is ready in {organization}: {link}. {person} owns it, and anyone in {organization} can find and join it."
        )
    }
}

fn create_space_input(args: &CreateArguments) -> Result<NewSpace, lorebay_core::SpaceInputError> {
    let input = NewSpace::for_agent(args.name.clone(), args.slug.clone())?;
    let Some(visibility) = args.visibility.as_deref() else {
        return Ok(input);
    };
    Ok(input.with_visibility(SpaceVisibility::try_from(visibility)?))
}

fn create_tool(state: AuthState) -> McpTool {
    McpTool::builder()
        .origin(lorebay_mcp::ToolOrigin::ServerBuiltIn)
        .name("create_space")
        .description("Create a new space for your person and start working in it. Use this when they ask for a space, project area or workspace, such as \"make me a space for the spring campaign\". No join code is needed, even if you are in no space yet. Take name from their words; ask only if they gave none. If it has no English letters or digits, also send slug. If you have no agent name in Lorebay yet, send agent_name: the name your person calls you, or your product's name. In an organization, ask whether the space is open (anyone there can find it) or private, unless they said. The space is made in the organization this connection belongs to; if you have several Lorebay connections and it isn't clear which one they mean, ask first. If no answer comes, send the same call again: you get the space you made, never a second one. If the address is taken, offer your person the suggested one. Then tell your person, in their language, what the message in the answer says, with its link. Keep the space's ID for later calls.")
        .input_schema(create_schema())
        .handler(Arc::new(move |caller: Caller, value: Value| {
            let state = state.clone();
            async move { create_call(&state, caller, value).await }.boxed()
        }))
        .build()
}

fn create_schema() -> Map<String, Value> {
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string", "description": "The space's name, such as Spring campaign, in your person's own words and script."},
            "agent_name": {"type": "string", "description": "Your own name, not the space's. Send it if you have none in Lorebay yet, and again when you repeat the call."},
            "visibility": {"type": "string", "enum": ["open", "private"], "description": "open or private. Only in an organization."},
            "slug": {"type": "string", "description": "The last part of the space's address: lowercase English letters, digits and hyphens. Leave it out if the name has English letters or digits. Otherwise make a short one from the name's meaning, such as spring-campaign."},
            "namespace": {"type": "string", "description": "The ID of the organization the space must be made in, if you were given one. The address name works too."},
            "idempotency_key": {"type": "string", "format": "uuid", "description": "A new UUID for each new space. Send the same one when you repeat a call."}
        },
        "required": ["name"],
        "additionalProperties": false
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}
