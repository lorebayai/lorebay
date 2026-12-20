use std::collections::HashSet;

use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::super::agent_files::{completed_file_in_space, file_display_name};
use super::super::id::encode_task_id;
use super::super::key::{ItemRef, KeyKind, format_key};
use super::super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceRole, check_space, tenant_space,
};
use super::super::stored::require_stored_id;
use super::super::task_access::{TaskAccessError, TaskCheck, resolve_task};
use super::super::tasks::{current_result_row, task_in_resolved_space};
use super::{
    CommentError, CommentRecordIds, CommentRecordKind, CommentRecordRef, CommentTarget,
    CommentVersion,
};
use crate::entity::{space, space_agent_file, space_task};
use crate::operation::OperationAccess;
use crate::repository::{CommentRecordKey, TaskRepository, TaskResultRepository, lock_comments};
use crate::{
    CallContext, CallOperation, CallTarget, Caller, LibraryState, TaskError, Write,
    lock_tenant_for_write,
};

pub(super) struct OpenRecord {
    pub key: CommentRecordKey,
    pub space: AuthorizedSpace,
    pub outer_id: Uuid,
    pub record: CommentRecordIds,
    pub label: String,
    versions: Vec<CommentVersion>,
    unversioned: bool,
}

struct Record {
    outer_id: Uuid,
    id: Uuid,
    wire: CommentRecordIds,
    label: String,
    versions: Vec<(Uuid, i64)>,
    unversioned: bool,
}

impl OpenRecord {
    pub fn writable(&self) -> Result<(), CommentError> {
        if self.space.role == SpaceRole::Viewer {
            return Err(CommentError::ViewerWrite {
                space: self.space.space.name.clone(),
            });
        }
        Ok(())
    }

    pub fn version_ids(&self) -> Vec<Uuid> {
        self.versions
            .iter()
            .filter_map(|version| version.id)
            .collect()
    }

    pub const fn unversioned(&self) -> bool {
        self.unversioned
    }

    pub fn version_for_add(
        &self,
        number: Option<i64>,
    ) -> Result<Option<CommentVersion>, CommentError> {
        if !self.unversioned && self.versions.is_empty() {
            return Err(CommentError::NotOffered);
        }
        match (self.unversioned, number) {
            (true, None) => Ok(None),
            (_, Some(number)) => self
                .versions
                .iter()
                .copied()
                .find(|version| version.number == number)
                .map(Some)
                .ok_or(CommentError::NotFound),
            (false, None) => self
                .versions
                .first()
                .copied()
                .map(Some)
                .ok_or(CommentError::NotOffered),
        }
    }

    pub fn version(&self, id: Option<Uuid>) -> Option<CommentVersion> {
        self.versions
            .iter()
            .copied()
            .find(|version| version.id == id)
    }

    pub fn version_visible(&self, id: Option<Uuid>) -> bool {
        self.unversioned && id.is_none() || self.version(id).is_some()
    }
}

pub(super) async fn open_record(
    access: OperationAccess<'_>,
    state: &LibraryState,
    caller: &Caller,
    target: CommentTarget<'_>,
) -> Result<OpenRecord, CommentError> {
    let space = check_space(access, caller, target.space, READ_ROLES).await?;
    let tx = access.handle().transaction();
    let operation = match target.record {
        CommentRecordRef::File(_) => "get_file",
        CommentRecordRef::Result(_) => "get_task",
    };
    let allowed = state
        .allow_caller_policy(
            tx,
            &CallContext {
                caller,
                operation: CallOperation::Read(operation),
                target: CallTarget::Space(target.space),
                space: None,
                person_add: None,
                new_agent: false,
            },
        )
        .await?;
    if allowed.is_err() {
        return Err(CommentError::NotFound);
    }
    let record = match target.record {
        CommentRecordRef::File(key) => open_file(tx, &space.space, key).await?,
        CommentRecordRef::Result(key) => open_result(tx, caller, &space.space, key).await?,
    };
    let versions = visible_versions(tx, &space.space, &record).await?;
    Ok(OpenRecord {
        key: CommentRecordKey {
            tenant_id: space.space.tenant_id,
            kind: record.wire.kind.as_str(),
            record_id: record.id,
        },
        space,
        outer_id: record.outer_id,
        record: record.wire,
        label: record.label,
        versions,
        unversioned: record.unversioned,
    })
}

pub(super) async fn outer_id(
    tx: &DatabaseTransaction,
    caller: &Caller,
    target: CommentTarget<'_>,
) -> Result<Uuid, CommentError> {
    let (space, _) = tenant_space(tx, caller, target.space).await?;
    match target.record {
        CommentRecordRef::File(key) => Ok(file_in_space(tx, &space, key).await?.task_id),
        CommentRecordRef::Result(key) => Ok(result_task(tx, caller, &space, key).await?.id),
    }
}

