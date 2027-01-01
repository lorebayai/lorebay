use std::future::Future;
use std::time::{Duration, SystemTime};

use aws_lc_rs::digest::{SHA256, digest};
use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use lorebay_messages::{Message, Value, message};
use lorebay_problem::{ErrorCode, InvalidField, Problem};
use sea_orm::sea_query::{Alias, Func, OnConflict, Query};
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ActiveValue::Set, ColumnTrait, Condition, ConnectionTrait,
    DatabaseTransaction, DbBackend, DbErr, DeriveActiveEnum, EntityTrait, EnumIter,
    IntoActiveModel, QueryFilter, RuntimeErr,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::IdempotencyKey;
use crate::entity::idempotency_run::{ActiveModel, Column, Entity, Model};
use crate::{ProblemResponse, messages, record_server_error, server_internal, validation_failed};

/// Time a key can be replayed from its first receipt, unless `history.advanced.write_replay` sets another.
pub const DEFAULT_WRITE_REPLAY: Duration = Duration::from_secs(30 * 86_400);
/// Time an expired key's records remain before retention can remove them.
pub const RECORD_MARGIN: Duration = Duration::from_secs(3_600);
/// The key names a different request for this caller.
pub const IDEMPOTENCY_KEY_REUSED: ErrorCode = ErrorCode {
    code: "idempotency.key_reused",
    status: 422,
    title: "Idempotency key reused",
    exit_code: 2,
};
/// The key's first receipt falls outside its lifetime.
pub const IDEMPOTENCY_KEY_EXPIRED: ErrorCode = ErrorCode {
    code: "idempotency.key_expired",
    status: 422,
    title: "Idempotency key expired",
    exit_code: 2,
};
/// The key was closed before its call arrived, or its first call was refused.
pub const IDEMPOTENCY_NOT_RECORDED: ErrorCode = ErrorCode {
    code: "idempotency.not_recorded",
    status: 409,
    title: "Call not recorded",
    exit_code: 1,
};
/// The competing write held the key past the claim wait.
pub const IDEMPOTENCY_IN_PROGRESS: ErrorCode = ErrorCode {
    code: "idempotency.in_progress",
    status: 503,
    title: "Idempotency request in progress",
    exit_code: 8,
};

/// The verified principal whose writes share a key space.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdempotencyCaller {
    Account(Uuid),
    Agent(Uuid),
    SignIn(Uuid),
}

/// A key in one verified principal's key space.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RunKey {
    pub caller: IdempotencyCaller,
    pub key: IdempotencyKey,
}

/// The route a write matched and the IDs its arguments resolved to.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RouteCall {
    pub method: String,
    pub route: String,
    #[builder(default = None)]
    pub tenant_id: Option<Uuid>,
    #[builder(default = Vec::new())]
    pub object_ids: Vec<Uuid>,
}

/// A SHA-256 digest of a canonical call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestDigest([u8; 32]);

/// The caller, resolved arguments and server receipt time of a keyed write.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KeyedWrite {
    pub caller: IdempotencyCaller,
    pub key: IdempotencyKey,
    pub call: RouteCall,
    pub digest: RequestDigest,
    pub received_at: SystemTime,
}

/// The first committed write's status, result IDs, and optional erasure journal entry ID.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RecordedOutcome {
    pub status: u16,
    pub result_ids: Vec<Uuid>,
    #[builder(default = None)]
    pub erasure_entry_id: Option<Uuid>,
}

/// What became of a caller's write key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KeyFate {
    /// The write committed; holds every erasure it must have journaled.
    Accepted(Vec<Uuid>),
    NotReceived,
    Refused,
}

/// Permission to run the write or the committed answer to replay.
#[derive(Debug)]
pub enum Claim {
    Fresh(FreshRun),
    Recorded(RecordedOutcome),
}

/// A recorded outcome and any additional erasures that must be journaled before replay.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RecordedRun {
    pub outcome: RecordedOutcome,
    pub additional_erasures: Vec<Uuid>,
}

