use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use anyhow::anyhow;
use chrono::{DateTime, Utc};
use lorebay_http::{ApiTime, KeyedWrite, RouteCall};
use lorebay_messages::{Catalogs, Message, TimeStyle, Value, message};
use lorebay_storage::{
    ErasureCause, Scope, ScopeChain, ScopeKind, StorageError, covering_tombstones,
    fence_tombstones, sealed_len,
};
use sea_orm::{ActiveModelTrait, DatabaseTransaction, DbErr, Set};
use serde::Serialize;
use serde_json::json;
use thiserror::Error;
use utoipa::ToSchema;
use uuid::Uuid;

use super::agent_file_stores::{content_bytes, object_location};
use super::request_decide::{database_now, live_database_now};
use super::space_access::{READ_ROLES, check_active_person, check_space};
use super::stored::{require_stored_id, stored_id};
use crate::entity::export::{ActiveModel, Model};
use crate::messages;
use crate::operation::object_refs;
use crate::repository::{ExportRepository, PersonRepository, TenantRepository, export_read_guard};
use crate::{
    AgentFileContent, AgentFileError, Allowance, ByteRange, CallContext, CallOperation, CallTarget,
    Caller, CallerError, CallerPolicy, FileStreams, FreshAction, FreshAsk, FreshNeed, LibraryState,
    NamespaceName, OperationAccess, OperationHandle, Refusal, RefusalKind, SpaceAccessError,
    SpaceRole, TenantError, TenantKind, Write, WriteOperation, WriteSubject, lock_tenant_for_write,
    namespace_name,
};

// An expired export still reads as expired for a day before its row goes.
pub(super) const KEPT_PAST_EXPIRY: Duration = Duration::from_secs(86_400);
const GET_EXPORT_CONTENT: &str = "get_export_content";

/// A space named by slug or ID, or the caller's entire namespace.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportScope<'a> {
    Namespace,
    Space(&'a str),
}

impl<'a> ExportScope<'a> {
    fn space(self) -> Option<&'a str> {
        match self {
            Self::Space(space) => Some(space),
            Self::Namespace => None,
        }
    }

    fn target(self) -> CallTarget<'a> {
        self.space().map_or(CallTarget::None, CallTarget::Space)
    }
}

