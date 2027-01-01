use std::collections::BTreeMap;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use lorebay_messages::{Value, message};
use lorebay_problem::ProblemMembers;
use lorebay_storage::{
    ByteStream, Location, ObjectKind, PurgeClass, Scope, ScopeKind, StorageError,
    lock_scope_for_publish, queue_erased_bytes, record_bytes_many, seal, sealed_len, take_bytes,
    write as write_blob,
};
use sea_orm::sea_query::LockType;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde_json::{Map, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_stores::{
    FileAt, check_scopes, content_bytes, file_parent, next_file_version, part_open,
    person_store_sign_in, purge_time, resolve_file_version, scope_chain, text_location,
    version_bytes,
};
use super::agent_files::{agent_file_refs, completed, file_display_name};
use super::id::encode_task_id;
use super::people::people_names;
use super::space_access::{READ_ROLES, check_space};
use super::space_files::space_file_at;
use super::space_state::{SpaceEntry, open_space};
use super::spaces::CHANGE_ROLES;
use super::stored::require_stored_id;
use crate::entity::{
    space, space_agent_file as file, space_agent_file_version as version, space_task,
};
use crate::operation::OperationAccess;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, MemberRepository, SpaceRepository,
    TaskRepository,
};
use crate::{
    AgentFileCompleted, AgentFileError, CallContext, CallTarget, Caller, CallerError, FileStreams,
    FileVersionState, LibraryState, OperationHandle, Refusal, RefusalKind, SpaceRole,
    StorageOrigin, TaskAccessError, Write, WriteOperation, lock_tenant_for_write, messages,
    space_of_target,
};

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileRestoreTarget {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub file_id: Uuid,
}

/// An expiring reservation with an independent copy sealed in its new version scope.
#[derive(Clone, Debug)]
pub struct PreparedFileRestore {
    source: version::Model,
    id: Uuid,
    locations: Vec<Location>,
}

/// Checks current access before resolving the IDs used to bind a restore request.
pub async fn resolve_file_restore(
    state: &LibraryState,
    caller: &Caller,
    at: FileAt<'_>,
) -> Result<FileRestoreTarget, AgentFileError> {
    let row = state
        .run_read(
            caller,
            WriteOperation::RestoreFile,
            CallTarget::Space(at.space),
            async |handle| authorized_file(handle, caller, at).await,
        )
        .await?;
    Ok(FileRestoreTarget {
        tenant_id: row.tenant_id,
        space_id: row.space_id,
        file_id: row.id,
    })
}

/// Reserves the actual store, then copies the source outside the database transaction.
pub async fn prepare_file_restore(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    target: FileRestoreTarget,
    number: i64,
) -> Result<PreparedFileRestore, AgentFileError> {
    let source = read_restore_source(state, caller, target, number).await?;
    let tenant = Scope {
        kind: ScopeKind::Tenant,
        id: target.tenant_id,
    };
    let mut locations = vec![Location::new(
        &streams.root,
        &tenant,
        ObjectKind::Versions,
        Uuid::now_v7(),
    )?];
    if source.text_storage_key.is_some() {
        locations.push(Location::new(
            &streams.root,
            &tenant,
            ObjectKind::Texts,
            Uuid::now_v7(),
        )?);
    }
    let prepared = PreparedFileRestore {
        source,
        id: Uuid::now_v7(),
        locations,
    };
    let row = state
        .run_retrying_write(async |write| reserve_restore(write, caller, &prepared).await)
        .await?;
    if let Err(error) = copy_restore(streams, &prepared, &row).await {
        abandon_file_restore(state, &prepared).await;
        return Err(error);
    }
    Ok(prepared)
}