impl RecordedRun {
    /// Every erasure a replay must journal, the outcome's own first.
    pub fn erasure_ids(&self) -> impl Iterator<Item = Uuid> {
        self.outcome
            .erasure_entry_id
            .into_iter()
            .chain(self.additional_erasures.iter().copied())
    }
}

pub enum RunClaim {
    Fresh(FreshRun),
    Recorded(RecordedRun),
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum StoredResultIds {
    Ids(Vec<Uuid>),
    WithErasures {
        ids: Vec<Uuid>,
        additional_erasures: Vec<Uuid>,
    },
}

/// A claim whose outcome belongs in the same transaction as the write.
#[derive(Debug)]
pub struct FreshRun {
    run_id: Uuid,
}

/// A failed claim or outcome record.
#[derive(Debug, Error)]
pub enum IdempotencyError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("A request with this Idempotency-Key is still running. Try again in a moment.")]
    InProgress,
    /// Holds the time the key's outcome was kept.
    #[error("{}", self.message().english())]
    KeyExpired(Duration),
    #[error(
        "This Idempotency-Key was used for a different request. Send the new request with a new key."
    )]
    KeyReused,
    #[error("This call was not recorded. Send it again with a new key.")]
    NotRecorded,
    #[error("A bulk run registers at most 1,000 items a call.")]
    TooManyItems,
}

impl IdempotencyError {
    /// The refusal's words; none for a database failure, which answers as a server error.
    pub fn message(&self) -> Message {
        match self {
            Self::Database(_) => Message::default(),
            Self::InProgress => message!(messages, "idempotency-in-progress"),
            Self::KeyExpired(kept) => message!(
                messages,
                "idempotency-key-expired",
                kept = Value::Duration(*kept)
            ),
            Self::KeyReused => message!(messages, "idempotency-key-reused"),
            Self::NotRecorded => message!(messages, "idempotency-not-recorded"),
            Self::TooManyItems => message!(messages, "validation-failed-too-many-items"),
        }
    }
}

impl RequestDigest {
    /// Wraps the bytes of a SHA-256 digest the Host decoded from the wire.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Digests the call and the typed request as JSON in its declared member order.
    pub fn of(call: &RouteCall, request: &impl Serialize) -> Result<Self, serde_json::Error> {
        Self::hash(call, Some(request))
    }

    /// Digests the call alone, for a body that is a secret.
    pub fn route_only(call: &RouteCall) -> Result<Self, serde_json::Error> {
        Self::hash::<()>(call, None)
    }

    /// Returns the canonical digest bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    fn hash<T: Serialize>(
        call: &RouteCall,
        request: Option<&T>,
    ) -> Result<Self, serde_json::Error> {
        let canonical = CanonicalRequest {
            method: &call.method,
            route: &call.route,
            tenant_id: call.tenant_id,
            object_ids: &call.object_ids,
            request,
        };
        let bytes = serde_json::to_vec(&canonical)?;
        let mut hash = [0; 32];
        hash.copy_from_slice(digest(&SHA256, &bytes).as_ref());
        Ok(Self(hash))
    }
}

impl FreshRun {
    /// Records the outcome in the write's transaction, before its commit.
    pub async fn record(
        self,
        transaction: &DatabaseTransaction,
        outcome: &RecordedOutcome,
    ) -> Result<(), IdempotencyError> {
        self.record_with_erasures(transaction, outcome, Vec::new())
            .await
    }

    /// Records erasures alongside result IDs without changing the outcome API or legacy rows.
    pub async fn record_with_erasures(
        self,
        transaction: &DatabaseTransaction,
        outcome: &RecordedOutcome,
        mut erasure_ids: Vec<Uuid>,
    ) -> Result<(), IdempotencyError> {
        let first_erasure = outcome
            .erasure_entry_id
            .or_else(|| erasure_ids.first().copied());
        erasure_ids.retain(|id| Some(*id) != first_erasure);
        let result_ids = if erasure_ids.is_empty() {
            ids_json(&outcome.result_ids)?
        } else {
            serde_json::to_value(StoredResultIds::WithErasures {
                ids: outcome.result_ids.clone(),
                additional_erasures: erasure_ids,
            })
            .map_err(|error| DbErr::Json(error.to_string()))?
        };
        let status =
            i16::try_from(outcome.status).map_err(|error| DbErr::Type(error.to_string()))?;
        ActiveModel {
            id: Set(self.run_id),
            status: Set(Some(status)),
            result_ids: Set(Some(result_ids)),
            erasure_entry_id: Set(first_erasure),
            ..Default::default()
        }
        .update(transaction)
        .await?;
        Ok(())
    }

