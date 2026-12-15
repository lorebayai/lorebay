use std::slice::from_ref;

use axum::http::{Method, StatusCode};
use lorebay_core::{
    Caller, CallerError, CliSignInEndReason, Namespace, OrgRole, Person, PersonChange,
    PersonDetails, PersonError, RoleChange, TenantError, TenantKind, Write, WriteOperation,
    change_person_as, lock_tenant_for_person_change, person_by_id, remove_person_as,
};
use lorebay_database::begin_read;
use lorebay_http::{
    Claim, FreshRun, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite,
    RecordedOutcome, RequestDigest, RouteCall, claim_write,
};
use lorebay_types::unix_millis;
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{PersonCaller, active_linked_person};
use super::stored::require_stored_id;
use super::tenant_deletion::{CliTenantEnding, end_tenant_credentials};
use crate::entity::account_person;
use crate::repository::account::AccountRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::{AuthState, PeopleSource};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ChangePersonBody {
    pub(crate) name: Option<String>,
    pub(crate) role: Option<OrgRole>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PeopleTarget {
    pub(crate) namespace: Namespace,
    pub(crate) person_id: Uuid,
    pub(crate) key: Option<IdempotencyKey>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ChangedPerson {
    pub(crate) status: StatusCode,
    pub(crate) person: Person,
    pub(crate) role: Option<String>,
}

#[derive(Debug, Error)]
pub(crate) enum PeopleError {
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Person not found")]
    NotFound,
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error("No one can be removed from {name}'s personal namespace.")]
    PersonalNamespace { name: String },
    #[error("Only {tenant_name}'s admins change its people.")]
    RoleNotAllowed { tenant_name: String },
    #[error("{name}'s people come from its Users file, so remove them there.")]
    UsersFile { name: String },
}

impl From<TenantError> for PeopleError {
    fn from(error: TenantError) -> Self {
        match error {
            TenantError::Caller(error) => Self::Caller(error),
            TenantError::Database(error) => Self::Database(error),
            TenantError::Internal(error) => Self::Internal(error),
            TenantError::NotFound => Self::NotFound,
            other => Self::Internal(other.into()),
        }
    }
}

pub(crate) async fn change_person(
    state: &AuthState,
    caller: &PersonCaller,
    target: PeopleTarget,
    body: ChangePersonBody,
) -> Result<ChangedPerson, PeopleError> {
    let context = WriteContext::new(caller, target)?;
    let keyed = context
        .key
        .map(|key| build_keyed_write(state, &context, Method::PATCH, key, Some(&body)))
        .transpose()?;
    let (tx, claimed) = begin_and_claim(state, keyed.as_ref()).await?;
    let fresh = match claimed {
        ClaimedWrite::Fresh(run) => run,
        ClaimedWrite::Recorded(outcome) => {
            replay_authorized(state, tx, &context, WriteMode::Change).await?;
            let result_id = outcome.result_ids.first().copied().ok_or_else(|| {
                PeopleError::Internal(anyhow::anyhow!("missing replay result ID"))
            })?;
            return read_person_state(
                state,
                &caller.tenant_id,
                &context,
                result_id,
                outcome.status,
            )
            .await;
        }
    };
    let (person, role) = run_fresh_write(state, tx, fresh, context.target_id, async |write| {
        run_person_change(write, &context, body).await
    })
    .await?;
    Ok(ChangedPerson::builder()
        .status(StatusCode::OK)
        .person(person)
        .role(role)
        .build())
}

pub(crate) async fn remove_person(
    state: &AuthState,
    caller: &PersonCaller,
    target: PeopleTarget,
) -> Result<StatusCode, PeopleError> {
    let context = WriteContext::new(caller, target)?;
    let keyed = context
        .key
        .map(|key| build_keyed_write(state, &context, Method::DELETE, key, None))
        .transpose()?;
    let (tx, claimed) = begin_and_claim(state, keyed.as_ref()).await?;
    let fresh = match claimed {
        ClaimedWrite::Fresh(run) => run,
        ClaimedWrite::Recorded(outcome) => {
            replay_authorized(state, tx, &context, WriteMode::Remove).await?;
            return status_from_u16(outcome.status);
        }
    };
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    run_fresh_write(state, tx, fresh, context.target_id, async |write| {
        run_person_removal(write, state, &context, now).await
    })
    .await?;
    Ok(StatusCode::OK)
}

const PEOPLE_ROUTE: &str = "/v1/namespaces/{namespace}/people/{person}";

#[derive(Clone, Copy)]
enum WriteMode {
    Change,
    Remove,
}

impl WriteMode {
    const fn operation(self) -> WriteOperation {
        match self {
            Self::Change => WriteOperation::ChangePerson,
            Self::Remove => WriteOperation::RemovePerson,
        }
    }
}

pub(crate) enum ClaimedWrite {
    Fresh(Option<FreshRun>),
    Recorded(RecordedOutcome),
}

#[derive(Debug, Error)]
enum PeopleExit {
    #[error(transparent)]
    Admin(#[from] PeopleError),
    #[error("replayed")]
    Replay,
}

impl From<anyhow::Error> for PeopleExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Admin(PeopleError::Internal(error))
    }
}

