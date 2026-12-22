use lorebay_http::{
    Claim, IdempotencyError, KeyedWrite, RecordedOutcome, claim_write, find_outcome,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::members::authorize_add_member_repeat;
use crate::{
    CallTarget, Caller, LibraryState, SpaceError, SpaceMemberError, SpaceRole, Write,
    WriteOperation, authorize_repeat,
};

/// The authorization target and optional claim for a write.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteCall<'a> {
    pub caller: &'a Caller,
    pub keyed: Option<&'a KeyedWrite>,
    pub operation: WriteOperation,
    pub target: CallTarget<'a>,
}

pub enum Written<T> {
    First(T),
    Repeated(RecordedOutcome),
}

/// Finds an earlier outcome and checks the caller's current access before replay.
pub async fn find_repeat<E>(
    state: &LibraryState,
    call: &WriteCall<'_>,
) -> Result<Option<RecordedOutcome>, E>
where
    E: From<IdempotencyError> + From<SpaceError> + From<anyhow::Error>,
{
    let Some(keyed) = call.keyed else {
        return Ok(None);
    };
    let outcome = state
        .run_server_read(async |handle| {
            find_outcome(handle.transaction(), keyed)
                .await
                .map_err(E::from)
        })
        .await?;
    if let Some(found) = &outcome {
        authorize_repeat(state, call.caller, call.operation, call.target).await?;
        state
            .journal_replayed_erasure(found.erasure_entry_id)
            .await
            .map_err(E::from)?;
    }
    Ok(outcome)
}

/// Claims before any operation and commits its successful outcome with the write.
pub async fn write_once<T, E>(
    state: &LibraryState,
    call: WriteCall<'_>,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<(T, RecordedOutcome), E>,
) -> Result<Written<T>, E>
where
    E: From<IdempotencyError> + From<SpaceError> + From<anyhow::Error>,
{
    write_once_authorized(state, call.keyed, write, async || {
        Ok(authorize_repeat(state, call.caller, call.operation, call.target).await?)
    })
    .await
}

/// Claims and records an addition, checking the same space and grant on replay.
pub async fn write_add_member_once<T, E>(
    state: &LibraryState,
    call: WriteCall<'_>,
    (pinned, role): (Option<Uuid>, Option<SpaceRole>),
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<(T, RecordedOutcome), E>,
) -> Result<Written<T>, E>
where
    E: From<IdempotencyError> + From<SpaceMemberError> + From<anyhow::Error>,
{
    let target = match (call.target, pinned) {
        (CallTarget::Space(reference), Some(pinned)) => Some((reference, pinned)),
        _ if call.keyed.is_none() => None,
        _ => return Err(anyhow::anyhow!("A keyed member addition must pin a space").into()),
    };
    write_once_authorized(state, call.keyed, write, async || {
        if let Some(target) = target {
            authorize_add_member_repeat(state, call.caller, target, role).await?;
        }
        Ok(())
    })
    .await
}

async fn write_once_authorized<T, E>(
    state: &LibraryState,
    keyed: Option<&KeyedWrite>,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<(T, RecordedOutcome), E>,
    authorize: impl AsyncFnOnce() -> Result<(), E>,
) -> Result<Written<T>, E>
where
    E: From<IdempotencyError> + From<anyhow::Error>,
{
    // Keep the transaction future off the stack of routes that await this helper.
    let result = Box::pin(state.run_write(async |context| {
        let Some(keyed) = keyed else {
            return Ok(write(context).await.map_err(Exit::Failed)?.0);
        };
        let run = match claim_write(context.transaction(), keyed)
            .await
            .map_err(E::from)
            .map_err(Exit::Failed)?
        {
            Claim::Fresh(run) => run,
            Claim::Recorded(outcome) => return Err(Exit::Repeated(outcome)),
        };
        let (value, outcome) = write(context).await.map_err(Exit::Failed)?;
        run.record(context.transaction(), &outcome)
            .await
            .map_err(E::from)
            .map_err(Exit::Failed)?;
        Ok(value)
    }))
    .await;
    match result {
        Ok(value) => Ok(Written::First(value)),
        Err(Exit::Failed(error)) => Err(error),
        Err(Exit::Repeated(outcome)) => {
            authorize().await?;
            state
                .journal_replayed_erasure(outcome.erasure_entry_id)
                .await
                .map_err(E::from)?;
            Ok(Written::Repeated(outcome))
        }
    }
}

/// Reruns a write from a fresh transaction after a stale request lock plan.
pub async fn run_retrying_write<T, E, F: Future<Output = Result<T, E>>>(
    write: impl Fn() -> F,
    is_stale: impl Fn(&E) -> bool,
) -> Result<T, E> {
    retry_write(write, is_stale, 4).await
}

/// Retries a stale decision up to three total attempts, returning the last error.
/// Each invocation must start and finish its own transaction.
pub async fn retry_stale_plan<T, E, F: Future<Output = Result<T, E>>>(
    write: impl Fn() -> F,
    is_stale: impl Fn(&E) -> bool,
) -> Result<T, E> {
    retry_write(write, is_stale, 3).await
}

async fn retry_write<T, E, F: Future<Output = Result<T, E>>>(
    write: impl Fn() -> F,
    is_stale: impl Fn(&E) -> bool,
    attempts: usize,
) -> Result<T, E> {
    for _ in 1..attempts {
        match write().await {
            Err(error) if is_stale(&error) => (),
            result => return result,
        }
    }
    write().await
}

enum Exit<E> {
    Failed(E),
    Repeated(RecordedOutcome),
}
impl<E: From<anyhow::Error>> From<anyhow::Error> for Exit<E> {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed(error.into())
    }
}
