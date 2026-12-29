use lorebay_http::{
    IdempotencyError, KeyedWrite, RecordedOutcome, RecordedRun, RunClaim, claim_write_run,
    find_outcome, find_write_run,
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

/// Returns the first candidate whose digest matches an already-recorded run for its key.
/// Stops at the first absent key; refuses expired or in-progress matching runs as `find_outcome` does.
pub async fn find_matching_repeat<E>(
    state: &LibraryState,
    candidates: &[KeyedWrite],
) -> Result<Option<usize>, E>
where
    E: From<IdempotencyError> + From<anyhow::Error>,
{
    if candidates.is_empty() {
        return Ok(None);
    }
    state
        .run_server_read(async |handle| {
            for (index, keyed) in candidates.iter().enumerate() {
                match find_outcome(handle.transaction(), keyed).await {
                    Ok(Some(_)) => return Ok(Some(index)),
                    Ok(None) => return Ok(None),
                    Err(IdempotencyError::KeyReused) => continue,
                    Err(error) => return Err(E::from(error)),
                }
            }
            Ok(None)
        })
        .await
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
            find_write_run(handle.transaction(), keyed)
                .await
                .map_err(E::from)
        })
        .await?;
    if let Some(found) = &outcome {
        authorize_repeat(state, call.caller, call.operation, call.target).await?;
        journal_repeat(state, found).await.map_err(E::from)?;
    }
    Ok(outcome.map(|run| run.outcome))
}

/// Either commits a completed outcome or releases the claim while keeping a valid draft.
pub enum OnceOutcome<T> {
    Record(T, RecordedOutcome),
    Release(T),
}

/// Claims before any operation and commits its successful outcome with the write.
/// A stale plan reruns the claim and the write, as [`LibraryState::run_retrying_write`] does.
pub async fn write_once<T, E>(
    state: &LibraryState,
    call: WriteCall<'_>,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<(T, RecordedOutcome), E> + Clone,
) -> Result<Written<T>, E>
where
    E: From<IdempotencyError> + From<SpaceError> + From<anyhow::Error>,
{
    let keyed = call.keyed;
    // Keep the transaction future off the stack of routes that await this helper.
    let result = Box::pin(
        state.run_retrying_write(async move |context| claim_and_write(context, keyed, write).await),
    )
    .await;
    finish_once(state, result, async || {
        Ok(authorize_repeat(state, call.caller, call.operation, call.target).await?)
    })
    .await
}

/// Claims before any operation; commits and records `Record`, or releases the claim and commits
/// `Release` atomically (so a waiting link never pins the key or hides a committed write).
pub async fn write_once_or_release<T, E>(
    state: &LibraryState,
    call: WriteCall<'_>,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<OnceOutcome<T>, E> + Clone,
) -> Result<Written<T>, E>
where
    E: From<IdempotencyError> + From<SpaceError> + From<anyhow::Error>,
{
    let keyed = call.keyed;
    // Keep the transaction future off the stack of routes that await this helper.
    let result = Box::pin(state.run_retrying_write(async move |context| {
        claim_and_write_or_release(context, keyed, write).await
    }))
    .await;
    finish_once(state, result, async || {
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
    // Keep the transaction future off the stack of routes that await this helper.
    let result = Box::pin(
        state.run_write(async |context| claim_and_write(context, call.keyed, write).await),
    )
    .await;
    finish_once(state, result, async || {
        if let Some(target) = target {
            authorize_add_member_repeat(state, call.caller, target, role).await?;
        }
        Ok(())
    })
    .await
}

async fn claim_and_write<T, E>(
    context: &mut Write<'_>,
    keyed: Option<&KeyedWrite>,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<(T, RecordedOutcome), E>,
) -> Result<T, Exit<E>>
where
    E: From<IdempotencyError> + From<anyhow::Error>,
{
    let run = match keyed {
        Some(keyed) => match claim_write_run(context.transaction(), keyed)
            .await
            .map_err(E::from)
            .map_err(Exit::Failed)?
        {
            RunClaim::Fresh(run) => {
                context.keyed_write = Some(keyed.clone());
                Some(run)
            }
            RunClaim::Recorded(outcome) => return Err(Exit::Repeated(outcome)),
        },
        None => None,
    };
    // Boxed once: inline, a large write overflows a debug worker's stack.
    let (value, outcome) = Box::pin(write(context)).await.map_err(Exit::Failed)?;
    if let Some(run) = run {
        run.record_with_erasures(context.transaction(), &outcome, context.erasure_entry_ids())
            .await
            .map_err(E::from)
            .map_err(Exit::Failed)?;
    }
    Ok(value)
}

async fn claim_and_write_or_release<T, E>(
    context: &mut Write<'_>,
    keyed: Option<&KeyedWrite>,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<OnceOutcome<T>, E>,
) -> Result<T, Exit<E>>
where
    E: From<IdempotencyError> + From<anyhow::Error>,
{
    let run = match keyed {
        Some(keyed) => match claim_write_run(context.transaction(), keyed)
            .await
            .map_err(E::from)
            .map_err(Exit::Failed)?
        {
            RunClaim::Fresh(run) => Some(run),
            RunClaim::Recorded(outcome) => return Err(Exit::Repeated(outcome)),
        },
        None => None,
    };
    // Boxed once: inline, a large write overflows a debug worker's stack.
    let decision = Box::pin(write(context)).await.map_err(Exit::Failed)?;
    match (decision, run) {
        (OnceOutcome::Record(value, outcome), Some(run)) => {
            run.record_with_erasures(context.transaction(), &outcome, context.erasure_entry_ids())
                .await
                .map_err(E::from)
                .map_err(Exit::Failed)?;
            Ok(value)
        }
        (OnceOutcome::Release(value), Some(run)) => {
            run.release(context.transaction())
                .await
                .map_err(E::from)
                .map_err(Exit::Failed)?;
            Ok(value)
        }
        (OnceOutcome::Record(value, _) | OnceOutcome::Release(value), None) => Ok(value),
    }
}

async fn finish_once<T, E>(
    state: &LibraryState,
    result: Result<T, Exit<E>>,
    authorize: impl AsyncFnOnce() -> Result<(), E>,
) -> Result<Written<T>, E>
where
    E: From<anyhow::Error>,
{
    match result {
        Ok(value) => Ok(Written::First(value)),
        Err(Exit::Failed(error)) => Err(error),
        Err(Exit::Repeated(outcome)) => {
            authorize().await?;
            journal_repeat(state, &outcome).await.map_err(E::from)?;
            Ok(Written::Repeated(outcome.outcome))
        }
    }
}

async fn journal_repeat(state: &LibraryState, run: &RecordedRun) -> anyhow::Result<()> {
    for id in run
        .outcome
        .erasure_entry_id
        .into_iter()
        .chain(run.additional_erasures.iter().copied())
    {
        state.journal_replayed_erasure(Some(id)).await?;
    }
    Ok(())
}

/// Repeats a stale decision up to `repeats` times after the first attempt, returning the last error.
/// Each invocation must start and finish its own transaction.
pub async fn retry_stale_plan<T, E, F: Future<Output = Result<T, E>>>(
    repeats: u32,
    write: impl Fn() -> F,
    is_stale: impl Fn(&E) -> bool,
) -> Result<T, E> {
    for _ in 0..repeats {
        match write().await {
            Err(error) if is_stale(&error) => (),
            result => return result,
        }
    }
    write().await
}

enum Exit<E> {
    Failed(E),
    Repeated(RecordedRun),
}
impl<E: From<anyhow::Error>> From<anyhow::Error> for Exit<E> {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed(error.into())
    }
}