impl From<CallerError> for PeopleExit {
    fn from(error: CallerError) -> Self {
        Self::Admin(PeopleError::Caller(error))
    }
}

impl From<DbErr> for PeopleExit {
    fn from(error: DbErr) -> Self {
        Self::Admin(PeopleError::Database(error))
    }
}

struct WriteContext {
    library_caller: Caller,
    actor_account_id: Uuid,
    actor_person_id: Uuid,
    tenant_uuid: Uuid,
    namespace: Namespace,
    target_id: Uuid,
    target_id_str: String,
    key: Option<IdempotencyKey>,
}

impl WriteContext {
    fn new(caller: &PersonCaller, target: PeopleTarget) -> Result<Self, PeopleError> {
        Ok(Self {
            library_caller: Caller {
                account_id: None,
                org_role: caller.org_role,
                person_id: caller.person_id.clone(),
                agent: None,
                agent_sign_in_id: None,
                tenant_id: caller.tenant_id.clone(),
                tenant_kind: caller.tenant_kind,
                channel: Some(lorebay_core::ActorChannel::WebApi),
            },
            actor_account_id: require_stored_id(&caller.account_id)?,
            actor_person_id: require_stored_id(&caller.person_id)?,
            tenant_uuid: require_stored_id(&caller.tenant_id)?,
            namespace: target.namespace,
            target_id: target.person_id,
            target_id_str: target.person_id.to_string(),
            key: target.key,
        })
    }
}

struct LockedTarget {
    actor_link: Option<account_person::Model>,
    target_link: Option<account_person::Model>,
}

fn build_keyed_write(
    state: &AuthState,
    context: &WriteContext,
    method: Method,
    key: IdempotencyKey,
    body: Option<&ChangePersonBody>,
) -> Result<KeyedWrite, PeopleError> {
    let call = RouteCall::builder()
        .method(method.as_str())
        .route(PEOPLE_ROUTE)
        .tenant_id(Some(context.tenant_uuid))
        .object_ids(vec![context.target_id])
        .build();
    let digest = match body {
        Some(body) => RequestDigest::of(&call, body),
        None => RequestDigest::route_only(&call),
    }
    .map_err(|error| PeopleError::Internal(error.into()))?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(context.actor_account_id))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(state.clock.now())
        .build())
}

