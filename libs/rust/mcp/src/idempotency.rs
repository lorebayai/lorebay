use std::collections::BTreeMap;
use std::time::SystemTime;

use lorebay_core::{
    CallTarget, Caller, LibraryState, TaskError, Write, WriteOperation, authorize_repeat,
};
use lorebay_http::{
    Claim, IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RequestDigest,
    RouteCall, claim_write, find_outcome,
};
use rmcp::model::{JsonObject, Tool};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::error::ToolError;

pub(crate) const KEY_ARGUMENT: &str = "idempotency_key";

/// A tool call that writes: what a repeat is authorized as, and its claim when it has a key.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WriteCall<'a> {
    pub caller: &'a Caller,
    pub keyed: Option<&'a KeyedWrite>,
    pub operation: WriteOperation,
    pub target: CallTarget<'a>,
}

pub(crate) enum Written<T> {
    First(T),
    /// The record an earlier call with the key wrote, for its answer to be read again.
    Repeated(Uuid),
}

/// The claim of one checked call; an argument left out equals its default or null.
pub(crate) fn keyed_write(
    caller: &Caller,
    tool: &Tool,
    key: IdempotencyKey,
    values: &JsonObject,
) -> Result<KeyedWrite, ToolError> {
    let properties = &tool.input_schema["properties"];
    let request: BTreeMap<_, _> = values
        .iter()
        .filter(|(name, value)| {
            !matches!(name.as_str(), "agent_id" | "session_id")
                && !value.is_null()
                && properties[name.as_str()].get("default") != Some(*value)
        })
        .collect();
    let call = RouteCall::builder()
        .method(CALL_METHOD)
        .route(tool.name.as_ref())
        .tenant_id(record_id(&caller.tenant_id)?)
        .build();
    let digest = RequestDigest::of(&call, &request).map_err(anyhow::Error::from)?;
    let agent = caller.agent().map_err(TaskError::from)?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Agent(record_id(agent)?))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(SystemTime::now())
        .build())
}

/// Finds what an earlier call with the key wrote, for work that must not start before its key is known.
pub(crate) async fn find_repeat(
    state: &LibraryState,
    call: &WriteCall<'_>,
) -> Result<Option<Uuid>, ToolError> {
    let Some(keyed) = call.keyed else {
        return Ok(None);
    };
    let outcome = state
        .run_server_read(async |handle| {
            find_outcome(handle.transaction(), keyed)
                .await
                .map_err(ToolError::from)
        })
        .await?;
    match outcome {
        Some(outcome) => repeated(state, call, &outcome.result_ids).await.map(Some),
        None => Ok(None),
    }
}

/// Runs a write once for its key: the claim, the write and the record ID it answers commit together.
pub(crate) async fn write_once<T>(
    state: &LibraryState,
    call: WriteCall<'_>,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<(T, Uuid), ToolError>,
) -> Result<Written<T>, ToolError> {
    let result = state
        .run_write(async |context| {
            let Some(keyed) = call.keyed else {
                return Ok(write(context).await?.0);
            };
            let run = match claim_write(context.transaction(), keyed)
                .await
                .map_err(ToolError::from)?
            {
                Claim::Fresh(run) => run,
                Claim::Recorded(outcome) => return Err(Exit::Repeated(outcome.result_ids)),
            };
            let (value, id) = write(context).await?;
            let outcome = RecordedOutcome::builder()
                .status(DONE)
                .result_ids([id])
                .build();
            run.record(context.transaction(), &outcome)
                .await
                .map_err(ToolError::from)?;
            Ok(value)
        })
        .await;
    match result {
        Ok(value) => Ok(Written::First(value)),
        Err(Exit::Failed(error)) => Err(error),
        Err(Exit::Repeated(ids)) => repeated(state, &call, &ids).await.map(Written::Repeated),
    }
}

pub(crate) fn take_key(
    tool: &Tool,
    values: &mut JsonObject,
) -> Result<Option<IdempotencyKey>, ToolError> {
    if tool.input_schema["properties"].get(KEY_ARGUMENT).is_none() {
        return Ok(None);
    }
    values
        .remove(KEY_ARGUMENT)
        .map(|value| {
            value
                .as_str()
                .and_then(IdempotencyKey::parse_any)
                .ok_or_else(|| ToolError::invalid_key(KEY_ARGUMENT))
        })
        .transpose()
}

pub(crate) fn record_id(id: &str) -> Result<Uuid, ToolError> {
    Uuid::parse_str(id).map_err(|_| ToolError::internal())
}

const CALL_METHOD: &str = "tools/call";
// A tool's answer has no HTTP status, and the record needs a successful one.
const DONE: u16 = 200;

async fn repeated(
    state: &LibraryState,
    call: &WriteCall<'_>,
    ids: &[Uuid],
) -> Result<Uuid, ToolError> {
    authorize_repeat(state, call.caller, call.operation, call.target).await?;
    ids.first().copied().ok_or_else(ToolError::internal)
}

enum Exit {
    Failed(ToolError),
    Repeated(Vec<Uuid>),
}

impl From<ToolError> for Exit {
    fn from(error: ToolError) -> Self {
        Self::Failed(error)
    }
}

impl From<anyhow::Error> for Exit {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed(error.into())
    }
}
