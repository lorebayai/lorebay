use std::collections::{HashMap, HashSet};
use std::slice::from_ref;

use anyhow::Result;
use lorebay_storage::{ErasureCause, Scope as StorageScope, ScopeKind, covering_tombstones};
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::key::{KeyKind, parse_key};
use super::space_access::{
    READ_ROLES, SpaceAccessError, check_active_person, check_caller_namespace, check_space,
    roles_in_spaces,
};
use crate::entity::space_task;
use crate::operation::OperationAccess;
use crate::repository::{RESULT_BATCH, SpaceRepository, TaskRepository};
use crate::{
    Allowance, CallContext, CallOperation, CallTarget, Caller, CallerError, LibraryState,
    OperationHandle, Scope, TargetKind, TaskAccessError, TaskError, TenantError,
};

/// Space and optional live-view scopes resolved when opening a browser change stream.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LiveOpen {
    pub space_id: Option<Uuid>,
    pub live_view_id: Option<Uuid>,
}

/// Resolves the namespace, optional space, and optional live-view task in one read snapshot.
pub async fn resolve_live_open(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    space: Option<&str>,
    live_view: Option<&str>,
) -> Result<LiveOpen, TaskError> {
    let number = match (space, live_view) {
        (Some(_), Some(key)) => Some(parse_key(KeyKind::Task, key).ok_or(TaskError::NotFound)?),
        _ => None,
    };
    let target = space.map_or(CallTarget::None, CallTarget::Space);
    state
        .run_read(caller, "watch_changes", target, async |handle| {
            check_caller_namespace(handle.transaction(), caller, namespace)
                .await
                .map_err(SpaceAccessError::from)?;
            let Some(space) = space else {
                return Ok(LiveOpen::builder()
                    .space_id(None)
                    .live_view_id(None)
                    .build());
            };
            let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES)
                .await
                .map_err(TaskAccessError::from)?;
            let live_view_id = match number {
                Some(number) => Some(
                    TaskRepository::builder()
                        .connection(handle.transaction())
                        .build()
                        .by_number(&authorized.space.id.to_string(), number)
                        .await?
                        .map(|task| task.id)
                        .ok_or(TaskError::NotFound)?,
                ),
                None => None,
            };
            Ok(LiveOpen::builder()
                .space_id(Some(authorized.space.id))
                .live_view_id(live_view_id)
                .build())
        })
        .await
}

/// Checks all held scopes in one Core read snapshot, preserving their order.
pub async fn check_live_scopes(
    state: &LibraryState,
    caller: &Caller,
    scopes: &[Scope],
) -> Result<Vec<bool>> {
    state
        .run_server_read(async |handle| {
            let Some(caller) = active_live_caller(state, handle, caller).await? else {
                return Ok(vec![false; scopes.len()]);
            };
            let (task_spaces, allowed) = read_scope_spaces(handle, &caller, scopes).await?;
            let mut result = Vec::with_capacity(scopes.len());
            for scope in scopes {
                let (tenant, space) = match scope {
                    Scope::Tenant { tenant_id } => (Some(*tenant_id), None),
                    Scope::Space {
                        tenant_id,
                        space_id,
                    } => (Some(*tenant_id), Some(*space_id)),
                    Scope::LiveView {
                        tenant_id,
                        object_id,
                    } => (Some(*tenant_id), task_spaces.get(object_id).copied()),
                    _ => {
                        result.push(false);
                        continue;
                    }
                };
                let valid = tenant.is_some_and(|id| id.to_string() == caller.tenant_id)
                    && space.is_none_or(|id| allowed.contains(&id))
                    && (!matches!(scope, Scope::LiveView { .. }) || space.is_some());
                let target = space.map(|id| id.to_string());
                let policy = state
                    .allow_caller_policy(
                        handle.transaction(),
                        &CallContext {
                            caller: &caller,
                            operation: CallOperation::Read("watch_changes"),
                            target: target
                                .as_deref()
                                .map_or(CallTarget::None, CallTarget::Space),
                            space: None,
                            person_add: None,
                            new_agent: false,
                        },
                    )
                    .await?;
                result.push(valid && policy.is_ok());
            }
            Ok(result)
        })
        .await
}