pub(crate) async fn begin_and_claim(
    state: &AuthState,
    keyed: Option<&KeyedWrite>,
) -> Result<(DatabaseTransaction, ClaimedWrite), PeopleError> {
    let tx = state.database.begin_write().await?;
    let Some(keyed) = keyed else {
        return Ok((tx, ClaimedWrite::Fresh(None)));
    };
    match claim_write(&tx, keyed).await {
        Ok(Claim::Fresh(run)) => Ok((tx, ClaimedWrite::Fresh(Some(run)))),
        Ok(Claim::Recorded(outcome)) => Ok((tx, ClaimedWrite::Recorded(outcome))),
        Err(error) => {
            rollback(tx, "idempotency claim").await;
            Err(error.into())
        }
    }
}

async fn replay_authorized(
    state: &AuthState,
    tx: DatabaseTransaction,
    context: &WriteContext,
    mode: WriteMode,
) -> Result<(), PeopleError> {
    let result = state
        .library
        .run_write_in_transaction(&tx, async |write| {
            write
                .ask_caller_policy(&context.library_caller, mode.operation())
                .await??;
            let actor_link = AccountPersonRepository {
                connection: write.transaction(),
            }
            .by_account_and_tenant(context.actor_account_id, context.tenant_uuid)
            .await?;
            ensure_active_actor(write.transaction(), &actor_link, context).await?;
            ensure_permission(mode, &actor_link, context)?;
            Err::<(), PeopleExit>(PeopleExit::Replay)
        })
        .await;
    rollback(tx, "idempotent replay").await;
    match result {
        Err(PeopleExit::Replay) => Ok(()),
        Err(PeopleExit::Admin(error)) => Err(error),
        Ok(_) => Err(PeopleError::Internal(anyhow::anyhow!(
            "replay must exit without committing"
        ))),
    }
}

async fn run_fresh_write<T>(
    state: &AuthState,
    tx: DatabaseTransaction,
    fresh: Option<FreshRun>,
    person_id: Uuid,
    work: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, PeopleError>,
) -> Result<T, PeopleError> {
    let outcome = match state.library.run_write_in_transaction(&tx, work).await {
        Ok(outcome) => outcome,
        Err(error) => {
            rollback(tx, "people write").await;
            return Err(error);
        }
    };
    if let Some(run) = fresh
        && let Err(error) = record_done(run, &tx, person_id).await
    {
        rollback(tx, "idempotency record").await;
        return Err(error);
    }
    state
        .library
        .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
        .await?;
    Ok(outcome.value)
}

async fn run_person_change(
    write: &mut Write<'_>,
    context: &WriteContext,
    body: ChangePersonBody,
) -> Result<(Person, Option<String>), PeopleError> {
    let (target_link, target_person) =
        lock_and_authorize(write, context, WriteMode::Change).await?;
    if target_person.removed_at.is_some() {
        return Err(PeopleError::NotFound);
    }
    let (role, role_change) = apply_role_change(
        write.transaction(),
        context.tenant_uuid,
        &target_link,
        body.role,
    )
    .await?;
    let name = body.name.unwrap_or(target_person.name);
    let details = PersonDetails::new(target_person.username, name)?;
    let person = change_person_as(
        write,
        &context.library_caller,
        &context.target_id_str,
        PersonChange::builder()
            .details(details)
            .role(role_change)
            .build(),
    )
    .await?;
    Ok((person, role))
}

async fn run_person_removal(
    write: &mut Write<'_>,
    state: &AuthState,
    context: &WriteContext,
    now: i64,
) -> Result<(), PeopleError> {
    let (target_link, target_person) =
        lock_and_authorize(write, context, WriteMode::Remove).await?;
    if context.namespace.kind == TenantKind::Personal {
        return Err(PeopleError::PersonalNamespace {
            name: context.namespace.name.clone(),
        });
    }
    if context.namespace.kind == TenantKind::Org && state.people_source == PeopleSource::UsersFile {
        return Err(PeopleError::UsersFile {
            name: context.namespace.name.clone(),
        });
    }
    let already_removed = target_person.removed_at.is_some();
    if !already_removed {
        end_tenant_credentials(
            &state.library,
            write.transaction(),
            (target_link.tenant_id, Some(target_link.account_id)),
            CliTenantEnding::Retain {
                now,
                reason: CliSignInEndReason::Removed,
            },
            super::tenant_deletion::AgentTenantEnding::Retain(
                super::agent_ending::AgentEnding::new(
                    now,
                    if context.target_id_str == context.library_caller.person_id() {
                        "left"
                    } else {
                        "removed"
                    },
                    Some(require_stored_id(context.library_caller.person_id())?),
                ),
            ),
        )
        .await?;
    }
    remove_person_as(write, &context.library_caller, &context.target_id_str).await?;
    Ok(())
}

