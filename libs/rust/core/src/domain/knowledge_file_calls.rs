use std::collections::HashMap;
use std::time::SystemTime;

use lorebay_storage::PurgeClass;
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_stores::{
    CompleteUploadError, PreparedVersion, create_attachment_store, end_store_single,
    goal_store_answer, queue_version_bytes_for_deletion,
};
use super::agent_files::AttachmentParent;
use super::knowledge::{
    SpaceWriteLock, clean_changes, clean_new_entry, ensure_path_available, insert_entry,
    knowledge_write_space_with_lock, lock_changed_entry,
};
use super::knowledge_files::resolve_removed_files;
use super::knowledge_input::{KnowledgeFileChanges, stored_derived_display_name};
use super::knowledge_rebase::EntrySnapshot;
use super::knowledge_rules::check_rules_limit;
use super::request_decide::database_now;
use super::stored::require_stored_id;
use crate::entity::{
    space_agent_file as file, space_agent_file_version as version, space_knowledge as entry,
};
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, KnowledgeRepository, MemberRepository,
    RenderJobRepository,
};
use crate::{
    AgentFileError, AgentFileName, AgentFileStore, CallTarget, Caller, DisplayNameChange,
    FileStreams, KnowledgeChanges, KnowledgeError, KnowledgeInputError, NewKnowledgeEntry,
    TextSanitizer, VersionedKnowledgeTarget, Write, WriteOperation,
};
use serde::de::DeserializeOwned;

// The call's atomic upload protocol admits ten stores on every server.
pub const MAX_NEW_FILES: usize = 10;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewKnowledgeFile {
    pub name: AgentFileName,
    pub size: u64,
}

/// Reserves all new files and a hidden staging row before reports land the entry together.
pub async fn start_knowledge_create(
    write: &mut Write<'_>,
    streams: &FileStreams,
    caller: &Caller,
    space: &str,
    (input, files): (NewKnowledgeEntry, Vec<NewKnowledgeFile>),
) -> Result<Vec<AgentFileStore>, CompleteUploadError> {
    caller.person().map_err(KnowledgeError::from)?;
    check_new_files(write, &files)?;
    let (input, removed) = sanitize_new_entry(write, input)?;
    let stores = reserve_new_stores(
        write,
        caller,
        WriteOperation::CreateKnowledgeEntry,
        space,
        &files,
    )
    .await?;
    let entry = create_staging_entry(write, caller, space, &input).await?;
    let changes = KnowledgeChanges::with_files(
        (
            Some(input.path),
            input
                .display_name
                .map_or(DisplayNameChange::Keep, DisplayNameChange::Set),
        ),
        (Some(input.summary), Some(input.content)),
        None,
        KnowledgeFileChanges {
            keep: None,
            attach: stores.clone(),
            remove: Vec::new(),
        },
    )
    .map_err(KnowledgeError::from)?;
    let call = json!({
        "operation": "create_knowledge_entry",
        "changes": changes,
        "removed": removed,
        "stores": stores,
    });
    create_call_stores(
        write,
        streams,
        caller,
        (entry.space_id, entry.id),
        (files, stores, call),
    )
    .await
}

fn sanitize_new_entry(
    write: &Write<'_>,
    input: NewKnowledgeEntry,
) -> Result<(NewKnowledgeEntry, Vec<String>), KnowledgeError> {
    let mut sanitizer = TextSanitizer::new();
    let mut path = input.path;
    sanitizer.clean(&mut path, "the entry's path");
    let input = NewKnowledgeEntry { path, ..input };
    let location = input.path.clone();
    let input = clean_new_entry(
        input,
        &mut sanitizer,
        &location,
        &write.state().settings().core.texts,
    )?;
    Ok((input, sanitizer.into_removals()))
}