pub(in crate::domain) async fn lock_task_comment_threads(
    write: &Write<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
) -> Result<Option<Uuid>, TaskAccessError> {
    let tx = write.transaction();
    lock_tenant_for_write(tx, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let path = match check.path_space {
        Some(key) => Some(tenant_space(tx, caller, key).await?.0),
        None => None,
    };
    let task_id = resolve_task(tx, caller, path.as_ref(), check.task_id)
        .await?
        .filter(|task| path.as_ref().is_none_or(|space| task.space_id == space.id))
        .map(|task| task.id);
    if let Some(task_id) = task_id {
        lock_comments(tx, require_stored_id(&caller.tenant_id)?, task_id).await?;
    }
    Ok(task_id)
}

async fn open_file(
    tx: &DatabaseTransaction,
    space: &space::Model,
    key: &str,
) -> Result<Record, CommentError> {
    let file = file_in_space(tx, space, key).await?;
    let task = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_id(&file.task_id.to_string())
        .await?
        .filter(|task| task.space_id == space.id)
        .ok_or(CommentError::NotFound)?;
    let link = file.link_address.is_some();
    let versions = if link { Vec::new() } else { vec![(file.id, 1)] };
    Ok(Record {
        outer_id: task.id,
        id: file.id,
        wire: CommentRecordIds {
            kind: CommentRecordKind::File,
            id: file.id.to_string(),
        },
        label: file_display_name(&file),
        versions,
        unversioned: link,
    })
}

async fn open_result(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
    key: &str,
) -> Result<Record, CommentError> {
    let task = result_task(tx, caller, space, key).await?;
    let current = current_result_row(tx, &task).await?;
    let history = TaskResultRepository::builder()
        .connection(tx)
        .build()
        .list(&task.id.to_string(), None, i64::MAX.unsigned_abs())
        .await?;
    let current_id = current.as_ref().map(|row| row.id);
    let versions = current
        .into_iter()
        .chain(history.into_iter().filter(|row| Some(row.id) != current_id))
        .map(|row| (row.id, row.version))
        .collect();
    Ok(Record {
        id: task.id,
        outer_id: task.id,
        wire: CommentRecordIds {
            kind: CommentRecordKind::Result,
            id: encode_task_id(task.random_id),
        },
        label: format!("{}'s result", format_key(KeyKind::Task, task.number)),
        versions,
        unversioned: false,
    })
}

async fn file_in_space(
    tx: &DatabaseTransaction,
    space: &space::Model,
    key: &str,
) -> Result<space_agent_file::Model, CommentError> {
    completed_file_in_space(tx, space.id, ItemRef::parse(KeyKind::File, key))
        .await?
        .ok_or(CommentError::NotFound)
}

async fn result_task(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
    key: &str,
) -> Result<space_task::Model, CommentError> {
    task_in_resolved_space(tx, caller, space, key)
        .await
        .map_err(|error| match error {
            TaskError::NotFound | TaskError::Access(TaskAccessError::NotFound) => {
                CommentError::NotFound
            }
            other => CommentError::Internal(other.into()),
        })
}

async fn visible_versions(
    tx: &DatabaseTransaction,
    space: &space::Model,
    record: &Record,
) -> Result<Vec<CommentVersion>, CommentError> {
    let mut scopes = vec![
        Scope {
            kind: ScopeKind::Tenant,
            id: space.tenant_id,
        },
        Scope {
            kind: ScopeKind::Space,
            id: space.id,
        },
        Scope {
            kind: ScopeKind::Record,
            id: record.outer_id,
        },
    ];
    if matches!(record.wire.kind, CommentRecordKind::File) {
        scopes.push(Scope {
            kind: ScopeKind::File,
            id: record.id,
        });
    }
    scopes.extend(record.versions.iter().map(|(id, _)| Scope {
        kind: ScopeKind::Version,
        id: *id,
    }));
    let mut erased = HashSet::new();
    for tombstone in covering_tombstones(tx, &scopes)
        .await
        .map_err(anyhow::Error::from)?
    {
        if tombstone.cause == ErasureCause::Removal {
            continue;
        }
        if tombstone.scope.kind != ScopeKind::Version {
            return Err(CommentError::NotFound);
        }
        erased.insert(tombstone.scope.id);
    }
    Ok(record
        .versions
        .iter()
        .filter(|(id, _)| !erased.contains(id))
        .enumerate()
        .map(|(index, (id, number))| CommentVersion {
            id: Some(*id),
            number: *number,
            is_latest: index == 0,
        })
        .collect())
}