async fn lock_and_authorize(
    write: &mut Write<'_>,
    context: &WriteContext,
    mode: WriteMode,
) -> Result<(account_person::Model, Person), PeopleError> {
    write
        .ask_caller_policy(&context.library_caller, mode.operation())
        .await??;
    let pre_link = AccountPersonRepository {
        connection: write.transaction(),
    }
    .by_person(context.tenant_uuid, context.target_id)
    .await?;
    let target_account_id = pre_link.map(|link| link.account_id);
    let locked = acquire_locks(write.transaction(), context, target_account_id, mode).await?;
    ensure_active_actor(write.transaction(), &locked.actor_link, context).await?;
    ensure_permission(mode, &locked.actor_link, context)?;
    let Some(target_link) = locked
        .target_link
        .filter(|link| link.person_id == context.target_id)
    else {
        return Err(PeopleError::NotFound);
    };
    let Some(target_person) = person_by_id(
        write.transaction(),
        &context.library_caller.tenant_id,
        &context.target_id_str,
    )
    .await?
    else {
        return Err(PeopleError::NotFound);
    };
    Ok((target_link, target_person))
}

async fn acquire_locks(
    tx: &DatabaseTransaction,
    context: &WriteContext,
    target_account_id: Option<Uuid>,
    mode: WriteMode,
) -> Result<LockedTarget, PeopleError> {
    lock_accounts(tx, context.actor_account_id, target_account_id).await?;
    lock_tenant_for_person_change(tx, &context.library_caller.tenant_id).await?;
    let links = AccountPersonRepository { connection: tx };
    let (actor_link, target_link) = match target_account_id {
        Some(target_acct) if target_acct == context.actor_account_id => {
            let row = lock_target_link(&links, target_acct, context.tenant_uuid, mode).await?;
            (row.clone(), row)
        }
        Some(target_acct) if context.actor_person_id < context.target_id => {
            let actor = links
                .lock_share(context.actor_account_id, context.tenant_uuid)
                .await?;
            let target = lock_target_link(&links, target_acct, context.tenant_uuid, mode).await?;
            (actor, target)
        }
        Some(target_acct) => {
            let target = lock_target_link(&links, target_acct, context.tenant_uuid, mode).await?;
            let actor = links
                .lock_share(context.actor_account_id, context.tenant_uuid)
                .await?;
            (actor, target)
        }
        None => {
            let actor = links
                .lock_share(context.actor_account_id, context.tenant_uuid)
                .await?;
            (actor, None)
        }
    };
    Ok(LockedTarget {
        actor_link,
        target_link,
    })
}

async fn lock_accounts(
    tx: &DatabaseTransaction,
    actor_account_id: Uuid,
    target_account_id: Option<Uuid>,
) -> Result<(), DbErr> {
    let accounts = AccountRepository { connection: tx };
    match target_account_id {
        Some(other) if other < actor_account_id => {
            accounts.lock_key_share(other).await?;
            accounts.lock_key_share(actor_account_id).await?;
        }
        Some(other) if other > actor_account_id => {
            accounts.lock_key_share(actor_account_id).await?;
            accounts.lock_key_share(other).await?;
        }
        _ => {
            accounts.lock_key_share(actor_account_id).await?;
        }
    }
    Ok(())
}