async fn create_staging_entry(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: &NewKnowledgeEntry,
) -> Result<entry::Model, KnowledgeError> {
    let (space_id, _, ()) = knowledge_write_space_with_lock(
        write,
        caller,
        space,
        SpaceWriteLock::Share,
        async |_, _, _| Ok(()),
    )
    .await?;
    ensure_path_available(write.transaction(), &space_id, &input.path, None).await?;
    let derived = stored_derived_display_name(
        &input.path,
        input.display_name.as_deref(),
        Some(&input.content),
    );
    insert_entry(
        (
            write.transaction(),
            write.state().settings().core.short_link_tries,
        ),
        (require_stored_id(&caller.tenant_id)?, &space_id),
        &input.path,
        (input.display_name.clone(), derived),
        (None, true),
    )
    .await
}

/// Reserves all new files before locking the entry; reports land the edit together.
pub async fn start_knowledge_change(
    write: &mut Write<'_>,
    streams: &FileStreams,
    caller: &Caller,
    space: &str,
    (target, mut changes, files): (
        VersionedKnowledgeTarget,
        KnowledgeChanges,
        Vec<NewKnowledgeFile>,
    ),
) -> Result<Vec<AgentFileStore>, CompleteUploadError> {
    caller.person().map_err(KnowledgeError::from)?;
    check_new_files(write, &files)?;
    let stores = reserve_new_stores(
        write,
        caller,
        WriteOperation::ChangeKnowledgeEntry,
        space,
        &files,
    )
    .await?;
    let (_, _, entry) = lock_changed_entry(write, caller, space, &target.target, &changes).await?;
    super::knowledge::check_version(&entry, target.version)?;
    prepare_file_call_changes(write.transaction(), &entry, &mut changes, &stores).await?;
    let before = EntrySnapshot::read(write.transaction(), &entry).await?;
    let mut sanitizer = TextSanitizer::new();
    let changes = clean_changes(
        changes,
        &mut sanitizer,
        &entry.path,
        Some((Some(&before), &write.state().settings().core.texts)),
    )
    .map_err(KnowledgeError::from)?;
    if let Some(content) = &changes.content {
        check_rules_limit(
            write.transaction(),
            &entry,
            entry.rule,
            content,
            write.state().settings().core.texts.rules as u64,
        )
        .await?;
    }
    let call = json!({"operation":"change_knowledge_entry", "version": target.version,
        "changes": changes, "removed": sanitizer.into_removals(), "stores": stores});
    create_call_stores(
        write,
        streams,
        caller,
        (entry.space_id, entry.id),
        (files, stores, call),
    )
    .await
}

async fn reserve_new_stores(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    space: &str,
    files: &[NewKnowledgeFile],
) -> Result<Vec<Uuid>, CompleteUploadError> {
    write
        .begin_operation(caller, operation, CallTarget::Space(space))
        .await?
        .map_err(KnowledgeError::from)?;
    let stores: Vec<_> = files.iter().map(|_| Uuid::now_v7()).collect();
    // Host reservations precede Core locks and roll back together on any refusal.
    for (file, id) in files.iter().zip(&stores) {
        write
            .check_store(caller, *id, file.size)
            .await?
            .map_err(KnowledgeError::from)?;
    }
    Ok(stores)
}

async fn create_call_stores(
    write: &mut Write<'_>,
    streams: &FileStreams,
    caller: &Caller,
    (space_id, entry_id): (Uuid, Uuid),
    (files, stores, call): (Vec<NewKnowledgeFile>, Vec<Uuid>, Value),
) -> Result<Vec<AgentFileStore>, CompleteUploadError> {
    let expires = SystemTime::now() + write.state().settings().core.files.unfinished_upload;
    let mut answers = Vec::new();
    for (file, id) in files.into_iter().zip(stores) {
        let pair = create_attachment_store(
            write,
            streams,
            caller,
            (space_id, AttachmentParent::Knowledge(entry_id), id),
            (file.name, file.size, call.clone(), Some(expires)),
        )
        .await?;
        answers.push(
            goal_store_answer(write.handle(), caller, write.state(), (&pair.0, &pair.1)).await?,
        );
    }
    write.finish_without_record();
    Ok(answers)
}