/// Publishes the reserved copy and advances the file under the same locks as a store.
pub async fn restore_file(
    write: &mut Write<'_>,
    caller: &Caller,
    prepared: PreparedFileRestore,
) -> Result<AgentFileCompleted, AgentFileError> {
    let space = prepared.source.space_id.to_string();
    write
        .begin_operation(
            caller,
            WriteOperation::RestoreFile,
            CallTarget::Space(&space),
        )
        .await??;
    let (parent, task) = lock_restore_target(write, caller, &prepared.source).await?;
    let tx = write.transaction();
    let versions = AgentFileVersionRepository::builder().connection(tx).build();
    let row = versions
        .by_id(prepared.id, true)
        .await?
        .ok_or(AgentFileError::StoreEnded)?;
    if row.person_id != Some(require_stored_id(caller.person_id())?)
        || row.person_sign_in_id != Some(person_store_sign_in(caller)?)
    {
        return Err(AgentFileError::NotFound);
    }
    if !part_open(&row, 0)? {
        return Err(AgentFileError::StoreEnded);
    }
    for chain in [scope_chain(&prepared.source)?, scope_chain(&row)?] {
        lock_scope_for_publish(tx, &chain).await?;
    }
    for location in &prepared.locations {
        if !take_bytes(tx, location).await? {
            return Err(AgentFileError::StoreEnded);
        }
    }
    let (parent, row) = publish_restore(tx, parent, row, &prepared).await?;
    let size = source_size(&row)?;
    write
        .settle_store(row.id, Some(size), StorageOrigin::Inline)
        .await?;
    record_restore(write, caller, &parent, &row, &task);
    completed(
        write.transaction(),
        write.state().settings(),
        caller,
        (parent, &row),
        (encode_task_id(task.random_id), task.title),
    )
    .await
}

/// Releases an unused reservation and queues its locations for cleanup.
pub async fn abandon_file_restore(state: &LibraryState, prepared: &PreparedFileRestore) {
    if let Err(error) = state
        .run_retrying_write(async |write| release_restore(write, prepared).await)
        .await
    {
        tracing::warn!(%error, "file restore reservation will be released by expiry");
    }
}

/// Reads the recorded version under current authorization, including after the task reopens.
pub async fn repeat_file_restore(
    state: &LibraryState,
    caller: &Caller,
    target: FileRestoreTarget,
    version: Uuid,
) -> Result<AgentFileCompleted, AgentFileError> {
    let space = target.space_id.to_string();
    let file = target.file_id.to_string();
    state
        .run_read(
            caller,
            WriteOperation::RestoreFile,
            CallTarget::Space(&space),
            async |handle| {
                let parent = authorized_file(
                    handle,
                    caller,
                    FileAt {
                        space: &space,
                        file: &file,
                    },
                )
                .await?;
                let tx = handle.transaction();
                let row = AgentFileVersionRepository::builder()
                    .connection(tx)
                    .build()
                    .by_id(version, false)
                    .await?
                    .filter(|row| {
                        row.tenant_id == target.tenant_id
                            && row.file_id == parent.id
                            && row.restored_from.is_some()
                    })
                    .ok_or(AgentFileError::NotFound)?;
                check_scopes(tx, &row).await?;
                let task = task_for_restore(tx, &parent).await?;
                completed(
                    tx,
                    state.settings(),
                    caller,
                    (parent, &row),
                    (encode_task_id(task.random_id), task.title),
                )
                .await
            },
        )
        .await
}

async fn read_restore_source(
    state: &LibraryState,
    caller: &Caller,
    target: FileRestoreTarget,
    number: i64,
) -> Result<version::Model, AgentFileError> {
    let space = target.space_id.to_string();
    let file = target.file_id.to_string();
    state
        .run_read(
            caller,
            WriteOperation::RestoreFile,
            CallTarget::Space(&space),
            async |handle| {
                let parent = authorized_file(
                    handle,
                    caller,
                    FileAt {
                        space: &space,
                        file: &file,
                    },
                )
                .await?;
                if (parent.tenant_id, parent.space_id, parent.id)
                    != (target.tenant_id, target.space_id, target.file_id)
                {
                    return Err(AgentFileError::NotFound);
                }
                let source = restore_source(handle.transaction(), &parent, number).await?;
                let size = source_size(&source)?;
                let limit = state.settings().core.files.largest_file;
                if size > limit {
                    return Err(AgentFileError::FileTooLarge {
                        name: file_display_name(&parent),
                        size,
                        limit,
                    });
                }
                Ok(source)
            },
        )
        .await
}

