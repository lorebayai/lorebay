use std::collections::{HashMap, HashSet};
use std::slice::from_ref;

use anyhow::Result;
use lorebay_storage::{ErasureCause, Scope as StorageScope, ScopeKind, covering_tombstones};
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::key::{KeyKind, parse_key};
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, check_active_person, check_caller_namespace,
    check_space, read_operation_allowed, roles_in_spaces,
};
use crate::entity::space_task;
use crate::operation::OperationAccess;
use crate::repository::{RESULT_BATCH, SpaceRepository, TaskRepository};
use crate::{
    Allowance, CallContext, CallOperation, CallTarget, Caller, CallerError, LibraryState,
    OperationHandle, Scope, TargetKind, TaskError, TenantError,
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
    let target = space.map_or(CallTarget::None, CallTarget::Space);
    state
        .run_read(caller, "watch_changes", target, async |handle| {
            check_caller_namespace(handle.transaction(), caller, namespace)
                .await
                .map_err(live_namespace_error)?;
            let Some(space) = space else {
                return Ok(LiveOpen::builder()
                    .space_id(None)
                    .live_view_id(None)
                    .build());
            };
            let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES)
                .await
                .map_err(live_space_error)?;
            let live_view_id = match live_view {
                Some(key) => {
                    let number = parse_key(KeyKind::Task, key).ok_or(TaskError::NotFound)?;
                    let task = TaskRepository::builder()
                        .connection(handle.transaction())
                        .build()
                        .by_number(&authorized.space.id.to_string(), number)
                        .await?
                        .ok_or(TaskError::NotFound)?;
                    Some(require_live_task(state, handle, caller, &task).await?)
                }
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
            let (task_spaces, allowed) = read_scope_spaces(state, handle, &caller, scopes).await?;
            let mut result = Vec::with_capacity(scopes.len());
            for scope in scopes {
                let (tenant, space) = match scope {
                    Scope::Tenant { tenant_id } => (*tenant_id, None),
                    Scope::Space {
                        tenant_id,
                        space_id,
                    } => (*tenant_id, Some(*space_id)),
                    Scope::LiveView {
                        tenant_id,
                        object_id,
                    } => (*tenant_id, task_spaces.get(object_id).copied()),
                    _ => {
                        result.push(false);
                        continue;
                    }
                };
                let valid = tenant.to_string() == caller.tenant_id
                    && space.is_none_or(|id| allowed.contains(&id))
                    && (!matches!(scope, Scope::LiveView { .. }) || space.is_some());
                let target = space.map(|id| id.to_string());
                result.push(
                    valid
                        && read_operation_allowed(
                            handle.transaction(),
                            state,
                            &caller,
                            target
                                .as_deref()
                                .map_or(CallTarget::None, CallTarget::Space),
                            "watch_changes",
                        )
                        .await?,
                );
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
                check_active_person(handle, caller)
                    .await
                    .map_err(live_space_error)?;
                let authorized = viewer_space(handle, caller, space).await?;
                read_viewer_scopes(
                    state,
                    handle,
                    caller,
                    authorized.space.id,
                    ids.iter().map(String::as_str),
                )
                .await
            },
        )
        .await
}

/// Checks namespace and space visibility before interpreting a list of viewer IDs.
/// `None` as input and output represents malformed encoding. An empty list argument fails validation.
pub async fn resolve_viewer_scopes_in_namespace(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    space: &str,
    raw_ids: Option<&str>,
) -> Result<Option<Vec<(String, Uuid)>>, TaskError> {
    state
        .run_read(
            caller,
            "list_viewers",
            CallTarget::Space(space),
            async |handle| {
                check_caller_namespace(handle.transaction(), caller, namespace)
                    .await
                    .map_err(live_namespace_error)?;
                let authorized = viewer_space(handle, caller, space).await?;
                let Some(raw_ids) = raw_ids else {
                    return Ok(None);
                };
                let ids = raw_ids
                    .split(',')
                    .take(MAX_VIEWER_IDS + 1)
                    .collect::<Vec<_>>();
                if raw_ids.is_empty() || ids.len() > MAX_VIEWER_IDS {
                    return Err(TaskError::Validation {
                        field: "ids",
                        code: "invalid",
                        detail: format!("Supply 1 to {MAX_VIEWER_IDS} task IDs."),
                    });
                }
                Ok(Some(
                    read_viewer_scopes(state, handle, caller, authorized.space.id, ids).await?,
                ))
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
                check_active_person(handle, caller)
                    .await
                    .map_err(live_space_error)?;
                let task = super::tasks::task_in_space(handle, caller, space, task).await?;
                require_live_task(state, handle, caller, &task).await
            },
        )
        .await
}

/// Returns the IDs of tasks not covered by a non-removal tombstone and readable by `caller`.
/// Callers must already have checked access to the tasks' spaces.
pub(super) async fn readable_live_tasks(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: Option<&Caller>,
    tasks: &[space_task::Model],
) -> Result<HashSet<Uuid>> {
    if tasks.is_empty() {
        return Ok(HashSet::new());
    }
    let live = non_erased_tasks(tx, tasks).await?;
    if live.is_empty() {
        return Ok(HashSet::new());
    }
    let Some(caller) = caller else {
        return Ok(live.into_iter().map(|task| task.id).collect());
    };
    allowed_live_tasks(state, tx, caller, &live).await
}

async fn non_erased_tasks<'a>(
    tx: &DatabaseTransaction,
    tasks: &'a [space_task::Model],
) -> Result<Vec<&'a space_task::Model>> {
    let scopes = tasks
        .iter()
        .flat_map(|task| {
            [
                StorageScope {
                    kind: ScopeKind::Tenant,
                    id: task.tenant_id,
                },
                StorageScope {
                    kind: ScopeKind::Space,
                    id: task.space_id,
                },
                StorageScope {
                    kind: ScopeKind::Record,
                    id: task.id,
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
    let mut seen = HashSet::new();
    Ok(tasks
        .iter()
        .filter(|task| {
            !blocked.contains(&(ScopeKind::Tenant, task.tenant_id))
                && !blocked.contains(&(ScopeKind::Space, task.space_id))
                && !blocked.contains(&(ScopeKind::Record, task.id))
                && seen.insert(task.id)
        })
        .collect())
}

async fn allowed_live_tasks(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    tasks: &[&space_task::Model],
) -> Result<HashSet<Uuid>> {
    let mut space_ids = tasks.iter().map(|task| task.space_id).collect::<Vec<_>>();
    space_ids.sort_unstable();
    space_ids.dedup();
    let space_targets = space_ids
        .into_iter()
        .map(|id| (id, id.to_string()))
        .collect::<Vec<_>>();
    let task_targets = tasks
        .iter()
        .map(|task| (task.id, super::encode_task_id(task.random_id)))
        .collect::<Vec<_>>();
    let calls = space_targets
        .iter()
        .map(|(_, space)| CallTarget::Space(space.as_str()))
        .chain(
            task_targets
                .iter()
                .map(|(_, id)| CallTarget::Object(TargetKind::Task, id.as_str())),
        )
        .map(|target| CallContext {
            caller,
            operation: CallOperation::Read("get_task"),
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
    let (space_decisions, task_decisions) = decisions.split_at(space_targets.len());
    let allowed_spaces: HashSet<Uuid> = space_targets
        .iter()
        .zip(space_decisions)
        .filter_map(|((id, _), decision)| matches!(decision, Allowance::Allowed).then_some(*id))
        .collect();
    let allowed_tasks: HashSet<Uuid> = task_targets
        .iter()
        .zip(task_decisions)
        .filter_map(|((id, _), decision)| matches!(decision, Allowance::Allowed).then_some(*id))
        .collect();
    Ok(tasks
        .iter()
        .filter(|task| allowed_spaces.contains(&task.space_id) && allowed_tasks.contains(&task.id))
        .map(|task| task.id)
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

const MAX_VIEWER_IDS: usize = 20;

async fn require_live_task(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<Uuid, TaskError> {
    can_read_live_task(state, handle, caller, task)
        .await?
        .then_some(task.id)
        .ok_or(TaskError::NotFound)
}

async fn viewer_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
) -> Result<AuthorizedSpace, TaskError> {
    let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES)
        .await
        .map_err(live_space_error)?;
    let scopes = [
        (ScopeKind::Tenant, authorized.space.tenant_id),
        (ScopeKind::Space, authorized.space.id),
    ]
    .map(|(kind, id)| StorageScope { kind, id });
    if covering_tombstones(handle.transaction(), &scopes)
        .await
        .map_err(anyhow::Error::from)?
        .iter()
        .any(|row| row.cause != ErasureCause::Removal)
    {
        return Err(TaskError::NotFound);
    }
    Ok(authorized)
}

async fn read_viewer_scopes<'a>(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: Uuid,
    ids: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<(String, Uuid)>, TaskError> {
    let ids = ids
        .into_iter()
        .filter_map(|id| super::decode_task_id(id).map(|decoded| (id, decoded)))
        .collect::<Vec<_>>();
    let mut decoded = ids.iter().map(|(_, decoded)| *decoded).collect::<Vec<_>>();
    decoded.sort_unstable();
    decoded.dedup();
    let tasks = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_random_ids(&space.to_string(), &decoded)
        .await?;
    let readable = readable_live_tasks(state, handle.transaction(), Some(caller), &tasks).await?;
    let visible = tasks
        .into_iter()
        .filter(|task| readable.contains(&task.id))
        .map(|task| (task.random_id, task.id))
        .collect::<HashMap<_, _>>();
    Ok(ids
        .into_iter()
        .filter_map(|(id, decoded)| visible.get(&decoded).map(|object| (id.to_owned(), *object)))
        .collect())
}

fn live_namespace_error(error: TenantError) -> TaskError {
    live_space_error(error.into())
}

fn live_space_error(error: SpaceAccessError) -> TaskError {
    match error {
        SpaceAccessError::NotFound
        | SpaceAccessError::PermissionRequired
        | SpaceAccessError::Tenant(TenantError::NotFound) => TaskError::NotFound,
        error => error.into(),
    }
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
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    scopes: &[Scope],
) -> Result<(HashMap<Uuid, Uuid>, HashSet<Uuid>)> {
    let mut task_ids = scopes
        .iter()
        .filter_map(|scope| match scope {
            Scope::LiveView { object_id, .. } => Some(*object_id),
            _ => None,
        })
        .collect::<Vec<_>>();
    task_ids.sort_unstable();
    task_ids.dedup();
    let mut tasks = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(&task_ids)
        .await?;
    let mut ids = scopes
        .iter()
        .filter_map(|scope| match scope {
            Scope::Space { space_id, .. } => Some(*space_id),
            _ => None,
        })
        .chain(tasks.iter().map(|task| task.space_id))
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
    let allowed: HashSet<_> = spaces
        .into_iter()
        .filter(|space| {
            space.tenant_id.to_string() == caller.tenant_id
                && roles
                    .get(&space.id)
                    .is_some_and(|role| READ_ROLES.contains(role))
        })
        .map(|space| space.id)
        .collect();
    tasks.retain(|task| allowed.contains(&task.space_id));
    let readable = readable_live_tasks(state, handle.transaction(), Some(caller), &tasks).await?;
    let task_spaces = tasks
        .into_iter()
        .filter(|task| readable.contains(&task.id))
        .map(|task| (task.id, task.space_id))
        .collect();
    Ok((task_spaces, allowed))
}
