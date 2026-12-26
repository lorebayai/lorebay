use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use lorebay_core::{Caller, TaskError};
pub(crate) use lorebay_core::{WriteCall, Written, find_repeat, write_once};
use lorebay_http::{
    IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RequestDigest, RouteCall,
};
use rmcp::model::{JsonObject, Tool};
use serde_json::Value;
use uuid::Uuid;

use crate::error::ToolError;

pub(crate) const KEY_ARGUMENT: &str = "idempotency_key";

/// The claim of one checked call; resolved defaults replace absent `space_id` and ask `to`.
pub(crate) fn keyed_write(
    caller: &Caller,
    tool: &Tool,
    key: IdempotencyKey,
    values: &JsonObject,
    resolved_space: Option<&str>,
) -> Result<KeyedWrite, ToolError> {
    let (call, digest) = if is_secret_body_tool(tool.name.as_ref()) {
        secret_body_call(caller, tool, values, resolved_space)?
    } else {
        normal_call(caller, tool, values, resolved_space)?
    };
    let agent = caller.agent().map_err(TaskError::from)?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Agent(record_id(agent)?))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(SystemTime::now())
        .build())
}

/// Rebuilds a keyed `ask_approval` claim with resolved control IDs and rewritten arguments.
pub(crate) fn rekey_control_ask(
    keyed: &KeyedWrite,
    caller: &Caller,
    values: &JsonObject,
    (resolved_space, extra_ids, arguments): (Option<&str>, Vec<Uuid>, JsonObject),
) -> Result<KeyedWrite, ToolError> {
    let args_value = Value::Object(arguments);
    let space_value = resolved_space.map(|space| Value::String(space.to_owned()));
    let mut request: BTreeMap<&str, &Value> = values
        .iter()
        .filter(|(name, value)| {
            !matches!(name.as_str(), "agent_id" | "session_id" | "arguments") && !value.is_null()
        })
        .map(|(name, value)| (name.as_str(), value))
        .collect();
    if let Some(space) = space_value.as_ref()
        && !request.contains_key("space_id")
    {
        request.insert("space_id", space);
    }
    let person_value = (!request.contains_key("to") && caller.is_agent())
        .then(|| Value::String(caller.person_id().to_owned()));
    if let Some(person) = person_value.as_ref() {
        request.insert("to", person);
    }
    request.insert("arguments", &args_value);
    let call = RouteCall {
        object_ids: extra_ids,
        ..keyed.call.clone()
    };
    let digest = RequestDigest::of(&call, &request).map_err(anyhow::Error::from)?;
    Ok(KeyedWrite::builder()
        .caller(keyed.caller)
        .key(keyed.key)
        .call(call)
        .digest(digest)
        .received_at(keyed.received_at)
        .build())
}

/// Rebuilds a keyed `verify_task` claim with `item` replaced by its resolved immutable ID.
pub(crate) fn rekey_verified_item(
    keyed: &KeyedWrite,
    values: &JsonObject,
    resolved_space: Option<&str>,
    item_id: Uuid,
) -> Result<KeyedWrite, ToolError> {
    let item_value = Value::String(item_id.to_string());
    let space_value = resolved_space.map(|space| Value::String(space.to_owned()));
    let mut request: BTreeMap<&str, &Value> = values
        .iter()
        .filter(|(name, value)| {
            !matches!(name.as_str(), "agent_id" | "session_id" | "item") && !value.is_null()
        })
        .map(|(name, value)| (name.as_str(), value))
        .collect();
    if let Some(space) = space_value.as_ref()
        && !request.contains_key("space_id")
    {
        request.insert("space_id", space);
    }
    request.insert("item", &item_value);
    let digest = RequestDigest::of(&keyed.call, &request).map_err(anyhow::Error::from)?;
    Ok(KeyedWrite::builder()
        .caller(keyed.caller)
        .key(keyed.key)
        .call(keyed.call.clone())
        .digest(digest)
        .received_at(keyed.received_at)
        .build())
}