fn check_new_files(
    write: &Write<'_>,
    files: &[NewKnowledgeFile],
) -> Result<(), CompleteUploadError> {
    if files.is_empty() {
        return Err(KnowledgeError::from(KnowledgeInputError::InvalidFiles).into());
    }
    if files.len() > MAX_NEW_FILES {
        return Err(KnowledgeError::from(KnowledgeInputError::TooManyFiles).into());
    }
    let limit = write.state().settings().core.files.largest_file;
    for file in files {
        if file.size > limit {
            return Err(AgentFileError::FileTooLarge {
                name: file.name.clone().into(),
                size: file.size,
                limit,
            }
            .into());
        }
    }
    Ok(())
}

async fn prepare_file_call_changes(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
    changes: &mut KnowledgeChanges,
    stores: &[Uuid],
) -> Result<(), KnowledgeError> {
    if changes.path.is_some() {
        return Err(KnowledgeInputError::PathChange.into());
    }
    if changes.rule.is_some() {
        return Err(KnowledgeInputError::NotAccepted("rule").into());
    }
    if let Some(keep) = changes.files.keep.take() {
        changes.files.remove = resolve_removed_files(tx, entry, &keep).await?;
    }
    // Keeps `clean_changes` and `call_changes` valid on file-only edits until landing maps file IDs.
    changes.files.attach = stores.to_vec();
    Ok(())
}

pub(super) fn call_stores(row: &version::Model) -> Result<Vec<Uuid>, AgentFileError> {
    row.attach_call
        .as_ref()
        .and_then(|call| call.get("stores"))
        .map(|ids| {
            serde_json::from_value(ids.clone()).map_err(|error| DbErr::Json(error.to_string()))
        })
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(Into::into)
}

pub(super) fn call_operation(row: &version::Model) -> WriteOperation {
    match row
        .attach_call
        .as_ref()
        .and_then(|call| call.get("operation"))
        .and_then(Value::as_str)
    {
        Some("change_knowledge_entry") => WriteOperation::ChangeKnowledgeEntry,
        Some("create_knowledge_entry") => WriteOperation::CreateKnowledgeEntry,
        _ => WriteOperation::AttachKnowledge,
    }
}

pub(super) fn call_changes(
    row: &version::Model,
) -> Result<Option<KnowledgeChanges>, AgentFileError> {
    let Some(value) = row
        .attach_call
        .as_ref()
        .and_then(|call| call.get("changes"))
    else {
        return Ok(None);
    };
    let files: KnowledgeFileChanges = read_call_value(&value["files"])?;
    KnowledgeChanges::with_files(
        (
            read_call_value(&value["path"])?,
            read_call_value(&value["display_name"])?,
        ),
        (
            read_call_value(&value["summary"])?,
            read_call_value(&value["content"])?,
        ),
        read_call_value(&value["rule"])?,
        files,
    )
    .map(Some)
    .map_err(|error| AgentFileError::Internal(error.into()))
}

fn read_call_value<T: DeserializeOwned>(value: &Value) -> Result<T, AgentFileError> {
    serde_json::from_value(value.clone()).map_err(|error| DbErr::Json(error.to_string()).into())
}

pub(super) fn call_removed(row: &version::Model) -> Result<Vec<String>, AgentFileError> {
    row.attach_call
        .as_ref()
        .and_then(|call| call.get("removed"))
        .map(|removed| {
            serde_json::from_value(removed.clone()).map_err(|error| DbErr::Json(error.to_string()))
        })
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(Into::into)
}

pub(super) fn is_staged(row: &version::Model) -> bool {
    row.attach_call
        .as_ref()
        .is_some_and(|call| call.get("staged").is_some())
}