async fn authorized_file(
    handle: OperationHandle<'_>,
    caller: &Caller,
    at: FileAt<'_>,
) -> Result<file::Model, AgentFileError> {
    let space = check_space(OperationAccess::Read(handle), caller, at.space, READ_ROLES).await?;
    let parent = space_file_at(handle, caller, at).await?;
    if caller.is_agent() || !CHANGE_ROLES.contains(&space.role) {
        return Err(restore_role_refusal(handle.transaction(), caller, &space.space).await?);
    }
    if parent.task_id.is_none() || parent.link_address.is_some() || parent.capture {
        return Err(AgentFileError::NotTaskFile);
    }
    Ok(parent)
}

async fn restore_role_refusal(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
) -> Result<AgentFileError, AgentFileError> {
    let members = MemberRepository::builder()
        .connection(tx)
        .build()
        .active_in_space(&caller.tenant_id, &space.id.to_string())
        .await?;
    let ids: Vec<_> = members
        .into_iter()
        .filter(|row| row.agent_id.is_none() && matches!(row.role.as_str(), "owner" | "admin"))
        .map(|row| row.account_id.to_string())
        .collect();
    let mut names: Vec<_> = people_names(tx, &caller.tenant_id, &ids)
        .await?
        .into_values()
        .collect();
    names.sort();
    let sentence = message!(
        messages,
        "file-restore-leads",
        space = Value::Text(space.name.clone()),
        names = Value::List(names.iter().cloned().map(Value::Text).collect()),
    );
    let members = ProblemMembers::try_from(
        [
            ("space".to_owned(), json!(space.name)),
            ("names".to_owned(), json!(names)),
        ]
        .into_iter()
        .collect::<Map<_, _>>(),
    )
    .map_err(anyhow::Error::from)?;
    let code = if caller.is_agent() {
        "caller.person_only"
    } else {
        "access.role_not_allowed"
    };
    Ok(CallerError::Refused(
        Refusal::builder()
            .kind(RefusalKind::Rule)
            .code(code)
            .sentence(sentence)
            .members(members)
            .build(),
    )
    .into())
}

async fn reserve_restore(
    write: &mut Write<'_>,
    caller: &Caller,
    prepared: &PreparedFileRestore,
) -> Result<version::Model, AgentFileError> {
    let source = &prepared.source;
    let space = source.space_id.to_string();
    let target = CallTarget::Space(&space);
    let tx = write.transaction();
    let resolved = space_of_target(tx, caller, target).await?;
    let call = CallContext::builder()
        .caller(caller)
        .operation(WriteOperation::RestoreFile)
        .target(target)
        .space(resolved.as_ref())
        .build();
    write.state().allow_call(tx, &call).await??;
    write.begin_server_operation_as(WriteOperation::RestoreFile)?;
    let size = source_size(source)?;
    write.check_store(caller, prepared.id, size).await??;
    lock_restore_target(write, caller, source).await?;
    let tx = write.transaction();
    let now = purge_time(tx).await?;
    let expires = SystemTime::from(now) + write.state().settings().core.files.unfinished_upload;
    let row = version::ActiveModel {
        id: Set(prepared.id),
        tenant_id: Set(source.tenant_id),
        space_id: Set(source.space_id),
        task_id: Set(source.task_id),
        file_id: Set(source.file_id),
        person_id: Set(Some(require_stored_id(caller.person_id())?)),
        person_sign_in_id: Set(Some(person_store_sign_in(caller)?)),
        role: Set(source.role.clone()),
        summary: Set(source.summary.clone()),
        scanned: Set(Some(false)),
        storage_key: Set(Some(prepared.locations[0].as_str().to_owned())),
        declared_size: Set(source.size),
        received: Set(Some(0)),
        created_at: Set(Some(now)),
        expires_at: Set(Some(DateTime::<Utc>::from(expires).fixed_offset())),
        restored_from: Set(source.version_number),
        ..Default::default()
    };
    let row = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .insert(row)
        .await?;
    record_bytes_many(tx, &prepared.locations, PurgeClass::Hour, expires, now).await?;
    write.finish_without_record();
    Ok(row)
}

