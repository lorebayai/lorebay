use std::collections::HashMap;

use anyhow::Result;
use uuid::Uuid;

use super::key::{KeyKind, parse_key};
use super::space_access::{READ_ROLES, check_active_person, check_space, roles_in_spaces};
use crate::operation::OperationAccess;
use crate::repository::{SpaceRepository, TaskRepository};
use crate::{CallContext, CallOperation, CallTarget, Caller, LibraryState, Scope, TaskError};

/// Resolves the task key a page shows to its live-bus object ID.
pub async fn resolve_live_view(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    live_view: &str,
) -> Result<Uuid, TaskError> {
    let number = parse_key(KeyKind::Task, live_view).ok_or(TaskError::NotFound)?;
    state
        .run_read(
            caller,
            "watch_changes",
            CallTarget::Space(space),
            async |handle| {
                let authorized =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES)
                        .await
                        .map_err(crate::TaskAccessError::from)?;
                TaskRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_number(&authorized.space.id.to_string(), number)
                    .await?
                    .map(|task| task.id)
                    .ok_or(TaskError::NotFound)
            },
        )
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
            let Some(caller) = state.read_caller(handle.transaction(), caller).await? else {
                return Ok(vec![false; scopes.len()]);
            };
            // The caller resolver re-reads the active person and tenant in this snapshot.
            check_active_person(handle, &caller).await?;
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
                            person_add: None,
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

async fn read_scope_spaces(
    handle: crate::OperationHandle<'_>,
    caller: &Caller,
    scopes: &[Scope],
) -> Result<(HashMap<Uuid, Uuid>, Vec<Uuid>)> {
    let tasks = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(
            &scopes
                .iter()
                .filter_map(|scope| match scope {
                    Scope::LiveView { object_id, .. } => Some(*object_id),
                    _ => None,
                })
                .collect::<Vec<_>>(),
        )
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
        .by_ids(ids.iter().map(ToString::to_string).collect())
        .await?;
    let roles = roles_in_spaces(handle.transaction(), caller, &ids).await?;
    let allowed = spaces
        .into_iter()
        .filter(|space| {
            space.tenant_id.to_string() == caller.tenant_id && roles.contains_key(&space.id)
        })
        .map(|space| space.id)
        .collect::<Vec<_>>();
    Ok((task_spaces, allowed))
}