    /// Converts a claimed run to a terminal refusal in the write's transaction, keeping the claim.
    pub async fn record_refusal_status(
        self,
        transaction: &DatabaseTransaction,
        status: u16,
    ) -> Result<(), IdempotencyError> {
        let status = i16::try_from(status).map_err(|error| DbErr::Type(error.to_string()))?;
        ActiveModel {
            id: Set(self.run_id),
            mode: Set(Mode::Refused.to_value()),
            status: Set(Some(status)),
            result_ids: Set(Some(ids_json(&[])?)),
            ..Default::default()
        }
        .update(transaction)
        .await?;
        Ok(())
    }

    /// Deletes an unfinished claim so a waiting link does not pin the key.
    pub async fn release(self, transaction: &DatabaseTransaction) -> Result<(), IdempotencyError> {
        Entity::delete_by_id(self.run_id).exec(transaction).await?;
        Ok(())
    }
}

impl From<IdempotencyError> for ProblemResponse {
    fn from(error: IdempotencyError) -> Self {
        let detail = error.message();
        let code = match error {
            IdempotencyError::Database(error) => {
                record_server_error("idempotency database operation", error);
                return server_internal().into();
            }
            IdempotencyError::InProgress => IDEMPOTENCY_IN_PROGRESS,
            IdempotencyError::KeyExpired(_) => IDEMPOTENCY_KEY_EXPIRED,
            IdempotencyError::KeyReused => IDEMPOTENCY_KEY_REUSED,
            IdempotencyError::NotRecorded => IDEMPOTENCY_NOT_RECORDED,
            IdempotencyError::TooManyItems => {
                return validation_failed(vec![
                    InvalidField::builder()
                        .field("items")
                        .code("too_many_items")
                        .detail(detail)
                        .build(),
                ])
                .into();
            }
        };
        Problem::builder().code(code).detail(detail).build().into()
    }
}

/// Claims the key as the write's first statement. On Postgres it waits up to 90% of the
/// transaction's timeout on a first call still running, or 900 ms without one.
pub async fn claim_write(
    transaction: &DatabaseTransaction,
    write: &KeyedWrite,
) -> Result<Claim, IdempotencyError> {
    Ok(match claim_write_run(transaction, write).await? {
        RunClaim::Fresh(run) => Claim::Fresh(run),
        RunClaim::Recorded(run) => Claim::Recorded(run.outcome),
    })
}

/// Claims a write and includes the full erasure list when the key has a receipt.
pub async fn claim_write_run(
    transaction: &DatabaseTransaction,
    write: &KeyedWrite,
) -> Result<RunClaim, IdempotencyError> {
    let run = new_run(write, Mode::Single)?;
    let Some(first) = insert_or_find(transaction, &run, write).await? else {
        return Ok(RunClaim::Fresh(FreshRun { run_id: run.id }));
    };
    replayed_outcome(first, &run).map(RunClaim::Recorded)
}

/// Finds the outcome a key already holds and refuses the key as `claim_write` does,
/// without claiming it or waiting on a first call still running.
pub async fn find_outcome(
    connection: &impl ConnectionTrait,
    write: &KeyedWrite,
) -> Result<Option<RecordedOutcome>, IdempotencyError> {
    Ok(find_write_run(connection, write)
        .await?
        .map(|run| run.outcome))
}