async fn lock_restore_target(
    write: &Write<'_>,
    caller: &Caller,
    source: &version::Model,
) -> Result<(file::Model, space_task::Model), AgentFileError> {
    if caller.is_agent() || require_stored_id(&caller.tenant_id)? != source.tenant_id {
        return Err(AgentFileError::NotFound);
    }
    let tx = write.transaction();
    lock_tenant_for_write(tx, &caller.tenant_id)
        .await
        .map_err(crate::SpaceAccessError::from)?;
    let member = MemberRepository::builder()
        .connection(tx)
        .build()
        .share_person(source.space_id, caller.person_id())
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let role = SpaceRole::try_from(member.role.as_str()).map_err(anyhow::Error::from)?;
    if !CHANGE_ROLES.contains(&role) {
        let space = SpaceRepository::builder()
            .connection(tx)
            .build()
            .live_by_id(&source.space_id.to_string())
            .await?
            .ok_or(AgentFileError::NotFound)?;
        return Err(restore_role_refusal(tx, caller, &space).await?);
    }
    let task = source.task_id.ok_or(AgentFileError::NotTaskFile)?;
    let task = TaskRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id_with(&task.to_string(), LockType::NoKeyUpdate)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    if task.state != "done" {
        return Err(TaskAccessError::StateRefused(message!(
            messages,
            "file-restore-task-not-done",
            task = Value::Text(task.title)
        ))
        .into());
    }
    open_space(write, source.space_id, SpaceEntry::Target(role)).await?;
    let parent = file_parent(
        tx,
        (source.tenant_id, source.file_id),
        Some(LockType::Update),
    )
    .await?;
    if parent.capture {
        return Err(AgentFileError::NotTaskFile);
    }
    let number = source.version_number.ok_or(StorageError::Corrupt)?;
    let current = restore_source(tx, &parent, number).await?;
    if current.id != source.id {
        return Err(AgentFileError::NotFound);
    }
    Ok((parent, task))
}

async fn task_for_restore(
    tx: &DatabaseTransaction,
    parent: &file::Model,
) -> Result<space_task::Model, AgentFileError> {
    let task = parent.task_id.ok_or(AgentFileError::NotTaskFile)?;
    TaskRepository::builder()
        .connection(tx)
        .build()
        .by_id(&task.to_string())
        .await?
        .ok_or(AgentFileError::NotFound)
}

async fn restore_source(
    tx: &DatabaseTransaction,
    parent: &file::Model,
    number: i64,
) -> Result<version::Model, AgentFileError> {
    let row = match resolve_file_version(tx, parent, Some(number)).await {
        Ok(Some(row)) => row,
        Ok(None) | Err(AgentFileError::NotFound) => {
            return Err(AgentFileError::InvalidVersion("version"));
        }
        Err(error) => return Err(error),
    };
    check_scopes(tx, &row).await?;
    Ok(row)
}

fn source_size(source: &version::Model) -> Result<u64, AgentFileError> {
    Ok(u64::try_from(source.size.ok_or(StorageError::Corrupt)?)
        .map_err(|_| StorageError::Corrupt)?)
}

async fn copy_restore(
    streams: &FileStreams,
    prepared: &PreparedFileRestore,
    destination: &version::Model,
) -> Result<(), AgentFileError> {
    let new_key = streams.keys.for_write(&scope_chain(destination)?).await?;
    let original = version_bytes(streams, &prepared.source).await?;
    let target = &prepared.locations[0];
    write_blob(
        streams.blobs.clone(),
        target.as_str(),
        seal(&new_key, target, original),
    )
    .await?;
    if let Some(target) = prepared.locations.get(1) {
        let text = restore_text_bytes(streams, &prepared.source).await?;
        write_blob(
            streams.blobs.clone(),
            target.as_str(),
            seal(&new_key, target, text),
        )
        .await?;
    }
    Ok(())
}

