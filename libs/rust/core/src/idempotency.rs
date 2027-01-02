use std::time::SystemTime;

use lorebay_http::{
    Claim, IdempotencyError, KeyFate, KeyedWrite, RecordedOutcome, RecordedRun, RunClaim, RunKey,
    claim_write, claim_write_run, close_key, find_outcome, find_write_run, mark_write_replayed,
    record_refusal, record_write_operation, record_write_target_if_unset,
};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::caller_policy::target_uuid_for_operation;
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

/// A failure closing a write key or recording its refusal.
#[derive(Debug, Error)]
pub enum WriteKeyError {
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

/// Closes a caller's unclaimed write key, or reports what became of a key already seen.
pub async fn close_write_key(
    state: &LibraryState,
    holder: RunKey,
    tenant_id: Uuid,
    received_at: SystemTime,
) -> Result<KeyFate, WriteKeyError> {
    let fate = state
        .run_write(async |context| {
            context.begin_server_operation_as(WriteOperation::RecordKeyOutcome)?;
            let fate = close_key(context.transaction(), holder, tenant_id, received_at).await?;
            context.finish_without_record();
            Ok::<_, WriteKeyError>(fate)
        })
        .await?;
    if let KeyFate::Accepted(entry_ids) = &fate {
        for id in entry_ids {
            state.journal_replayed_erasure(Some(*id)).await?;
        }
    }
    Ok(fate)
}

/// Records a decision refusal for an unclaimed write key so a later ask reports `refused`.
pub async fn record_write_refusal(
    state: &LibraryState,
    keyed: &KeyedWrite,
    status: u16,
) -> Result<(), WriteKeyError> {
    state
        .run_write(async |context| {
            context.begin_server_operation_as(WriteOperation::RecordKeyOutcome)?;
            record_refusal(context.transaction(), keyed, status).await?;
            context.finish_without_record();
            Ok(())
        })
        .await
}

/// Records an already-decided outcome under an unclaimed write key, leaving any existing row alone.
pub async fn record_write_outcome(
    state: &LibraryState,
    keyed: &KeyedWrite,
    outcome: &RecordedOutcome,
) -> Result<(), WriteKeyError> {
    state
        .run_write(async |context| {
            context.begin_server_operation_as(WriteOperation::RecordKeyOutcome)?;
            if let Claim::Fresh(run) = claim_write(context.transaction(), keyed).await? {
                run.record(context.transaction(), outcome).await?;
            }
            context.finish_without_record();
            Ok(())
        })
        .await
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
    record_write_call(call);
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
        mark_write_replayed();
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
    record_write_call(&call);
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
    record_write_call(&call);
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

/// Claims before any operation; commits `Record`, releases on `Release`, or converts the claim to
/// `refused` in the same transaction when `refusal_status` returns `Some(status)` and no side
/// effects were written. Any other error rolls back so retryable failures release the claim.
pub async fn write_once_or_release_or_refuse<T, E>(
    state: &LibraryState,
    call: WriteCall<'_>,
    refusal_status: impl Fn(&E) -> Option<u16> + Clone,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<OnceOutcome<T>, E> + Clone,
) -> Result<Written<T>, E>
where
    E: From<IdempotencyError> + From<SpaceError> + From<anyhow::Error>,
{
    record_write_call(&call);
    let keyed = call.keyed;
    // Keep the transaction future off the stack of routes that await this helper.
    let result = Box::pin(state.run_retrying_write(async move |context| {
        claim_and_write_outcome(context, keyed, refusal_status, write).await
    }))
    .await;
    finish_refusable(state, &call, result).await
}

/// Claims before any operation; commits `Record`, or converts the claim to `refused` in the same
/// transaction when `refusal_status` returns `Some(status)` and no side effects were queued.
/// Any other error rolls back so retryable failures release the claim.
pub async fn write_once_or_refuse<T, E>(
    state: &LibraryState,
    call: WriteCall<'_>,
    refusal_status: impl Fn(&E) -> Option<u16> + Clone,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<(T, RecordedOutcome), E> + Clone,
) -> Result<Written<T>, E>
where
    E: From<IdempotencyError> + From<SpaceError> + From<anyhow::Error>,
{
    record_write_call(&call);
    let keyed = call.keyed;
    // Keep the transaction future off the stack of routes that await this helper.
    let result = Box::pin(state.run_retrying_write(async move |context| {
        let wrap = async move |context: &mut Write<'_>| {
            write(context)
                .await
                .map(|(value, outcome)| OnceOutcome::Record(value, outcome))
        };
        claim_and_write_outcome(context, keyed, refusal_status, wrap).await
    }))
    .await;
    finish_refusable(state, &call, result).await
}

async fn finish_refusable<T, E>(
    state: &LibraryState,
    call: &WriteCall<'_>,
    result: Result<RefusableOutcome<T, E>, Exit<E>>,
) -> Result<Written<T>, E>
where
    E: From<IdempotencyError> + From<SpaceError> + From<anyhow::Error>,
{
    match result {
        Ok(RefusableOutcome::Done(value)) => Ok(Written::First(value)),
        Ok(RefusableOutcome::Refused(error)) => Err(error),
        Err(Exit::Failed(error)) => Err(error),
        Err(Exit::Repeated(outcome)) => {
            authorize_repeat(state, call.caller, call.operation, call.target).await?;
            journal_repeat(state, &outcome).await.map_err(E::from)?;
            mark_write_replayed();
            Ok(Written::Repeated(outcome.outcome))
        }
    }
}

enum RefusableOutcome<T, E> {
    Done(T),
    Refused(E),
}

async fn claim_and_write_outcome<T, E>(
    context: &mut Write<'_>,
    keyed: Option<&KeyedWrite>,
    refusal_status: impl Fn(&E) -> Option<u16>,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<OnceOutcome<T>, E>,
) -> Result<RefusableOutcome<T, E>, Exit<E>>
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
    match Box::pin(write(context)).await {
        Ok(OnceOutcome::Record(value, outcome)) => {
            if let Some(run) = run {
                run.record_with_erasures(
                    context.transaction(),
                    &outcome,
                    context.erasure_entry_ids(),
                )
                .await
                .map_err(E::from)
                .map_err(Exit::Failed)?;
            }
            Ok(RefusableOutcome::Done(value))
        }
        Ok(OnceOutcome::Release(value)) => {
            if let Some(run) = run {
                run.release(context.transaction())
                    .await
                    .map_err(E::from)
                    .map_err(Exit::Failed)?;
            }
            Ok(RefusableOutcome::Done(value))
        }
        Err(error) => {
            if let Some(run) = run
                && let Some(status) = refusal_status(&error)
                && context.is_clean_refusal()
            {
                run.record_refusal_status(context.transaction(), status)
                    .await
                    .map_err(E::from)
                    .map_err(Exit::Failed)?;
                context.finish_without_record();
                return Ok(RefusableOutcome::Refused(error));
            }
            Err(Exit::Failed(error))
        }
    }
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
    record_write_call(&call);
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
            mark_write_replayed();
            Ok(Written::Repeated(outcome.outcome))
        }
    }
}

fn record_write_call(call: &WriteCall<'_>) {
    record_write_operation(call.operation.as_str());
    record_write_target_if_unset(target_uuid_for_operation(call.operation, call.target));
}

async fn journal_repeat(state: &LibraryState, run: &RecordedRun) -> anyhow::Result<()> {
    for id in run.erasure_ids() {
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