/// A read by ID or by the caller's newest export of a scope.
#[derive(Clone, Copy, Debug)]
pub enum ExportRead<'a> {
    Id(&'a str),
    Scope(ExportScope<'a>),
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportScopeKind {
    Namespace,
    Space,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportState {
    /// No file was made in the time a build has.
    Failed,
    Ready,
    Running,
    Voided,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct ExportProgress {
    pub done: i64,
    pub total: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Export {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub scope: ExportScopeKind,
    pub namespace: String,
    pub space: Option<String>,
    pub name: String,
    pub state: ExportState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<u64>,
    pub progress: Option<ExportProgress>,
    #[schema(value_type = String, format = "uuid")]
    pub started_by: Uuid,
    pub started_at: ApiTime,
    pub ready_at: Option<ApiTime>,
    pub expires_at: Option<ApiTime>,
    pub size: Option<i64>,
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ExportError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{}", self.message().english())]
    Expired,
    #[error(transparent)]
    File(#[from] AgentFileError),
    #[error("{}", self.message().english())]
    IdempotencyKeyRequired,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    NotStarter { starter: Option<String> },
    #[error("{}", self.message().english())]
    Running {
        name: String,
        starter: Option<String>,
        time: DateTime<Utc>,
    },
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("{}", self.message().english())]
    Voided { name: String },
    #[error("{}", self.message().english())]
    VoidedSpaceDeleted,
}

impl ExportError {
    /// The refusal's words; empty for failures answered as server or storage errors.
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) | Self::Storage(_) => Message::default(),
            Self::Expired => message!(messages, "core-export-expired"),
            Self::File(error) => error.message(),
            Self::IdempotencyKeyRequired => {
                message!(messages, "core-export-idempotency-key-required")
            }
            Self::NotFound => message!(messages, "core-export-not-found"),
            Self::NotStarter {
                starter: Some(starter),
            } => message!(
                messages,
                "core-export-not-starter",
                starter = Value::Text(starter.clone()),
            ),
            Self::NotStarter { starter: None } => {
                message!(messages, "core-export-not-starter-former")
            }
            Self::Running {
                name,
                starter: Some(starter),
                time,
            } => message!(
                messages,
                "core-export-running",
                name = Value::Text(name.clone()),
                starter = Value::Text(starter.clone()),
                time = Value::Time {
                    at: *time,
                    zone: None,
                    style: TimeStyle::Time,
                },
            ),
            Self::Running {
                name,
                starter: None,
                time,
            } => message!(
                messages,
                "core-export-running-former",
                name = Value::Text(name.clone()),
                time = Value::Time {
                    at: *time,
                    zone: None,
                    style: TimeStyle::Time,
                },
            ),
            Self::Tenant(error) => error.message(),
            Self::Voided { name } => message!(
                messages,
                "core-export-voided",
                name = Value::Text(name.clone()),
            ),
            Self::VoidedSpaceDeleted => message!(messages, "core-export-voided-space-deleted"),
        }
    }
}

struct ScopeAccess {
    namespace: String,
    name: String,
    /// The person whose own org `name` words, where the export holds one.
    own_org_of: Option<String>,
    space: Option<(Uuid, String, SpaceRole)>,
    personal_owner: Option<Uuid>,
    space_deleted: bool,
}

impl ScopeAccess {
    fn space_id(&self) -> Option<Uuid> {
        self.space.as_ref().map(|(id, _, _)| *id)
    }

    fn answer(self, row: Model, voided: bool, now: DateTime<Utc>) -> Export {
        let state = if voided || self.space_deleted {
            ExportState::Voided
        } else if row.ready_at.is_some() {
            ExportState::Ready
        } else if has_ended(&row, now) {
            ExportState::Failed
        } else {
            ExportState::Running
        };
        Export {
            id: row.id,
            scope: if self.space_deleted || row.space_id.is_some() {
                ExportScopeKind::Space
            } else {
                ExportScopeKind::Namespace
            },
            namespace: self.namespace,
            space: (!self.space_deleted)
                .then(|| self.space.map(|(_, slug, _)| slug))
                .flatten(),
            name: if self.space_deleted {
                String::new()
            } else {
                self.name
            },
            state,
            interval: matches!(state, ExportState::Running)
                .then_some(crate::EXPORT_POLL_INTERVAL_SECONDS),
            progress: row
                .progress_done
                .zip(row.progress_total)
                .filter(|_| matches!(state, ExportState::Running))
                .map(|(done, total)| ExportProgress { done, total }),
            started_by: row.started_by,
            started_at: ApiTime(row.started_at.with_timezone(&Utc)),
            ready_at: row.ready_at.map(|time| ApiTime(time.with_timezone(&Utc))),
            expires_at: row.expires_at.map(|time| ApiTime(time.with_timezone(&Utc))),
            size: row.size,
        }
    }
}

/// Starts one export after checking freshness for the claimed idempotency key.
pub async fn create_export_in(
    write: &mut Write<'_>,
    caller: &Caller,
    scope: ExportScope<'_>,
    keyed: Option<&KeyedWrite>,
) -> Result<Export, ExportError> {
    caller.person()?;
    write
        .begin_operation_on(
            caller,
            WriteOperation::CreateExport,
            scope.target(),
            (scope == ExportScope::Namespace).then_some(WriteSubject::Tenant(&caller.tenant_id)),
        )
        .await??;
    lock_tenant_for_write(write.transaction(), &caller.tenant_id).await?;
    let access = scope_access(write.access(), caller, scope).await?;
    let policy = write.state().caller_policy();
    require_export_permission(policy, write.transaction(), caller, &access).await?;
    let keyed = keyed.ok_or(ExportError::IdempotencyKeyRequired)?;
    write
        .state()
        .require_fresh_sign_in(
            write.transaction(),
            caller,
            FreshAsk {
                need: FreshNeed::Write(keyed),
                action: FreshAction {
                    operation: "create_export",
                    step: "step.create_export",
                    target: &access.name,
                },
            },
        )
        .await
        .map_err(fresh_sign_in_error)?;

    insert_export(write, caller, access).await
}

async fn insert_export(
    write: &mut Write<'_>,
    caller: &Caller,
    access: ScopeAccess,
) -> Result<Export, ExportError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let space = access.space_id();
    let running_scope = space.map_or_else(|| "namespace".to_owned(), |id| id.to_string());
    let limit = write.state().settings().core.files.export_time_limit;
    // Start times order a scope's exports against finish times, so both need subseconds.
    let now = live_database_now(write.transaction()).await?;
    // Tombstones ahead of the durable cursor can still be in flight when an export starts.
    let position = super::export_revocation::load_position(write.transaction(), None).await?;
    let revocation_since = position
        .tombstone_created_at
        .unwrap_or(DateTime::UNIX_EPOCH.fixed_offset());
    let row = Model {
        id: Uuid::now_v7(),
        tenant_id: tenant,
        space_id: space,
        space_deleted: false,
        running_scope: Some(running_scope.clone()),
        started_by: require_stored_id(caller.person_id())?,
        started_at: now.fixed_offset(),
        progress_done: Some(0),
        progress_total: Some(0),
        ready_at: None,
        expires_at: None,
        size: None,
        storage_key: None,
        retain_until: (now + limit).fixed_offset(),
        revoked_at: None,
        revoked_by_tombstone_id: None,
        caught_up_at: None,
        revocation_since,
        record_erasure_since: revocation_since,
    };
    let repository = ExportRepository::builder()
        .connection(write.transaction())
        .build();
    repository
        .release_voided_or_lapsed(tenant, &running_scope, now.fixed_offset())
        .await?;
    if let Some(running) = insert_unless_running(&repository, &row, &running_scope).await? {
        return Err(ExportError::Running {
            starter: starter_name(write.transaction(), &running).await?,
            time: running.started_at.to_utc(),
            name: access.name,
        });
    }
    let row = fence_export(write.transaction(), row).await?;
    let answer = access.answer(row, false, now);
    write.record_export_created(
        &caller.tenant_id,
        now,
        (
            vec![object_refs("export", answer.id, space)],
            BTreeMap::from([("scope".into(), json!(answer.scope))]),
        ),
    );
    Ok(answer)
}

async fn fence_export(tx: &DatabaseTransaction, row: Model) -> Result<Model, ExportError> {
    let Some(sample) = fence_tombstones(tx).await? else {
        return Ok(row);
    };
    // The try-lock follows all shared row locks; only this new row is updated afterwards.
    Ok(ActiveModel {
        id: Set(row.id),
        record_erasure_since: Set(Ord::max(row.revocation_since, sample)),
        ..Default::default()
    }
    .update(tx)
    .await?)
}

/// The export already running in the row's scope, or none once the row is saved.
async fn insert_unless_running(
    repository: &ExportRepository<'_, DatabaseTransaction>,
    row: &Model,
    scope: &str,
) -> Result<Option<Model>, ExportError> {
    // On Postgres the running export can end between the two statements, so insert once more.
    for _ in 0..2 {
        if repository
            .insert_if_free(ActiveModel::from(row.clone()))
            .await?
        {
            return Ok(None);
        }
        if let Some(running) = repository.running(row.tenant_id, scope).await? {
            return Ok(Some(running));
        }
    }
    Err(anyhow!("The conflicting running export is missing").into())
}

pub(super) async fn authorize_export_repeat(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    target: CallTarget<'_>,
) -> Result<(), crate::SpaceError> {
    let scope = match target {
        CallTarget::Space(space) => ExportScope::Space(space),
        _ => ExportScope::Namespace,
    };
    let access = scope_access(OperationAccess::Read(handle), caller, scope)
        .await
        .map_err(|error| match error {
            ExportError::Access(error) => crate::SpaceError::Access(error),
            ExportError::Tenant(error) => crate::SpaceError::Tenant(error),
            error => anyhow::Error::from(error).into(),
        })?;
    require_export_permission(state.caller_policy(), handle.transaction(), caller, &access)
        .await
        .map_err(|error| match error {
            ExportError::Caller(error) => error.into(),
            error => anyhow::Error::from(error).into(),
        })
}

async fn require_export_permission(
    policy: &dyn CallerPolicy,
    tx: &DatabaseTransaction,
    caller: &Caller,
    access: &ScopeAccess,
) -> Result<(), ExportError> {
    let sentence = if let Some((_, _, role)) = &access.space {
        if *role == SpaceRole::Owner {
            return Ok(());
        }
        message!(
            messages,
            "core-export-role-space-owner",
            name = Value::Text(access.name.clone()),
        )
    } else {
        let permitted = match caller.tenant_kind {
            TenantKind::Personal => stored_id(caller.person_id()) == access.personal_owner,
            TenantKind::Org => policy
                .permissions(tx, caller)
                .await?
                .iter()
                .any(|permission| permission == "export_org"),
        };
        if permitted {
            return Ok(());
        }
        message!(
            messages,
            "core-export-role-org-permission",
            name = Value::Text(access.name.clone()),
        )
    };
    Err(CallerError::Refused(Refusal {
        kind: RefusalKind::Rule,
        code: "access.role_not_allowed",
        sentence,
        members: Default::default(),
    })
    .into())
}

async fn scope_access(
    access: OperationAccess<'_>,
    caller: &Caller,
    scope: ExportScope<'_>,
) -> Result<ScopeAccess, ExportError> {
    let handle = access.handle();
    check_active_person(handle, caller).await?;
    let tenant = TenantRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(&caller.tenant_id)
        .await?
        .ok_or(TenantError::NotFound)?;
    let NamespaceName {
        mut name,
        person_name: mut own_org_of,
    } = namespace_name(caller.tenant_kind, tenant.name);
    let space = if let ExportScope::Space(space) = scope {
        let authorized = check_space(access, caller, space, READ_ROLES).await?;
        name = authorized.space.name;
        own_org_of = None;
        Some((authorized.space.id, authorized.slug, authorized.role))
    } else {
        if let Some(error) =
            super::space_access::token_outside_space(handle.transaction(), caller, None).await?
        {
            return Err(error.into());
        }
        None
    };
    Ok(ScopeAccess {
        name,
        own_org_of,
        namespace: tenant.slug,
        personal_owner: tenant.creator_person_id,
        space,
        space_deleted: false,
    })
}

async fn starter_name(tx: &DatabaseTransaction, row: &Model) -> Result<Option<String>, DbErr> {
    let person = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(&row.tenant_id.to_string(), &row.started_by.to_string())
        .await?;
    Ok(person.map(|person| person.name))
}

/// Reads an export for its starter, who must still be able to export it; an expired one is not found.
pub async fn get_export(
    state: &LibraryState,
    caller: &Caller,
    read: ExportRead<'_>,
) -> Result<Export, ExportError> {
    let ReadExport {
        row,
        access,
        voided,
        now,
    } = read_export(state, caller, read, false).await?;
    Ok(access.answer(row, voided, now))
}

struct ReadExport {
    row: Model,
    access: ScopeAccess,
    voided: bool,
    now: DateTime<Utc>,
}

async fn read_export(
    state: &LibraryState,
    caller: &Caller,
    read: ExportRead<'_>,
    content: bool,
) -> Result<ReadExport, ExportError> {
    caller.person()?;
    let target = match read {
        ExportRead::Id(_) => CallTarget::None,
        ExportRead::Scope(scope) => scope.target(),
    };
    let operation = if content {
        GET_EXPORT_CONTENT
    } else {
        "get_export"
    };
    state
        .run_read(caller, operation, target, async |handle| {
            let tx = handle.transaction();
            let connection = ExportRepository::builder().connection(tx).build();
            let now = database_now(tx).await?;
            let policy = state.caller_policy();
            let (row, access) = own_export(policy, handle, caller, read, now).await?;
            // Voided outranks expired, and nobody signs in again for a file they can't have.
            if content && access.space_deleted {
                return Err(ExportError::VoidedSpaceDeleted);
            }
            let voided = access.space_deleted || connection.is_voided(&row).await?;
            if content && voided {
                return Err(ExportError::Voided { name: access.name });
            }
            if !voided && has_ended(&row, now) {
                match (content, row.ready_at) {
                    (true, Some(_)) => return Err(ExportError::Expired),
                    // Reported as failed.
                    (false, None) => (),
                    _ => return Err(ExportError::NotFound),
                }
            }
            if content {
                require_fresh_content(state, tx, caller, &row, &access.name).await?;
            }
            Ok(ReadExport {
                row,
                access,
                voided,
                now,
            })
        })
        .await
}

/// The export for its starter, while they may still export what it holds.
async fn own_export(
    policy: &dyn CallerPolicy,
    handle: OperationHandle<'_>,
    caller: &Caller,
    read: ExportRead<'_>,
    now: DateTime<Utc>,
) -> Result<(Model, ScopeAccess), ExportError> {
    let tx = handle.transaction();
    let tenant = require_stored_id(&caller.tenant_id)?;
    let person = require_stored_id(caller.person_id())?;
    let (row, access) = export_for_read(handle, caller, read, (tenant, person)).await?;
    if access.space_deleted {
        if row.started_by != person {
            return Err(ExportError::NotFound);
        }
        return Ok((row, access));
    }
    if row.started_by != person {
        // Only its starter learns what became of an export once its time is over.
        if has_ended(&row, now) {
            return Err(ExportError::NotFound);
        }
        return Err(ExportError::NotStarter {
            starter: starter_name(tx, &row).await?,
        });
    }
    match require_export_permission(policy, tx, caller, &access).await {
        Err(ExportError::Caller(CallerError::Refused(_))) => return Err(ExportError::NotFound),
        result => result?,
    }
    Ok((row, access))
}

/// The exports among `ids` that the person could save now, each with the name of what it holds:
/// the space's or org's own, or, with `TenantKind::Personal`, that of the person whose own org it
/// holds.
pub async fn savable_exports_in(
    tx: &DatabaseTransaction,
    (policy, catalogs): (&dyn CallerPolicy, &Catalogs),
    caller: &Caller,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, (TenantKind, String)>, ExportError> {
    let mut savable = HashMap::new();
    let download = CallContext {
        caller,
        operation: CallOperation::Read(GET_EXPORT_CONTENT),
        target: CallTarget::None,
        space: None,
        person_add: None,
        new_agent: false,
        host_kind: None,
    };
    if ids.is_empty()
        || caller.person().is_err()
        || caller.token.is_some()
        || policy.allow(tx, &download).await? != Allowance::Allowed
    {
        return Ok(savable);
    }
    let handle = OperationHandle::Read(tx, catalogs);
    let repository = ExportRepository::builder().connection(tx).build();
    let now = database_now(tx).await?;
    // Each export has its own scope to check, and the mails sent together hold few.
    for &id in ids {
        let read = ExportRead::Id(&id.to_string());
        match own_export(policy, handle, caller, read, now).await {
            Ok((row, access)) => {
                if access.space_deleted {
                    continue;
                }
                let stored = row.ready_at.is_some() && row.storage_key.is_some();
                let stored = stored && !has_ended(&row, now);
                if stored && !repository.is_voided(&row).await? {
                    let named = match access.own_org_of {
                        Some(person) => (TenantKind::Personal, person),
                        None => (TenantKind::Org, access.name),
                    };
                    savable.insert(id, named);
                }
            }
            Err(
                ExportError::NotFound
                | ExportError::NotStarter { .. }
                | ExportError::Tenant(TenantError::NotFound)
                | ExportError::Access(
                    SpaceAccessError::NotFound | SpaceAccessError::Tenant(TenantError::NotFound),
                ),
            ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(savable)
}

async fn export_for_read(
    handle: OperationHandle<'_>,
    caller: &Caller,
    read: ExportRead<'_>,
    (tenant, person): (Uuid, Uuid),
) -> Result<(Model, ScopeAccess), ExportError> {
    let connection = ExportRepository::builder()
        .connection(handle.transaction())
        .build();
    match read {
        ExportRead::Id(id) => {
            let row = connection
                .by_id(tenant, stored_id(id).ok_or(ExportError::NotFound)?)
                .await?
                .ok_or(ExportError::NotFound)?;
            if space_was_deleted(handle.transaction(), &row).await? {
                check_active_person(handle, caller).await?;
                let namespace = TenantRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(&caller.tenant_id)
                    .await?
                    .ok_or(TenantError::NotFound)?
                    .slug;
                return Ok((
                    row,
                    ScopeAccess {
                        namespace,
                        name: String::new(),
                        own_org_of: None,
                        space: None,
                        personal_owner: None,
                        space_deleted: true,
                    },
                ));
            }
            let space = row.space_id.map(|id| id.to_string());
            let scope = space
                .as_deref()
                .map_or(ExportScope::Namespace, ExportScope::Space);
            let access = scope_access(OperationAccess::Read(handle), caller, scope).await?;
            Ok((row, access))
        }
        ExportRead::Scope(scope) => {
            let access = scope_access(OperationAccess::Read(handle), caller, scope).await?;
            let row = connection
                .newest(tenant, person, access.space_id())
                .await?
                .ok_or(ExportError::NotFound)?;
            Ok((row, access))
        }
    }
}

async fn space_was_deleted(tx: &DatabaseTransaction, row: &Model) -> Result<bool, ExportError> {
    if row.space_deleted {
        return Ok(true);
    }
    let Some(space_id) = row.space_id else {
        return Ok(false);
    };
    Ok(covering_tombstones(
        tx,
        &[Scope {
            kind: ScopeKind::Space,
            id: space_id,
        }],
    )
    .await?
    .iter()
    .any(|tombstone| tombstone.cause == ErasureCause::Deletion))
}

/// Whether a ready export is past its keeping, or an unready one past its build.
fn has_ended(row: &Model, now: DateTime<Utc>) -> bool {
    row.expires_at.unwrap_or(row.retain_until) <= now
}

async fn require_fresh_content(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    row: &Model,
    target: &str,
) -> Result<(), ExportError> {
    let call = RouteCall::builder()
        .method("GET")
        .route("/v1/namespaces/{namespace}/exports/{export}/content")
        .tenant_id(row.tenant_id)
        .object_ids([row.id])
        .build();
    state
        .require_fresh_sign_in(
            tx,
            caller,
            FreshAsk {
                need: FreshNeed::Read(&call, ""),
                action: FreshAction {
                    operation: GET_EXPORT_CONTENT,
                    step: "step.save_export",
                    target,
                },
            },
        )
        .await
        .map_err(fresh_sign_in_error)
}

fn fresh_sign_in_error(error: anyhow::Error) -> ExportError {
    match error.downcast::<CallerError>() {
        Ok(error) => error.into(),
        Err(error) => error.into(),
    }
}

/// Checks freshness before streaming the ready ZIP or the requested byte range.
pub async fn read_export_content(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    id: &str,
    range: Option<ByteRange>,
) -> Result<AgentFileContent, ExportError> {
    let ReadExport {
        row, access, now, ..
    } = read_export(state, caller, ExportRead::Id(id), true).await?;
    let ready = row.ready_at.ok_or(ExportError::NotFound)?;
    let key = match streams
        .keys
        .for_read_guarded(
            &ScopeChain::new(export_scopes(&row))?,
            export_read_guard(&row, now),
        )
        .await
    {
        Err(StorageError::GuardRefused) => return Err(ExportError::Voided { name: access.name }),
        result => result?,
    };
    let stored = row.storage_key.as_deref().ok_or(ExportError::NotFound)?;
    let location = object_location(stored, lorebay_storage::ObjectKind::Exports)?
        .ok_or(StorageError::Corrupt)?;
    let size =
        u64::try_from(row.size.ok_or(StorageError::Corrupt)?).map_err(|_| StorageError::Corrupt)?;
    let range = range.and_then(|range| range.resolve(size));
    let bytes = content_bytes(streams, &key, &location, sealed_len(size), range.clone()).await?;
    let name = match &access.space {
        Some((_, slug, _)) => slug,
        None => &access.namespace,
    };
    Ok(AgentFileContent {
        file_name: format!("{name}-export-{}.zip", ready.format("%Y-%m-%d")),
        size,
        range,
        bytes,
    })
}

pub(super) fn export_scopes(row: &Model) -> Vec<Scope> {
    let mut scopes = vec![tenant_scope(row)];
    if let Some(id) = row.space_id {
        scopes.push(Scope {
            kind: ScopeKind::Space,
            id,
        });
    }
    scopes.push(Scope {
        kind: ScopeKind::Export,
        id: row.id,
    });
    scopes
}

pub(super) fn tenant_scope(row: &Model) -> Scope {
    Scope {
        kind: ScopeKind::Tenant,
        id: row.tenant_id,
    }
}