/// Reads the full receipt without claiming a key.
pub async fn find_write_run(
    connection: &impl ConnectionTrait,
    write: &KeyedWrite,
) -> Result<Option<RecordedRun>, IdempotencyError> {
    let run = new_run(write, Mode::Single)?;
    Entity::find()
        .filter(run_key(write.caller, write.key))
        .one(connection)
        .await?
        .map(|first| replayed_outcome(first, &run))
        .transpose()
}

/// Closes a key that has not been claimed yet, or reports what became of a key already seen.
pub async fn close_key(
    transaction: &DatabaseTransaction,
    holder: RunKey,
    tenant_id: Uuid,
    received_at: SystemTime,
) -> Result<KeyFate, IdempotencyError> {
    let call = RouteCall::builder()
        .method(CLOSED_METHOD)
        .route(CLOSED_ROUTE)
        .tenant_id(tenant_id)
        .build();
    let digest =
        RequestDigest::route_only(&call).map_err(|error| DbErr::Json(error.to_string()))?;
    let write = KeyedWrite::builder()
        .caller(holder.caller)
        .key(holder.key)
        .call(call)
        .digest(digest)
        .received_at(received_at)
        .build();
    let mut run = new_run(&write, Mode::Closed)?;
    run.status = Some(CLOSED_STATUS);
    run.result_ids = Some(ids_json(&[])?);
    let Some(first) = insert_or_find(transaction, &run, &write).await? else {
        return Ok(KeyFate::NotReceived);
    };
    check_lifetime(&first, run.received_at)?;
    if first.tenant_id != Some(tenant_id) || first.mode == BULK_MODE {
        return Err(IdempotencyError::KeyReused);
    }
    if first.mode == Mode::Closed.to_value() {
        return Ok(KeyFate::NotReceived);
    }
    if first.mode == Mode::Refused.to_value() {
        return Ok(KeyFate::Refused);
    }
    match first.status {
        None => Err(IdempotencyError::InProgress),
        Some(status) if status >= CLIENT_ERROR_STATUS => Ok(KeyFate::Refused),
        Some(_) => {
            let run = recorded_outcome(first.status, first.result_ids, first.erasure_entry_id)?;
            Ok(KeyFate::Accepted(run.erasure_ids().collect()))
        }
    }
}

/// Records a refusal for an unclaimed key so a later ask reports `refused` and a late resend fails.
/// Leaves any row already recorded under this key unchanged.
pub async fn record_refusal(
    transaction: &DatabaseTransaction,
    write: &KeyedWrite,
    status: u16,
) -> Result<(), IdempotencyError> {
    let mut run = new_run(write, Mode::Refused)?;
    run.status = Some(i16::try_from(status).map_err(|error| DbErr::Type(error.to_string()))?);
    run.result_ids = Some(ids_json(&[])?);
    let _ = insert_or_find(transaction, &run, write).await?;
    Ok(())
}

/// Finds a receipt for an unresolved address and checks the request with the stored tenant ID.
/// Leaves the key unclaimed and the receipt unchanged.
pub async fn find_unresolved_outcome(
    connection: &impl ConnectionTrait,
    holder: RunKey,
    call: &RouteCall,
    request: &impl Serialize,
    received_at: SystemTime,
) -> Result<Option<(Uuid, RecordedOutcome)>, IdempotencyError> {
    let Some(first) = Entity::find()
        .filter(run_key(holder.caller, holder.key))
        .one(connection)
        .await?
    else {
        return Ok(None);
    };
    check_lifetime(&first, utc_time(received_at)?.fixed_offset())?;
    if first.mode == Mode::Closed.to_value() {
        if call.tenant_id.is_some() && first.tenant_id != call.tenant_id {
            return Err(IdempotencyError::KeyReused);
        }
        return Err(IdempotencyError::NotRecorded);
    }
    let tenant = first.tenant_id.ok_or(IdempotencyError::KeyReused)?;
    let expected_mode = if first.mode == Mode::Refused.to_value() {
        first.mode.as_str()
    } else {
        return check_unresolved_single(first, tenant, call, request);
    };
    check_identity(
        &first,
        Some(tenant),
        expected_mode,
        &call.method,
        &call.route,
    )?;
    let resolved = RouteCall {
        tenant_id: Some(tenant),
        ..call.clone()
    };
    let digest =
        RequestDigest::of(&resolved, request).map_err(|error| DbErr::Json(error.to_string()))?;
    if first.object_ids != ids_json(&resolved.object_ids)?
        || first.request_hash != digest.as_bytes()
    {
        return Err(IdempotencyError::KeyReused);
    }
    Err(IdempotencyError::NotRecorded)
}