/// Resolves readable task IDs in a space to bus scopes in one read snapshot.
/// Unknown and inaccessible IDs are omitted; surviving entries retain input order.
pub async fn resolve_viewer_scopes(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    ids: &[String],
) -> Result<Vec<(String, Uuid)>, TaskError> {
    state
        .run_read(
            caller,
            "list_viewers",
            CallTarget::Space(space),
            async |handle| {
                let authorized =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES)
                        .await
                        .map_err(crate::TaskAccessError::from)?;
                let mut decoded = ids
                    .iter()
                    .filter_map(|id| super::decode_task_id(id))
                    .collect::<Vec<_>>();
                decoded.sort_unstable();
                decoded.dedup();
                let tasks = TaskRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_random_ids(&authorized.space.id.to_string(), &decoded)
                    .await?;
                let by_id = tasks
                    .into_iter()
                    .map(|task| (super::encode_task_id(task.random_id), task.id))
                    .collect::<HashMap<_, _>>();
                Ok(ids
                    .iter()
                    .filter_map(|id| by_id.get(id).map(|object| (id.clone(), *object)))
                    .collect())
            },
        )
        .await
}

/// Resolves the task named on a presence route after checking its space access.
pub async fn resolve_task_viewer(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    task: &str,
) -> Result<Uuid, TaskError> {
    state
        .run_read(
            caller,
            "list_viewers",
            CallTarget::Space(space),
            async |handle| {
                Ok(super::tasks::task_in_space(handle, caller, space, task)
                    .await?
                    .id)
            },
        )
        .await
}

/// A record as erasure scopes and the caller policy each name it.
pub(super) struct ReadRecord {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub id: Uuid,
    pub target_id: String,
}

/// Returns the IDs of tasks not covered by a non-removal tombstone and readable by `caller`.
/// Callers must already have checked access to the tasks' spaces.
pub(super) async fn readable_live_tasks(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: Option<&Caller>,
    tasks: &[space_task::Model],
) -> Result<HashSet<Uuid>> {
    let records = tasks
        .iter()
        .map(|task| ReadRecord {
            tenant_id: task.tenant_id,
            space_id: task.space_id,
            id: task.id,
            target_id: super::encode_task_id(task.random_id),
        })
        .collect();
    readable_records(state, tx, caller, ("get_task", TargetKind::Task), records).await
}