async fn lock_target_link(
    links: &AccountPersonRepository<'_, DatabaseTransaction>,
    account_id: Uuid,
    tenant_id: Uuid,
    mode: WriteMode,
) -> Result<Option<account_person::Model>, DbErr> {
    match mode {
        WriteMode::Change => links.lock_no_key_update(account_id, tenant_id).await,
        WriteMode::Remove => links.lock_for_removal(account_id, tenant_id).await,
    }
}

async fn ensure_active_actor(
    tx: &DatabaseTransaction,
    actor_link: &Option<account_person::Model>,
    context: &WriteContext,
) -> Result<(), PeopleError> {
    let matching = actor_link
        .as_ref()
        .filter(|link| link.person_id == context.actor_person_id)
        .cloned();
    let active = active_linked_person(tx, &context.library_caller.tenant_id, matching).await?;
    if active.is_some_and(|person| person.id == context.library_caller.person_id) {
        Ok(())
    } else {
        Err(PeopleError::NotFound)
    }
}

fn ensure_permission(
    mode: WriteMode,
    actor_link: &Option<account_person::Model>,
    context: &WriteContext,
) -> Result<(), PeopleError> {
    let is_admin =
        actor_link.as_ref().and_then(|link| link.role.as_deref()) == Some(OrgRole::Admin.as_str());
    let allowed = match mode {
        WriteMode::Change => is_admin,
        WriteMode::Remove => is_admin || context.actor_person_id == context.target_id,
    };
    if allowed {
        Ok(())
    } else {
        Err(PeopleError::RoleNotAllowed {
            tenant_name: context.namespace.name.clone(),
        })
    }
}

async fn apply_role_change(
    tx: &DatabaseTransaction,
    tenant_uuid: Uuid,
    target_link: &account_person::Model,
    requested_role: Option<OrgRole>,
) -> Result<(Option<String>, RoleChange), DbErr> {
    let Some(new_role) = requested_role else {
        return Ok((target_link.role.clone(), RoleChange::Unchanged));
    };
    let role_str = new_role.as_str();
    if target_link.role.as_deref() == Some(role_str) {
        return Ok((target_link.role.clone(), RoleChange::Unchanged));
    }
    let updated = AccountPersonRepository { connection: tx }
        .set_role(target_link.account_id, tenant_uuid, role_str)
        .await?;
    Ok((updated.role, RoleChange::Changed))
}

async fn read_person_state(
    state: &AuthState,
    tenant_id: &str,
    context: &WriteContext,
    person_id: Uuid,
    status: u16,
) -> Result<ChangedPerson, PeopleError> {
    let status = status_from_u16(status)?;
    let read_tx = begin_read(state.database.connection()).await?;
    let person = person_by_id(&read_tx, tenant_id, &person_id.to_string()).await?;
    let link = AccountPersonRepository {
        connection: &read_tx,
    }
    .by_person(context.tenant_uuid, person_id)
    .await?;
    read_tx.commit().await?;
    let Some(person) = person else {
        return Err(PeopleError::NotFound);
    };
    Ok(ChangedPerson::builder()
        .status(status)
        .person(person)
        .role(link.and_then(|link| link.role))
        .build())
}

async fn record_done(
    run: FreshRun,
    tx: &DatabaseTransaction,
    person_id: Uuid,
) -> Result<(), PeopleError> {
    let outcome = RecordedOutcome::builder()
        .status(StatusCode::OK.as_u16())
        .result_ids(from_ref(&person_id).to_vec())
        .build();
    run.record(tx, &outcome).await?;
    Ok(())
}

fn status_from_u16(status: u16) -> Result<StatusCode, PeopleError> {
    StatusCode::from_u16(status)
        .map_err(|error| PeopleError::Internal(anyhow::anyhow!("invalid recorded status: {error}")))
}

pub(crate) async fn rollback(tx: DatabaseTransaction, action: &'static str) {
    if let Err(error) = tx.rollback().await {
        tracing::warn!(%error, action, "could not roll back transaction");
    }
}