fn check_unresolved_single(
    first: Model,
    tenant: Uuid,
    call: &RouteCall,
    request: &impl Serialize,
) -> Result<Option<(Uuid, RecordedOutcome)>, IdempotencyError> {
    check_identity(
        &first,
        Some(tenant),
        &Mode::Single.to_value(),
        &call.method,
        &call.route,
    )?;
    let resolved = RouteCall {
        tenant_id: Some(tenant),
        ..call.clone()
    };
    let digest =
        RequestDigest::of(&resolved, request).map_err(|error| DbErr::Json(error.to_string()))?;
    if first.object_ids != ids_json(&resolved.object_ids)?
        || first.request_hash != digest.as_bytes()
    {
        return Err(IdempotencyError::KeyReused);
    }
    Ok(Some((
        tenant,
        recorded_outcome(first.status, first.result_ids, first.erasure_entry_id)?.outcome,
    )))
}

const BULK_MODE: &str = "bulk";
const CLOSED_METHOD: &str = "CLOSE";
const CLOSED_ROUTE: &str = "/write-keys/outcome";
const CLOSED_STATUS: i16 = 409;
const CLIENT_ERROR_STATUS: i16 = 400;
const LOCK_TIMEOUT: &str = "lock_timeout";
const LOCK_NOT_AVAILABLE: &str = "55P03";
// One retry is required for correctness when retention deletes a conflicting expired row between insert and lookup.
const RUN_CLAIM_ATTEMPTS: usize = 2;
// The claim has to give up before the transaction times out, so it follows that timeout.
const CLAIM_WAIT_SHARE: f64 = 0.9;
const UNBOUNDED_CLAIM_WAIT: Duration = Duration::from_millis(900);

#[derive(Clone, Debug, PartialEq, EnumIter, DeriveActiveEnum)]
#[sea_orm(rs_type = "String", db_type = "Text")]
enum CallerKind {
    #[sea_orm(string_value = "account")]
    Account,
    #[sea_orm(string_value = "agent")]
    Agent,
    #[sea_orm(string_value = "sign_in")]
    SignIn,
}

#[derive(Clone, Debug, PartialEq, EnumIter, DeriveActiveEnum)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub(super) enum Mode {
    #[sea_orm(string_value = "closed")]
    Closed,
    #[sea_orm(string_value = "refused")]
    Refused,
    #[sea_orm(string_value = "single")]
    Single,
}

#[derive(Serialize)]
struct CanonicalRequest<'a, T> {
    method: &'a str,
    route: &'a str,
    tenant_id: Option<Uuid>,
    object_ids: &'a [Uuid],
    #[serde(skip_serializing_if = "Option::is_none")]
    request: Option<&'a T>,
}

impl IdempotencyCaller {
    fn parts(self) -> (CallerKind, Uuid) {
        match self {
            Self::Account(id) => (CallerKind::Account, id),
            Self::Agent(id) => (CallerKind::Agent, id),
            Self::SignIn(id) => (CallerKind::SignIn, id),
        }
    }
}

pub(super) fn new_run(write: &KeyedWrite, mode: Mode) -> Result<Model, DbErr> {
    let (kind, caller_id) = write.caller.parts();
    let expires_at = write
        .received_at
        .checked_add(write.key.kept().saturating_add(RECORD_MARGIN))
        .ok_or_else(|| DbErr::Type("idempotency record expiry is out of range".into()))?;
    Ok(Model {
        id: Uuid::now_v7(),
        caller_kind: kind.to_value(),
        caller_id,
        key: write.key.get(),
        mode: mode.to_value(),
        method: write.call.method.clone(),
        route: write.call.route.clone(),
        tenant_id: write.call.tenant_id,
        object_ids: ids_json(&write.call.object_ids)?,
        request_hash: write.digest.as_bytes().to_vec(),
        status: None,
        result_ids: None,
        erasure_entry_id: None,
        received_at: utc_time(write.received_at)?.fixed_offset(),
        expires_at: utc_time(expires_at)?.fixed_offset(),
    })
}