async fn restore_text_bytes(
    streams: &FileStreams,
    source: &version::Model,
) -> Result<ByteStream<'static>, AgentFileError> {
    let key = source
        .text_storage_key
        .as_deref()
        .ok_or(StorageError::Corrupt)?;
    let location = text_location(key)?.ok_or(StorageError::Corrupt)?;
    let size = u64::try_from(source.text_size.ok_or(StorageError::Corrupt)?)
        .map_err(|_| StorageError::Corrupt)?;
    let key = streams.keys.for_read(&scope_chain(source)?).await?;
    content_bytes(streams, &key, &location, sealed_len(size), None).await
}

async fn publish_restore(
    tx: &DatabaseTransaction,
    parent: file::Model,
    row: version::Model,
    prepared: &PreparedFileRestore,
) -> Result<(file::Model, version::Model), AgentFileError> {
    let source = &prepared.source;
    let number = next_file_version(&parent)?;
    let mut row = row.into_active_model();
    row.version_number = Set(Some(number));
    row.state = Set(Some(FileVersionState::Final.as_str().to_owned()));
    row.completed_at = Set(Some(purge_time(tx).await?));
    row.received = Set(source.size);
    row.size = Set(source.size);
    row.content_hash = Set(source.content_hash.clone());
    row.scanned = Set(source.scanned);
    row.text = Set(source.text.clone());
    row.text_storage_key = Set(prepared
        .locations
        .get(1)
        .map(|location| location.as_str().to_owned()));
    row.text_size = Set(source.text_size);
    row.text_lines = Set(source.text_lines);
    row.text_visibility_verified = Set(source.text_visibility_verified);
    row.hidden_runs = Set(source.hidden_runs);
    row.restored_agent_id = Set(source.agent_id.or(source.restored_agent_id));
    let row = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .update(row)
        .await?;
    let mut parent = parent.into_active_model();
    parent.latest_version = Set(row.version_number);
    parent.agent_id = Set(row.restored_agent_id);
    parent.completed_at = Set(row.completed_at);
    parent.summary = Set(row.summary.clone());
    parent.role = Set(row.role.clone());
    let parent = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .update(parent)
        .await?;
    Ok((parent, row))
}

async fn release_restore(
    write: &mut Write<'_>,
    prepared: &PreparedFileRestore,
) -> Result<(), AgentFileError> {
    write.begin_server_operation_as(WriteOperation::RestoreFile)?;
    let tx = write.transaction();
    let repo = AgentFileVersionRepository::builder().connection(tx).build();
    if let Some(row) = repo.by_id(prepared.id, true).await? {
        if row.completed_at.is_some() {
            write.finish_without_record();
            return Ok(());
        }
        if row.refused_at.is_none() {
            write
                .settle_store(row.id, None, StorageOrigin::Inline)
                .await?;
        }
        repo.delete_ids(vec![row.id]).await?;
    }
    let now = purge_time(tx).await?;
    queue_erased_bytes(tx, &prepared.locations, PurgeClass::Hour, now).await?;
    write.finish_without_record();
    Ok(())
}

fn record_restore(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: &file::Model,
    row: &version::Model,
    task: &space_task::Model,
) {
    let mut refs = agent_file_refs(parent);
    refs.version = row.version_number;
    write.record_metadata(
        WriteOperation::RestoreFile,
        &caller.tenant_id,
        vec![refs],
        BTreeMap::from([
            ("version".into(), json!(row.version_number)),
            ("restored_from".into(), json!(row.restored_from)),
            ("recipients".into(), json!([task.person_id])),
        ]),
    );
}
