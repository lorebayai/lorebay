use std::collections::{BTreeMap, BTreeSet};

use lorebay_http::ApiTime;
use lorebay_storage::{Erasure, ErasureCause, ErasureParts, PurgeClass, Scope, ScopeKind, erase};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_stores::{check_scopes, cleanup_file_versions, refresh_current_versions};
use super::agent_files::{agent_file_refs, deleted_file_names};
use super::comments::lock_task_pins_and_comments;
use super::confirmation::{
    Confirmation, ConfirmationFacts, ConfirmationOperation, ConfirmationTarget,
    FileVersionDeleteFacts,
};
use super::file_gone::FILE_GONE_DELETED;
use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::space_access::{READ_ROLES, check_space};
use super::space_files::space_file_at;
use super::space_layout::require_lead;
use super::stored::{require_stored_id, stored_time};
use super::task_access::TaskAction;
use super::task_input::validate_one_line;
use crate::entity::{
    space_agent_file as file, space_agent_file_version as version, space_task as task,
};
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, GoalFindingRepository, PinRepository,
    TaskRepository, TaskResultDeliverableRepository,
};
use crate::{
    AgentFileError, CallTarget, Caller, FileAt, PINS_SURFACE, RemovalConfirmation, TaskTarget,
    TaskTextError, TextSanitizer, Write, WriteOperation,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileVersionDeletion {
    pub version: i64,
    pub reason: String,
    pub confirm: RemovalConfirmation,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileVersionDeletePreview {
    pub number: i64,
    pub size: i64,
    pub created_at: ApiTime,
    pub checks: Vec<Value>,
    pub results: Vec<Value>,
    pub pins: Vec<Value>,
    #[builder(default = String::new())]
    pub confirmation: String,
}

/// Permanently deletes one completed version after a lead confirms its preview.
pub async fn delete_file_version(
    write: &mut Write<'_>,
    caller: &Caller,
    at: FileAt<'_>,
    mut input: FileVersionDeletion,
) -> Result<(), AgentFileError> {
    write
        .begin_operation(
            caller,
            WriteOperation::DeleteFile,
            CallTarget::Space(at.space),
        )
        .await??;
    caller.person()?;
    // TODO(#720): Refuse personal tokens for the DeleteFile control operation.
    let observed = space_file_at(write.handle(), caller, at.clone()).await?;
    let task_id = observed.task_id.ok_or(AgentFileError::NotFound)?;
    let task = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&task_id.to_string())
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let task = format_key(KeyKind::Task, task.number);
    let target = TaskTarget {
        path_space: Some(at.space),
        task_id: &task,
    };
    if lock_task_pins_and_comments(write, caller, target.check(TaskAction::File)).await?
        != Some(task_id)
    {
        return Err(AgentFileError::NotFound);
    }
    let space = check_space(write.access(), caller, at.space, READ_ROLES).await?;
    require_lead(&space)?;
    input.reason = deletion_reason(input.reason, write.state().settings().core.texts.reason)?;
    delete_file_version_locked(write, caller, observed.id, &input).await
}

pub(super) fn deletion_reason(mut reason: String, limit: usize) -> Result<String, AgentFileError> {
    TextSanitizer::new().clean(&mut reason, "reason");
    validate_one_line(&reason, limit).map_err(|error| match error {
        TaskTextError::TooLong(over) => AgentFileError::InvalidReason(Some(over)),
        _ => AgentFileError::InvalidReason(None),
    })?;
    Ok(reason)
}

/// Earlier caller, pin, comment and space locks belong to the direct write or approval.
pub(super) async fn delete_file_version_locked(
    write: &mut Write<'_>,
    caller: &Caller,
    id: Uuid,
    input: &FileVersionDeletion,
) -> Result<(), AgentFileError> {
    let files = AgentFileRepository::builder()
        .connection(write.transaction())
        .build();
    let file = files
        .lock_by_id(id)
        .await?
        .filter(|file| file.task_id.is_some())
        .ok_or(AgentFileError::NotFound)?;
    let row = deletion_version(write.transaction(), &file, input.version).await?;
    let versions = AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build();
    let mut lock_ids = vec![row.id];
    if let Some((next_id, _)) = versions
        .latest_live_version_excluding((file.tenant_id, file.id), &[row.id])
        .await?
    {
        lock_ids.push(next_id);
    }
    let row = versions
        .lock_ids(lock_ids)
        .await?
        .into_iter()
        .find(|locked| locked.id == row.id)
        .ok_or(AgentFileError::NotFound)?;
    check_scopes(write.transaction(), &row).await?;
    match &input.confirm {
        RemovalConfirmation::Preview => {
            return Err(AgentFileError::DeleteConfirm(Box::new(
                deletion_preview(write, &row).await?,
            )));
        }
        RemovalConfirmation::Confirmed(token) => {
            let preview = deletion_preview(write, &row).await?;
            let expected = file_deletion_confirmation(row.file_id, preview.number, &preview)?;
            if !Confirmation::verify(token, &expected) {
                return Err(AgentFileError::PreviewChanged(Box::new(preview)));
            }
        }
        RemovalConfirmation::Approved => {}
    }
    delete_versions_locked(write, caller, &[(file, row)], &input.reason).await
}

/// The caller owns all affected comment, file and version locks, including the versions kept current.
pub(super) async fn delete_versions_locked(
    write: &mut Write<'_>,
    caller: &Caller,
    rows: &[(file::Model, version::Model)],
    reason: &str,
) -> Result<(), AgentFileError> {
    let Some(tenant) = rows.first().map(|(_, row)| row.tenant_id) else {
        return Ok(());
    };
    let now = stored_time(write.now_millis()?)?;
    record_version_erasures(write, rows).await?;
    let versions: Vec<_> = rows.iter().map(|(_, row)| row.clone()).collect();
    cleanup_file_versions(
        write.transaction(),
        write.entitlements(),
        &versions,
        PurgeClass::Hour,
        now.into(),
    )
    .await?;
    let task_ids: Vec<_> = rows
        .iter()
        .filter_map(|(file, _)| file.task_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let tasks: BTreeMap<_, _> = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&task_ids)
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .scrub_deleted(
            (
                tenant,
                &versions.iter().map(|row| row.id).collect::<Vec<_>>(),
            ),
            (now, FILE_GONE_DELETED),
            require_stored_id(caller.person_id())?,
            reason,
        )
        .await?;
    for (file, row) in rows {
        let task = file
            .task_id
            .and_then(|id| tasks.get(&id))
            .ok_or(AgentFileError::NotFound)?;
        record_deletion_event(write, caller, (file, row), task);
    }
    let parents: BTreeMap<_, _> = rows
        .iter()
        .map(|(file, _)| (file.id, file.clone()))
        .collect();
    refresh_current_versions(
        write.transaction(),
        &parents.into_values().collect::<Vec<_>>(),
    )
    .await?;
    Ok(())
}

pub(super) async fn deletion_version(
    tx: &DatabaseTransaction,
    file: &file::Model,
    number: i64,
) -> Result<version::Model, AgentFileError> {
    let row = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_file_and_number(file.id, number)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    check_scopes(tx, &row).await?;
    if row.completed_at.is_none() || row.refused_at.is_some() {
        return Err(AgentFileError::NotFound);
    }
    Ok(row)
}

pub(super) async fn deletion_preview(
    write: &Write<'_>,
    row: &version::Model,
) -> Result<FileVersionDeletePreview, AgentFileError> {
    let number = row.version_number.ok_or(AgentFileError::NotFound)?;
    let tx = write.transaction();
    let checks = GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .checks_for_version(row.tenant_id, row.id)
        .await?
        .into_iter()
        .map(|(goal, check, id)| {
            json!({"id": id, "goal": format!("G-{goal}"), "check": format!("C-{check}")})
        })
        .collect();
    let results = TaskResultDeliverableRepository::builder()
        .connection(tx)
        .build()
        .results_at_version(row.tenant_id, row.file_id, number)
        .await?
        .into_iter()
        .map(|(task, version, random_id)| {
            let task_id = encode_task_id(random_id);
            json!({"task_id": task_id, "task": format!("T-{task}"), "version": version})
        })
        .collect();
    let pins = if write.state().settings().released.contains(PINS_SURFACE) {
        PinRepository(tx)
            .at_version(row.tenant_id, row.space_id, row.id)
            .await?
            .into_iter()
            .map(|pin| json!({"id": pin.id, "place": pin.place}))
            .collect()
    } else {
        Vec::new()
    };
    let mut preview = FileVersionDeletePreview {
        number,
        size: row.size.ok_or(AgentFileError::NotFound)?,
        created_at: ApiTime(row.completed_at.ok_or(AgentFileError::NotFound)?.to_utc()),
        checks,
        results,
        pins,
        confirmation: String::new(),
    };
    preview.confirmation =
        file_deletion_confirmation(row.file_id, preview.number, &preview)?.encode()?;
    Ok(preview)
}

fn file_deletion_confirmation(
    file: Uuid,
    version: i64,
    preview: &FileVersionDeletePreview,
) -> anyhow::Result<Confirmation> {
    Ok(Confirmation {
        operation: ConfirmationOperation::DeleteFileVersion,
        target: ConfirmationTarget::FileVersion { file, version },
        facts: ConfirmationFacts::FileVersionDelete(FileVersionDeleteFacts::capture(preview)?),
    })
}

async fn record_version_erasures(
    write: &mut Write<'_>,
    rows: &[(file::Model, version::Model)],
) -> Result<(), AgentFileError> {
    let journal = write
        .state()
        .personal_context_erasure()
        .ok_or_else(|| anyhow::anyhow!("Erasure registry unavailable"))?;
    let erasures: Vec<_> = rows
        .iter()
        .map(|(_, row)| {
            Erasure::builder()
                .scope(Scope {
                    kind: ScopeKind::Version,
                    id: row.id,
                })
                .tenant_id(Some(row.tenant_id))
                .space_id(Some(row.space_id))
                .cause(ErasureCause::Deletion)
                .class(PurgeClass::Hour)
                .build()
        })
        .collect();
    let record = erase(
        write.transaction(),
        journal.registry(),
        &erasures,
        &ErasureParts::default(),
    )
    .await?;
    write.record_erasure(record);
    Ok(())
}

fn record_deletion_event(
    write: &mut Write<'_>,
    caller: &Caller,
    (file, row): (&file::Model, &version::Model),
    task: &task::Model,
) {
    let mut refs = agent_file_refs(file);
    refs.version = row.version_number;
    let names = deleted_file_names(file, task);
    let before = write.record_count();
    write.record_with_names(
        WriteOperation::DeleteFile,
        &caller.tenant_id,
        vec![refs],
        names,
    );
    write.add_record_metadata(
        before,
        &BTreeMap::from([("version_id".into(), json!(row.id))]),
    );
}