pub(super) fn utc_time(time: SystemTime) -> Result<DateTime<Utc>, DbErr> {
    let offset = match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(duration) => TimeDelta::from_std(duration),
        Err(error) => TimeDelta::from_std(error.duration()).map(|duration| -duration),
    }
    .map_err(|error| DbErr::Type(error.to_string()))?;
    DateTime::UNIX_EPOCH
        .checked_add_signed(offset)
        .ok_or_else(|| DbErr::Type("idempotency record time is out of range".into()))
}

pub(super) fn check_lifetime(
    first: &Model,
    received_at: DateTime<FixedOffset>,
) -> Result<(), IdempotencyError> {
    let age = received_at.signed_duration_since(first.received_at);
    // The row holds the time its key was given, which a later change of the setting leaves alone.
    let kept = first
        .expires_at
        .signed_duration_since(first.received_at)
        .to_std()
        .unwrap_or_default()
        .saturating_sub(RECORD_MARGIN);
    if age.to_std().is_ok_and(|age| age >= kept) {
        return Err(IdempotencyError::KeyExpired(kept));
    }
    Ok(())
}

pub(super) fn check_identity(
    first: &Model,
    tenant_id: Option<Uuid>,
    mode: &str,
    method: &str,
    route: &str,
) -> Result<(), IdempotencyError> {
    if first.tenant_id != tenant_id
        || first.mode != mode
        || first.method != method
        || first.route != route
    {
        return Err(IdempotencyError::KeyReused);
    }
    Ok(())
}

fn replayed_outcome(first: Model, run: &Model) -> Result<RecordedRun, IdempotencyError> {
    check_lifetime(&first, run.received_at)?;
    if first.mode == Mode::Closed.to_value() {
        if first.tenant_id != run.tenant_id {
            return Err(IdempotencyError::KeyReused);
        }
        return Err(IdempotencyError::NotRecorded);
    }
    if first.mode == Mode::Refused.to_value() {
        check_identity(&first, run.tenant_id, &first.mode, &run.method, &run.route)?;
        if first.object_ids != run.object_ids || first.request_hash != run.request_hash {
            return Err(IdempotencyError::KeyReused);
        }
        return Err(IdempotencyError::NotRecorded);
    }
    check_identity(&first, run.tenant_id, &run.mode, &run.method, &run.route)?;
    if first.object_ids != run.object_ids || first.request_hash != run.request_hash {
        return Err(IdempotencyError::KeyReused);
    }
    Ok(recorded_outcome(
        first.status,
        first.result_ids,
        first.erasure_entry_id,
    )?)
}

pub(super) fn run_key(caller: IdempotencyCaller, key: IdempotencyKey) -> Condition {
    let (kind, id) = caller.parts();
    Condition::all()
        .add(Column::CallerKind.eq(kind.to_value()))
        .add(Column::CallerId.eq(id))
        .add(Column::Key.eq(key.get()))
}

pub(super) async fn insert_or_find(
    transaction: &DatabaseTransaction,
    run: &Model,
    write: &KeyedWrite,
) -> Result<Option<Model>, IdempotencyError> {
    // Retention can remove an expired run between a conflicting insert and its lookup.
    for _ in 0..RUN_CLAIM_ATTEMPTS {
        let insert = Entity::insert(run.clone().into_active_model())
            .on_conflict(
                OnConflict::columns([Column::CallerKind, Column::CallerId, Column::Key])
                    .do_nothing()
                    .to_owned(),
            )
            .exec_without_returning(transaction);
        if with_claim_wait(transaction, insert).await? > 0 {
            return Ok(None);
        }
        if let Some(first) = Entity::find()
            .filter(run_key(write.caller, write.key))
            .one(transaction)
            .await?
        {
            return Ok(Some(first));
        }
    }
    Err(DbErr::RecordNotFound("the idempotency run that owns the key".into()).into())
}