/// Returns the IDs of records of one kind not covered by a non-removal tombstone and, given a caller, allowed to it.
/// Callers must already have checked access to the records' spaces.
pub(super) async fn readable_records(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: Option<&Caller>,
    read: (&'static str, TargetKind),
    mut records: Vec<ReadRecord>,
) -> Result<HashSet<Uuid>> {
    let scopes = records
        .iter()
        .flat_map(|record| {
            [
                StorageScope {
                    kind: ScopeKind::Tenant,
                    id: record.tenant_id,
                },
                StorageScope {
                    kind: ScopeKind::Space,
                    id: record.space_id,
                },
                StorageScope {
                    kind: ScopeKind::Record,
                    id: record.id,
                },
            ]
        })
        .collect::<Vec<_>>();
    let blocked: HashSet<(ScopeKind, Uuid)> = covering_tombstones(tx, &scopes)
        .await?
        .into_iter()
        .filter(|row| row.cause != ErasureCause::Removal)
        .map(|row| (row.scope.kind, row.scope.id))
        .collect();
    records.retain(|record| {
        !blocked.contains(&(ScopeKind::Tenant, record.tenant_id))
            && !blocked.contains(&(ScopeKind::Space, record.space_id))
            && !blocked.contains(&(ScopeKind::Record, record.id))
    });
    let Some(caller) = caller else {
        return Ok(records.into_iter().map(|record| record.id).collect());
    };
    allowed_records(state, tx, caller, read, &records).await
}

async fn allowed_records(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    (operation, kind): (&'static str, TargetKind),
    records: &[ReadRecord],
) -> Result<HashSet<Uuid>> {
    let mut space_ids = records
        .iter()
        .map(|record| record.space_id)
        .collect::<Vec<_>>();
    space_ids.sort_unstable();
    space_ids.dedup();
    let space_targets = space_ids
        .into_iter()
        .map(|id| (id, id.to_string()))
        .collect::<Vec<_>>();
    let calls = space_targets
        .iter()
        .map(|(_, space)| CallTarget::Space(space.as_str()))
        .chain(
            records
                .iter()
                .map(|record| CallTarget::Object(kind, record.target_id.as_str())),
        )
        .map(|target| CallContext {
            caller,
            operation: CallOperation::Read(operation),
            target,
            space: None,
            person_add: None,
            new_agent: false,
        })
        .collect::<Vec<_>>();
    let mut decisions = Vec::with_capacity(calls.len());
    for batch in calls.chunks(RESULT_BATCH) {
        decisions.extend(state.allow_caller_policy_batch(tx, batch).await?);
    }
    let (space_decisions, record_decisions) = decisions.split_at(space_targets.len());
    let allowed_spaces: HashSet<Uuid> = space_targets
        .iter()
        .zip(space_decisions)
        .filter_map(|((id, _), decision)| matches!(decision, Allowance::Allowed).then_some(*id))
        .collect();
    Ok(records
        .iter()
        .zip(record_decisions)
        .filter(|(record, decision)| {
            matches!(decision, Allowance::Allowed) && allowed_spaces.contains(&record.space_id)
        })
        .map(|(record, _)| record.id)
        .collect())
}

pub(super) async fn can_read_live_task(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<bool, TaskError> {
    Ok(
        readable_live_tasks(state, handle.transaction(), Some(caller), from_ref(task))
            .await?
            .contains(&task.id),
    )
}

async fn active_live_caller(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
) -> Result<Option<Caller>> {
    let caller = match state.read_caller(handle.transaction(), caller).await {
        Ok(Some(caller)) => caller,
        Ok(None) => return Ok(None),
        Err(error)
            if error
                .downcast_ref::<CallerError>()
                .is_some_and(|error| matches!(error, CallerError::AccountDeleted))
                || error
                    .downcast_ref::<TenantError>()
                    .is_some_and(|error| matches!(error, TenantError::NotFound)) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    // The caller resolver re-reads the active person and tenant in this snapshot.
    match check_active_person(handle, &caller).await {
        Ok(()) => Ok(Some(caller)),
        Err(SpaceAccessError::Tenant(TenantError::NotFound)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

async fn read_scope_spaces(
    handle: OperationHandle<'_>,
    caller: &Caller,
    scopes: &[Scope],
) -> Result<(HashMap<Uuid, Uuid>, Vec<Uuid>)> {
    let mut task_ids = scopes
        .iter()
        .filter_map(|scope| match scope {
            Scope::LiveView { object_id, .. } => Some(*object_id),
            _ => None,
        })
        .collect::<Vec<_>>();
    task_ids.sort_unstable();
    task_ids.dedup();
    let tasks = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(&task_ids)
        .await?;
    let task_spaces = tasks
        .into_iter()
        .map(|task| (task.id, task.space_id))
        .collect::<HashMap<_, _>>();
    let mut ids = scopes
        .iter()
        .filter_map(|scope| match scope {
            Scope::Space { space_id, .. } => Some(*space_id),
            Scope::LiveView { object_id, .. } => task_spaces.get(object_id).copied(),
            _ => None,
        })
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    let spaces = SpaceRepository::builder()
        .connection(handle.transaction())
        .build()
        .live_by_ids(ids.iter().map(ToString::to_string).collect())
        .await?;
    let live_ids = spaces.iter().map(|space| space.id).collect::<Vec<_>>();
    let roles = roles_in_spaces(handle.transaction(), caller, &live_ids).await?;
    let allowed = spaces
        .into_iter()
        .filter(|space| {
            space.tenant_id.to_string() == caller.tenant_id && roles.contains_key(&space.id)
        })
        .map(|space| space.id)
        .collect::<Vec<_>>();
    Ok((task_spaces, allowed))
}
