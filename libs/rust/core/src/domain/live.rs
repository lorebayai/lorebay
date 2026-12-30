use std::collections::{HashMap, HashSet};
use std::slice::from_ref;

use anyhow::Result;
use lorebay_messages::{Value, message};
use lorebay_storage::{ErasureCause, Scope as StorageScope, ScopeKind, covering_tombstones};
use sea_orm::{DatabaseTransaction, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::key::{KeyKind, parse_key};
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceRole, check_active_person,
    check_caller_namespace, check_space, read_operation_allowed, roles_in_spaces,
};
use crate::entity::{space_goal, space_task};
use crate::operation::OperationAccess;
use crate::repository::{MemberRepository, RESULT_BATCH, SpaceRepository, TaskRepository};
use crate::{
    Allowance, CallContext, CallOperation, CallTarget, Caller, CallerError, CallerPolicy,
    LibraryState, OperationHandle, Scope, TargetKind, TaskError, TenantError, messages,
};

/// Space and optional live-view scopes resolved when opening a browser change stream.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LiveOpen {
    pub space_id: Option<Uuid>,
    pub live_view_id: Option<Uuid>,
}

/// A space member shown as having a task open, with the role they act with.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskViewer {
    pub id: Uuid,
    pub username: String,
    pub name: String,
    pub role: SpaceRole,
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
                let asked = state.settings().core.viewers_asked;
                let ids = raw_ids.split(',').take(asked + 1).collect::<Vec<_>>();
                if raw_ids.is_empty() || ids.len() > asked {
                    return Err(TaskError::Validation {
                        field: "ids",
                        code: "invalid",
                        detail: message!(
                            messages,
                            "core-validation-failed-live-ids",
                            max = Value::Count(i64::try_from(asked).unwrap_or(i64::MAX))
                        ),
                    });
                }
                Ok(Some(
                    read_viewer_scopes(state, handle, caller, authorized.space.id, ids).await?,
                ))
            },
        )
        .await
}

/// Resolves the task named on a presence route and the members among those `present` lists for it,
/// none when the policy refuses `list_members`.
/// `present` runs inside the read: it must answer from memory, synchronously, with no database work.
pub async fn resolve_task_viewer(
    state: &LibraryState,
    caller: &Caller,
    (namespace, space): (&str, &str),
    task: &str,
    present: impl FnOnce(Uuid) -> Vec<Uuid>,
) -> Result<(Uuid, Vec<TaskViewer>), TaskError> {
    caller.person()?;
    let target = CallTarget::Space(space);
    state
        .run_read(caller, "list_viewers", target, async |handle| {
            let tx = handle.transaction();
            check_caller_namespace(tx, caller, namespace)
                .await
                .map_err(live_namespace_error)?;
            check_active_person(handle, caller)
                .await
                .map_err(live_space_error)?;
            let task = super::tasks::task_in_space(handle, caller, space, task).await?;
            let id = require_live_task(state, handle, caller, &task).await?;
            let people =
                if read_operation_allowed(tx, state, caller, target, "list_members").await? {
                    member_viewers(handle, &task, present(id)).await?
                } else {
                    Vec::new()
                };
            Ok((id, people))
        })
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
    readable_live_tasks_by_policy(state.caller_policy(), tx, caller, tasks).await
}

pub(super) async fn readable_live_tasks_by_policy(
    policy: &dyn CallerPolicy,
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
    readable_records_by_policy(policy, tx, caller, ("get_task", TargetKind::Task), records).await
}

/// Returns readable live goal IDs after the caller's space access has been checked.
pub(super) async fn readable_live_goals<'a>(
    policy: &dyn CallerPolicy,
    tx: &DatabaseTransaction,
    caller: Option<&Caller>,
    goals: impl Iterator<Item = &'a space_goal::Model>,
) -> Result<HashSet<Uuid>> {
    let records = goals
        .map(|goal| ReadRecord {
            tenant_id: goal.tenant_id,
            space_id: goal.space_id,
            id: goal.id,
            target_id: goal.id.to_string(),
        })
        .collect();
    readable_records_by_policy(policy, tx, caller, ("get_goal", TargetKind::Goal), records).await
}

/// Returns the IDs of records of one kind not covered by a non-removal tombstone and, given a caller, allowed to it.
/// Callers must already have checked access to the records' spaces.
pub(super) async fn readable_records(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: Option<&Caller>,
    read: (&'static str, TargetKind),
    records: Vec<ReadRecord>,
) -> Result<HashSet<Uuid>> {
    readable_records_by_policy(state.caller_policy(), tx, caller, read, records).await
}

pub(super) async fn readable_records_by_policy(
    policy: &dyn CallerPolicy,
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
    allowed_records(policy, tx, caller, read, &records).await
}

/// Checks space and object policy for records whose visibility the caller is resolving.
pub(super) async fn allowed_records(
    policy: &dyn CallerPolicy,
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
            host_kind: None,
        })
        .collect::<Vec<_>>();
    let mut decisions = Vec::with_capacity(calls.len());
    for batch in calls.chunks(RESULT_BATCH) {
        let answers = policy.allow_batch(tx, batch).await?;
        anyhow::ensure!(
            answers.len() == batch.len(),
            "Unexpected caller policy batch size"
        );
        decisions.extend(answers);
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

async fn member_viewers(
    handle: OperationHandle<'_>,
    task: &space_task::Model,
    mut ids: Vec<Uuid>,
) -> Result<Vec<TaskViewer>, TaskError> {
    ids.sort_unstable();
    ids.dedup();
    let people = MemberRepository::builder()
        .connection(handle.transaction())
        .build()
        .active_space_viewers(task.tenant_id, task.space_id, &ids)
        .await?;
    people
        .into_iter()
        .map(|(id, username, name, role)| {
            let role = SpaceRole::try_from(role.as_str())
                .map_err(|error| DbErr::Type(error.to_string()))?;
            Ok(TaskViewer::builder()
                .id(id)
                .username(username)
                .name(name)
                .role(role)
                .build())
        })
        .collect()
}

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
        | SpaceAccessError::ViewerOnly { .. }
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
            if error.downcast_ref::<CallerError>().is_some_and(|error| {
                matches!(
                    error,
                    CallerError::AccountDeleted | CallerError::AccountStopped
                )
            }) || error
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
    let roles = roles_in_spaces(handle, caller, &live_ids).await?;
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