/// All landing and ending paths lock space, entry, files and stores in the same order.
pub(super) async fn lock_call_rows(
    tx: &DatabaseTransaction,
    row: &version::Model,
) -> Result<(HashMap<Uuid, file::Model>, Vec<version::Model>), AgentFileError> {
    let ids = call_stores(row)?;
    if ids.is_empty() {
        return Ok((HashMap::new(), Vec::new()));
    }
    crate::lock_tenant_for_write(tx, &row.tenant_id.to_string())
        .await
        .map_err(super::space_access::SpaceAccessError::from)?;
    let members = MemberRepository::builder().connection(tx).build();
    if call_operation(row) == WriteOperation::ChangeKnowledgeEntry
        && call_changes(row)?.is_some_and(|changes| changes.content.is_some())
    {
        members.lock_space(&row.space_id.to_string()).await?;
    } else {
        members.share_space(&row.space_id.to_string()).await?;
    }
    KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id(
            &row.knowledge_id
                .ok_or(AgentFileError::NotFound)?
                .to_string(),
        )
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let versions = AgentFileVersionRepository::builder().connection(tx).build();
    let candidates = versions.by_ids(&ids).await?;
    if candidates.len() != ids.len()
        || candidates.iter().any(|candidate| {
            candidate.tenant_id != row.tenant_id || candidate.knowledge_id != row.knowledge_id
        })
    {
        return Err(AgentFileError::NotFound);
    }
    let files = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .lock_by_ids_asc(&candidates.iter().map(|row| row.file_id).collect::<Vec<_>>())
        .await?
        .into_iter()
        .map(|file| (file.id, file))
        .collect();
    let mut rows: HashMap<_, _> = versions
        .lock_ids(ids.clone())
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let ordered = ids
        .into_iter()
        .map(|id| rows.remove(&id).ok_or(AgentFileError::NotFound))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((files, ordered))
}

pub(super) async fn stage_store(
    write: &mut Write<'_>,
    row: &version::Model,
    reported_at: i64,
    content: PreparedVersion,
) -> Result<(), AgentFileError> {
    let tx = write.transaction();
    super::agent_file_stores::keep_staged_text(tx, row, &content).await?;
    let mut call = row.attach_call.clone().ok_or(AgentFileError::StoreEnded)?;
    call["staged"] = json!({"reported_at": reported_at, "content": content});
    let mut model = row.clone().into_active_model();
    model.attach_call = Set(Some(call));
    AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .update(model)
        .await?;
    RenderJobRepository::builder()
        .connection(tx)
        .build()
        .delete_extract_for_version(row.tenant_id, row.id)
        .await?;
    write.finish_without_record();
    Ok(())
}

pub(super) async fn end_knowledge_call_stores(
    write: &mut Write<'_>,
    row: &version::Model,
    tenant: &str,
    refusal: (&str, Option<Value>),
    operation: WriteOperation,
) -> Result<bool, AgentFileError> {
    let (_, rows) = lock_call_rows(write.transaction(), row).await?;
    if rows.is_empty() {
        return Ok(false);
    }
    let is_create = call_operation(row) == WriteOperation::CreateKnowledgeEntry;
    let tx = write.transaction();
    let now = database_now(tx).await?;
    queue_version_bytes_for_deletion(tx, &rows, PurgeClass::Hour, now.into()).await?;
    for row in rows
        .iter()
        .filter(|row| row.completed_at.is_none() && row.refused_at.is_none())
    {
        end_store_single(
            write,
            row,
            tenant,
            (refusal.0, refusal.1.clone()),
            operation,
        )
        .await?;
    }
    if is_create && let Some(knowledge_id) = row.knowledge_id {
        KnowledgeRepository::builder()
            .connection(write.transaction())
            .build()
            .release_unpublished(&[knowledge_id], now.timestamp_millis())
            .await?;
    }
    Ok(true)
}