pub(super) async fn with_claim_wait<T>(
    transaction: &DatabaseTransaction,
    statement: impl Future<Output = Result<T, DbErr>>,
) -> Result<T, IdempotencyError> {
    if transaction.get_database_backend() != DbBackend::Postgres {
        return Ok(statement.await?);
    }
    let (prior, wait) = lock_waits(transaction).await?;
    set_lock_timeout(transaction, &format!("{}ms", wait.as_millis())).await?;
    // A failed Postgres statement aborts the transaction, whose rollback resets the setting.
    let result = statement.await.map_err(|error| {
        if lock_not_available(&error) {
            IdempotencyError::InProgress
        } else {
            error.into()
        }
    })?;
    set_lock_timeout(transaction, &prior).await?;
    Ok(result)
}

/// The transaction's `lock_timeout`, and the wait that leaves a claim time to answer before the
/// transaction times out.
async fn lock_waits(transaction: &DatabaseTransaction) -> Result<(String, Duration), DbErr> {
    let setting = |name: &str| Func::cust(Alias::new("current_setting")).arg(name);
    let interval = Func::cast_as(setting("transaction_timeout"), Alias::new("interval"));
    let seconds = Func::cust(Alias::new("date_part"))
        .arg("epoch")
        .arg(interval);
    let row = transaction
        .query_one(
            &Query::select()
                .expr(setting(LOCK_TIMEOUT))
                .expr(seconds)
                .to_owned(),
        )
        .await?
        .ok_or_else(|| DbErr::Custom("could not read lock_timeout".into()))?;
    let prior = row.try_get_by_index(0)?;
    let seconds: f64 = row.try_get_by_index(1)?;
    let wait = if seconds > 0.0 {
        Duration::from_secs_f64(seconds * CLAIM_WAIT_SHARE).max(Duration::from_millis(1))
    } else {
        UNBOUNDED_CLAIM_WAIT
    };
    Ok((prior, wait))
}

async fn set_lock_timeout(transaction: &DatabaseTransaction, value: &str) -> Result<(), DbErr> {
    let setting =
        Func::cust(Alias::new("set_config")).args([LOCK_TIMEOUT.into(), value.into(), true.into()]);
    transaction
        .execute(&Query::select().expr(setting).to_owned())
        .await?;
    Ok(())
}

fn lock_not_available(error: &DbErr) -> bool {
    let (DbErr::Exec(RuntimeErr::SqlxError(error)) | DbErr::Query(RuntimeErr::SqlxError(error))) =
        error
    else {
        return false;
    };
    error
        .as_database_error()
        .is_some_and(|error| error.code().as_deref() == Some(LOCK_NOT_AVAILABLE))
}

pub(super) fn ids_json(ids: &[Uuid]) -> Result<serde_json::Value, DbErr> {
    serde_json::to_value(ids).map_err(|error| DbErr::Json(error.to_string()))
}

fn recorded_outcome(
    status: Option<i16>,
    result_ids: Option<serde_json::Value>,
    erasure_entry_id: Option<Uuid>,
) -> Result<RecordedRun, DbErr> {
    let (Some(status), Some(result_ids)) = (status, result_ids) else {
        return Err(DbErr::Custom(
            "a committed idempotency run has no outcome".into(),
        ));
    };
    let stored =
        serde_json::from_value(result_ids).map_err(|error| DbErr::Json(error.to_string()))?;
    let (result_ids, additional_erasures) = match stored {
        StoredResultIds::Ids(ids) => (ids, Vec::new()),
        StoredResultIds::WithErasures {
            ids,
            additional_erasures,
        } => (ids, additional_erasures),
    };
    Ok(RecordedRun {
        outcome: RecordedOutcome {
            status: u16::try_from(status).map_err(|error| DbErr::Type(error.to_string()))?,
            result_ids,
            erasure_entry_id,
        },
        additional_erasures,
    })
}