fn normal_call(
    caller: &Caller,
    tool: &Tool,
    values: &JsonObject,
    resolved_space: Option<&str>,
) -> Result<(RouteCall, RequestDigest), ToolError> {
    let properties = &tool.input_schema["properties"];
    let mut request: BTreeMap<&str, &Value> = values
        .iter()
        .filter(|(name, value)| {
            !matches!(name.as_str(), "agent_id" | "session_id")
                && !value.is_null()
                && properties[name.as_str()].get("default") != Some(*value)
        })
        .map(|(name, value)| (name.as_str(), value))
        .collect();
    let space_value = resolved_space.map(|space| Value::String(space.to_owned()));
    if let Some(space) = space_value.as_ref()
        && !request.contains_key("space_id")
    {
        request.insert("space_id", space);
    }
    let person_value = (matches!(tool.name.as_ref(), "ask_question" | "ask_approval")
        && caller.is_agent()
        && !request.contains_key("to"))
    .then(|| Value::String(caller.person_id().to_owned()));
    if let Some(person) = person_value.as_ref() {
        request.insert("to", person);
    }
    let call = RouteCall::builder()
        .method(CALL_METHOD)
        .route(tool.name.as_ref())
        .tenant_id(record_id(&caller.tenant_id)?)
        .build();
    let digest = if tool.name.as_ref() == "claim_task" {
        RequestDigest::of(&call, &(&request, caller.holding_session()))
    } else {
        RequestDigest::of(&call, &request)
    }
    .map_err(anyhow::Error::from)?;
    Ok((call, digest))
}

fn is_secret_body_tool(name: &str) -> bool {
    matches!(name, "set_personal_context" | "propose_personal_context")
}

fn secret_body_call(
    caller: &Caller,
    tool: &Tool,
    values: &JsonObject,
    resolved_space: Option<&str>,
) -> Result<(RouteCall, RequestDigest), ToolError> {
    let space = resolved_space.or_else(|| values.get("space_id").and_then(Value::as_str));
    let mut object_ids = vec![parse_or_nil(space)];
    if tool.name.as_ref() == "set_personal_context"
        && let Some(proposal_id) = values.get("proposal_id").and_then(Value::as_str)
    {
        object_ids.push(parse_or_nil(Some(proposal_id)));
    }
    let call = RouteCall::builder()
        .method(CALL_METHOD)
        .route(tool.name.as_ref())
        .tenant_id(record_id(&caller.tenant_id)?)
        .object_ids(object_ids)
        .build();
    let digest = RequestDigest::route_only(&call).map_err(anyhow::Error::from)?;
    Ok((call, digest))
}

fn parse_or_nil(raw: Option<&str>) -> Uuid {
    let Some(raw) = raw else {
        return Uuid::nil();
    };
    Uuid::parse_str(raw)
        .ok()
        .filter(|_| {
            raw.len() == 36
                && raw.bytes().all(|byte| {
                    (byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()) || byte == b'-'
                })
        })
        .unwrap_or_else(Uuid::nil)
}

pub(crate) fn take_key(
    tool: &Tool,
    values: &mut JsonObject,
    kept: Duration,
) -> Result<Option<IdempotencyKey>, ToolError> {
    if tool.input_schema["properties"].get(KEY_ARGUMENT).is_none() {
        return Ok(None);
    }
    values
        .remove(KEY_ARGUMENT)
        .map(|value| {
            value
                .as_str()
                .and_then(|key| IdempotencyKey::parse_any(key, kept))
                .ok_or_else(|| ToolError::invalid_key(KEY_ARGUMENT))
        })
        .transpose()
}

pub(crate) fn record_id(id: &str) -> Result<Uuid, ToolError> {
    Uuid::parse_str(id).map_err(|_| ToolError::internal())
}

pub(crate) fn recorded(id: Uuid) -> RecordedOutcome {
    recorded_ids(vec![id])
}

pub(crate) fn recorded_ids(result_ids: Vec<Uuid>) -> RecordedOutcome {
    RecordedOutcome {
        status: DONE,
        result_ids,
        erasure_entry_id: None,
    }
}

pub(crate) fn recorded_private(erasure_entry_id: Option<Uuid>) -> RecordedOutcome {
    RecordedOutcome {
        status: DONE,
        result_ids: Vec::new(),
        erasure_entry_id,
    }
}

pub(crate) fn first_id(outcome: &RecordedOutcome) -> Result<Uuid, ToolError> {
    outcome
        .result_ids
        .first()
        .copied()
        .ok_or_else(ToolError::internal)
}

const CALL_METHOD: &str = "tools/call";
// A tool's answer has no HTTP status, and the record needs a successful one.
const DONE: u16 = 200;
