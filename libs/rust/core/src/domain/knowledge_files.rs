use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;
use std::time::SystemTime;

use chrono::{DateTime, FixedOffset};
use lorebay_http::ApiTime;
use lorebay_storage::{
    Erasure, ErasureCause, ErasureRecord, PurgeClass, Scope, ScopeKind, StorageError,
};
use sea_orm::sea_query::{Expr, ExprTrait, LockType};
use sea_orm::{ColumnTrait, Condition, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::Serialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_stores::{
    CompleteUploadError, ExtractFence, PreparedVersion, check_extract_fence, check_scopes,
    check_store_owner_pub, create_attachment_store, end_store, ended_store_error,
    erase_person_file_version, erase_person_file_version_in, file_parent, goal_store_answer,
    part_open, publish_person_attachment, queue_version_bytes_for_deletion, received,
    record_file_uploaded, replay_file_version_removals, staged_content,
};
use super::agent_files::{
    AttachmentParent, agent_file_refs, file_adder, file_display_name, file_person_names,
    numbered_file_name,
};
use super::key::{KeyKind, format_key};
use super::knowledge::lock_changed_entry;
use super::knowledge::{
    DirectChange, SpaceWriteLock, apply_direct_change, check_version, finish_direct_create,
    knowledge_write_entry, knowledge_write_space_with_lock, latest, named_entry,
    resolved_display_name,
};
use super::knowledge_file_calls::{
    call_changes, call_operation, call_removed, call_stores, is_staged, lock_call_rows, stage_store,
};
use super::knowledge_input::KnowledgeFileChanges;
use super::knowledge_rules::check_rules_limit;
use super::people::people_with_former;
use super::person_requests::{replay_knowledge_submission, submit_in_space, submit_staged_create};
use super::short_links::{LinkKind, short_link};
use super::space_access::SpaceAccessError;
use super::space_files::{
    AttachmentEntry, AttachmentKind, AttachmentProposal, FileAttachment, FileVisibility,
};
use super::stored::{require_stored_id, stored_time};
use super::time::now_millis;
use crate::entity::space_agent_file::Column as FileColumn;
use crate::entity::space_pin::Column as PinColumn;
use crate::entity::{
    space_agent_file as file, space_agent_file_version as stored, space_knowledge as entry,
    space_knowledge_proposal as proposal, space_knowledge_version as version,
};
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, KnowledgeProposalRepository,
    KnowledgeRepository, KnowledgeVersionRepository, PersonRequestRepository, PinRepository,
    published_attachment_condition, review_attachment_condition,
};
use crate::{
    AgentFileError, AgentFileName, AgentFileStore, CallTarget, Caller, CompletedUpload,
    DisplayNameChange, Entitlements, FileAdder, FileStreams, KnowledgeChanges, KnowledgeEntry,
    KnowledgeEntryWrite, KnowledgeError, KnowledgeInputError, KnowledgeProposalEntryFile,
    KnowledgeTarget, KnowledgeWriteOutcome, LibrarySettings, LibraryState, OperationHandle,
    PersonRequestContent, Refs, SpaceRole, VersionedKnowledgeTarget, Write, WriteOperation,
};

#[derive(Clone, Debug, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeEntryFile {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub key: String,
    pub name: String,
    pub short_link: Option<String>,
    pub attached_by: FileAdder,
    pub attached_at: ApiTime,
}

pub(super) fn file_ids(value: Option<&Value>) -> Result<Vec<Uuid>, DbErr> {
    value
        .map(|ids| serde_json::from_value(ids.clone()))
        .transpose()
        .map(|ids| ids.unwrap_or_default())
        .map_err(|error| DbErr::Json(error.to_string()))
}

pub(super) fn stored_file_ids(ids: &[Uuid]) -> Option<Value> {
    (!ids.is_empty()).then(|| json!(ids))
}

pub(super) fn removes_only_published_files(
    proposal: &proposal::Model,
    published: Option<&Value>,
) -> Result<bool, DbErr> {
    let Some(removed) = &proposal.removed_file_ids else {
        return Ok(true);
    };
    let published = file_ids(published)?;
    Ok(file_ids(Some(removed))?
        .iter()
        .all(|id| published.contains(id)))
}

pub(super) async fn read_entry_files(
    tx: &DatabaseTransaction,
    settings: &LibrarySettings,
    tenant: Uuid,
    versions: &[(&entry::Model, &version::Model)],
) -> Result<HashMap<Uuid, Vec<KnowledgeEntryFile>>, DbErr> {
    let wanted = versions
        .iter()
        .filter(|(entry, _)| entry.deleted_at.is_none())
        .map(|(entry, version)| Ok((entry.id, file_ids(version.file_ids.as_ref())?)))
        .collect::<Result<HashMap<_, _>, DbErr>>()?;
    let ids: HashSet<_> = wanted.values().flatten().copied().collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let entry_ids: Vec<_> = wanted.keys().copied().collect();
    let files = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .knowledge_files(tenant, &entry_ids)
        .await?
        .into_iter()
        .filter(|file| file.knowledge_name.is_some() && ids.contains(&file.id))
        .collect::<Vec<_>>();
    let versions = FileVisibility::load(tx, &files).await?;
    let people = file_person_names(tx, &tenant.to_string(), &files, versions.rows()).await?;
    let mut by_entry = HashMap::<Uuid, Vec<KnowledgeEntryFile>>::new();
    for file in files.iter().filter(|file| versions.visible(file)) {
        let Some((entry, version)) = file.knowledge_id.zip(versions.version(file.id)) else {
            continue;
        };
        if !wanted[&entry].contains(&file.id) {
            continue;
        }
        let attached_at = version
            .completed_at
            .ok_or_else(|| DbErr::Type("Missing attachment time".into()))?;
        by_entry.entry(entry).or_default().push(KnowledgeEntryFile {
            id: file.id,
            key: format_key(KeyKind::File, file.number),
            name: file_display_name(file),
            short_link: short_link(settings, LinkKind::File, &file.link_token),
            attached_by: file_adder(version.person_id, &people)?,
            attached_at: ApiTime(attached_at.to_utc()),
        });
    }
    Ok(by_entry)
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AttachKnowledgeInput {
    pub target: VersionedKnowledgeTarget,
    pub name: AgentFileName,
    pub size: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeUpload {
    pub file: Option<KnowledgeProposalEntryFile>,
    pub outcome: KnowledgeWriteOutcome<KnowledgeEntryWrite>,
}

/// Opens a file store. The entry or proposal changes only when the report commits.
pub async fn start_knowledge_file(
    write: &mut Write<'_>,
    streams: &FileStreams,
    caller: &Caller,
    space: &str,
    input: AttachKnowledgeInput,
) -> Result<AgentFileStore, CompleteUploadError> {
    caller.person().map_err(KnowledgeError::from)?;
    let limit = write.state().settings().core.files.largest_file;
    if input.size > limit {
        return Err(AgentFileError::FileTooLarge {
            name: String::from(input.name),
            size: input.size,
            limit,
        }
        .into());
    }
    write
        .begin_operation(
            caller,
            WriteOperation::AttachKnowledge,
            CallTarget::Space(space),
        )
        .await?
        .map_err(KnowledgeError::from)?;
    let store_id = Uuid::now_v7();
    write
        .check_store(caller, store_id, input.size)
        .await?
        .map_err(KnowledgeError::from)?;
    let (_, _, entry) = knowledge_write_entry(
        write,
        caller,
        space,
        &input.target.target,
        SpaceWriteLock::Share,
    )
    .await?;
    check_version(&entry, input.target.version)?;
    let (file, row) = create_attachment_store(
        write,
        streams,
        caller,
        (
            entry.space_id,
            AttachmentParent::Knowledge(entry.id),
            store_id,
        ),
        (
            input.name,
            input.size,
            json!({"version": input.target.version}),
            None,
        ),
    )
    .await?;
    let answer = goal_store_answer(write.handle(), caller, write.state(), (&file, &row)).await?;
    write.finish_without_record();
    Ok(answer)
}

pub(super) async fn complete_knowledge_file(
    write: &mut Write<'_>,
    caller: &Caller,
    candidate: stored::Model,
    (reported_at, content, fence): (i64, Option<PreparedVersion>, Option<ExtractFence>),
) -> Result<Result<CompletedUpload, CompleteUploadError>, CompleteUploadError> {
    let (files, siblings) = begin_knowledge_complete(write, caller, &candidate, fence).await?;
    let access = knowledge_report_access(write, caller, &candidate).await;
    let (parent, row) = lock_knowledge_upload(write.transaction(), caller, &candidate).await?;
    if row.refused_at.is_some() {
        return Err(ended_store_error(&row, caller, &write.state().settings().catalogs).into());
    }
    let (_, role, entry) = match access {
        Ok(access) => access,
        Err(error) => return refuse_knowledge_store(write, caller, (&row, fence), error).await,
    };
    if let Some(done) = completed_knowledge_report(write, caller, (&parent, &row)).await? {
        return Ok(Ok(done));
    }
    part_open(&row, received(&row)?)?;
    let base = if call_operation(&row) == WriteOperation::CreateKnowledgeEntry {
        None
    } else {
        Some(attachment_base(&row)?)
    };
    if let Err(error) = check_call_landing(write, &entry, &row, base).await {
        return refuse_knowledge_store(write, caller, (&row, fence), error).await;
    }
    let content = content.ok_or(AgentFileError::Storage(StorageError::Corrupt))?;
    if let Some(fence) = fence
        && !check_extract_fence(write, row.id, fence).await?
    {
        return Err(AgentFileError::StoreEnded.into());
    }
    if siblings
        .iter()
        .any(|other| other.id != row.id && !is_staged(other))
    {
        stage_store(write, &row, reported_at, content).await?;
        return Ok(Ok(CompletedUpload::Staged(
            goal_store_answer(write.handle(), caller, write.state(), (&parent, &row)).await?,
        )));
    }
    let (file, row) = publish_call_files(
        write,
        caller,
        (parent, row),
        (reported_at, content, fence),
        (files, siblings),
    )
    .await?;
    Ok(Ok(CompletedUpload::Knowledge(Box::new(
        land_knowledge_file(write, caller, (role, entry, base), (file, row)).await?,
    ))))
}

async fn begin_knowledge_complete(
    write: &mut Write<'_>,
    caller: &Caller,
    candidate: &stored::Model,
    fence: Option<ExtractFence>,
) -> Result<(HashMap<Uuid, file::Model>, Vec<stored::Model>), CompleteUploadError> {
    check_store_owner_pub(caller, candidate)?;
    let space = candidate.space_id.to_string();
    if fence.is_none() {
        write
            .begin_operation(caller, call_operation(candidate), CallTarget::Space(&space))
            .await?
            .map_err(KnowledgeError::from)?;
    }
    write
        .check_tenant(&caller.tenant_id)
        .map_err(KnowledgeError::from)?;
    // `knowledge_report_access` takes `NoKeyUpdate` on `tenant`; hold it before any child lock.
    super::tenants::lock_tenant_for_person_change(write.transaction(), &caller.tenant_id)
        .await
        .map_err(|error| KnowledgeError::from(SpaceAccessError::from(error)))?;
    Ok(lock_call_rows(write.transaction(), candidate).await?)
}

async fn knowledge_report_access(
    write: &Write<'_>,
    caller: &Caller,
    row: &stored::Model,
) -> Result<(String, SpaceRole, entry::Model), KnowledgeError> {
    let target = KnowledgeTarget::from_reference(
        row.knowledge_id
            .ok_or(AgentFileError::NotFound)?
            .to_string(),
    )?;
    let space = row.space_id.to_string();
    if call_operation(row) == WriteOperation::CreateKnowledgeEntry {
        return knowledge_write_space_with_lock(
            write,
            caller,
            &space,
            SpaceWriteLock::Share,
            async |transaction, id, _| {
                KnowledgeRepository::builder()
                    .connection(transaction)
                    .build()
                    .target(id, &target, true)
                    .await?
                    .ok_or(KnowledgeError::NotFound)
            },
        )
        .await;
    }
    match call_changes(row)? {
        Some(changes) => lock_changed_entry(write, caller, &space, &target, &changes).await,
        None => knowledge_write_entry(write, caller, &space, &target, SpaceWriteLock::Share).await,
    }
}

async fn completed_knowledge_report(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, row): (&file::Model, &stored::Model),
) -> Result<Option<CompletedUpload>, CompleteUploadError> {
    let answer = if row.completed_at.is_some() {
        CompletedUpload::Knowledge(Box::new(
            replay_knowledge_upload((write.state(), write.handle()), caller, (parent, row)).await?,
        ))
    } else if is_staged(row) {
        CompletedUpload::Staged(
            goal_store_answer(write.handle(), caller, write.state(), (parent, row)).await?,
        )
    } else {
        return Ok(None);
    };
    write.finish_without_record();
    Ok(Some(answer))
}

async fn check_call_landing(
    write: &Write<'_>,
    entry: &entry::Model,
    row: &stored::Model,
    base: Option<i64>,
) -> Result<(), KnowledgeError> {
    let Some(base) = base else {
        if entry.latest_version.is_some() || entry.deleted_at.is_none() || entry.path_key.is_none()
        {
            return Err(KnowledgeError::NotFound);
        }
        return Ok(());
    };
    check_version(entry, base)?;
    if let Some(changes) = call_changes(row)?
        && let Some(content) = changes.content
    {
        check_rules_limit(
            write.transaction(),
            entry,
            entry.rule,
            &content,
            write.state().settings().core.texts.rules as u64,
        )
        .await?;
    }
    Ok(())
}

async fn publish_call_files(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, row): (file::Model, stored::Model),
    current: (i64, PreparedVersion, Option<ExtractFence>),
    (mut files, siblings): (HashMap<Uuid, file::Model>, Vec<stored::Model>),
) -> Result<(file::Model, stored::Model), CompleteUploadError> {
    if siblings.is_empty() {
        return Ok(publish_person_attachment(write, (parent, row), current).await?);
    }
    let mut current = Some(current);
    let mut answer = None;
    // Publishing each store settles its own Host reservation and creates its own preview jobs.
    for sibling in siblings {
        let parent = files
            .remove(&sibling.file_id)
            .ok_or(AgentFileError::NotFound)?;
        let prepared = if sibling.id == row.id {
            current.take().ok_or(AgentFileError::StoreEnded)?
        } else {
            let (at, content) = staged_content(&sibling)?.ok_or(AgentFileError::StoreEnded)?;
            (at, content, None)
        };
        let (file, completed) =
            publish_person_attachment(write, (parent, sibling), prepared).await?;
        record_file_uploaded(
            write,
            caller,
            &file,
            completed.version_number,
            received(&completed)?,
        );
        create_file_jobs(write, &file, &completed).await?;
        if completed.id == row.id {
            answer = Some((file, completed));
        }
    }
    answer.ok_or_else(|| AgentFileError::StoreEnded.into())
}

async fn create_file_jobs(
    write: &Write<'_>,
    file: &file::Model,
    row: &stored::Model,
) -> Result<(), AgentFileError> {
    super::previews::create_jobs_for_version(
        write.transaction(),
        (file.file_name.as_deref(), row),
        (
            &write.state().settings().preview_kinds,
            write.state().settings().core.files.largest_preview,
        ),
        None,
        row.completed_at.ok_or(AgentFileError::NotFound)?.to_utc(),
    )
    .await?;
    Ok(())
}

async fn lock_knowledge_upload(
    tx: &DatabaseTransaction,
    caller: &Caller,
    candidate: &stored::Model,
) -> Result<(file::Model, stored::Model), AgentFileError> {
    let parent = file_parent(
        tx,
        (candidate.tenant_id, candidate.file_id),
        Some(LockType::Update),
    )
    .await?;
    let row = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .in_tenant_by_id((candidate.tenant_id, candidate.id), Some(LockType::Update))
        .await?
        .ok_or(AgentFileError::NotFound)?;
    check_store_owner_pub(caller, &row)?;
    check_scopes(tx, &row).await?;
    Ok((parent, row))
}

async fn land_knowledge_file(
    write: &mut Write<'_>,
    caller: &Caller,
    (role, entry, base): (SpaceRole, entry::Model, Option<i64>),
    (file, row): (file::Model, stored::Model),
) -> Result<KnowledgeUpload, CompleteUploadError> {
    let operation = call_operation(&row);
    let (changes, stores) = landing_changes(write.transaction(), &file, &row).await?;
    let removed = call_removed(&row)?;
    if operation == WriteOperation::CreateKnowledgeEntry {
        return land_knowledge_create(
            write,
            caller,
            (role, entry, changes),
            (&row, &stores, &removed),
        )
        .await;
    }
    let base = base.ok_or(AgentFileError::StoreEnded)?;
    let outcome = land_knowledge_change(
        write,
        caller,
        (operation, role, entry, base),
        (changes, &row, &stores, &removed),
    )
    .await?;
    if stores.is_empty() {
        let file = file_parent(write.transaction(), (file.tenant_id, file.id), None).await?;
        create_file_jobs(write, &file, &row).await?;
        return Ok(KnowledgeUpload {
            file: Some(proposal_file(write.state().settings(), &file)),
            outcome,
        });
    }
    Ok(KnowledgeUpload {
        file: None,
        outcome,
    })
}

async fn land_knowledge_change(
    write: &mut Write<'_>,
    caller: &Caller,
    (operation, role, entry, base): (WriteOperation, SpaceRole, entry::Model, i64),
    (changes, row, stores, removed): (KnowledgeChanges, &stored::Model, &[Uuid], &[String]),
) -> Result<KnowledgeWriteOutcome<KnowledgeEntryWrite>, CompleteUploadError> {
    if role == SpaceRole::Contributor {
        let target =
            KnowledgeTarget::from_reference(entry.id.to_string()).map_err(KnowledgeError::from)?;
        let target = VersionedKnowledgeTarget::new(target, base).map_err(KnowledgeError::from)?;
        let mut submitted = submit_in_space(
            write,
            caller,
            operation,
            &entry.space_id.to_string(),
            PersonRequestContent::Change {
                target,
                changes,
                rationale: None,
            },
        )
        .await?;
        set_landed_attach_call(
            write.transaction(),
            row,
            (Some(base), stores, removed),
            None,
        )
        .await?;
        submitted.removed = removed.to_vec();
        return Ok(KnowledgeWriteOutcome::Proposed(Box::new(submitted)));
    }
    let published = publish_attachment(
        write,
        caller,
        (entry, changes),
        row,
        (Some(base), stores, removed),
    )
    .await?;
    Ok(KnowledgeWriteOutcome::Direct(KnowledgeEntryWrite {
        entry: published,
        removed: removed.to_vec(),
    }))
}

async fn land_knowledge_create(
    write: &mut Write<'_>,
    caller: &Caller,
    (role, entry, changes): (SpaceRole, entry::Model, KnowledgeChanges),
    (row, stores, removed): (&stored::Model, &[Uuid], &[String]),
) -> Result<KnowledgeUpload, CompleteUploadError> {
    let outcome = if role == SpaceRole::Contributor {
        let mut submitted = submit_staged_create(
            write,
            caller,
            WriteOperation::CreateKnowledgeEntry,
            &entry.space_id.to_string(),
            (entry, changes),
        )
        .await?;
        set_landed_attach_call(write.transaction(), row, (None, stores, removed), None).await?;
        submitted.removed = removed.to_vec();
        KnowledgeWriteOutcome::Proposed(Box::new(submitted))
    } else {
        let published = publish_staged_create(write, caller, entry, changes).await?;
        set_landed_attach_call(write.transaction(), row, (None, stores, removed), Some(1)).await?;
        KnowledgeWriteOutcome::Direct(KnowledgeEntryWrite {
            entry: published,
            removed: removed.to_vec(),
        })
    };
    Ok(KnowledgeUpload {
        file: None,
        outcome,
    })
}

async fn publish_staged_create(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
    changes: KnowledgeChanges,
) -> Result<KnowledgeEntry, CompleteUploadError> {
    let summary = changes
        .summary
        .ok_or_else(|| anyhow::anyhow!("Create call has no summary"))?;
    let content = changes
        .content
        .ok_or_else(|| anyhow::anyhow!("Create call has no content"))?;
    publish_entry_files(write, &entry, &changes.files.attach).await?;
    let mut model = entry.into_active_model();
    model.latest_version = Set(Some(1));
    model.deleted_at = Set(None);
    model.updated_at = Set(stored_time(now_millis()?)?);
    let entry = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    Ok(finish_direct_create(write, caller, entry, summary, content).await?)
}

async fn landing_changes(
    tx: &DatabaseTransaction,
    file: &file::Model,
    row: &stored::Model,
) -> Result<(KnowledgeChanges, Vec<Uuid>), CompleteUploadError> {
    let files = KnowledgeFileChanges {
        attach: vec![file.id],
        ..Default::default()
    };
    let mut changes = match call_changes(row)? {
        Some(changes) => changes,
        None => {
            KnowledgeChanges::with_files((None, DisplayNameChange::Keep), (None, None), None, files)
                .map_err(KnowledgeError::from)?
        }
    };
    let stores = call_stores(row)?;
    if !stores.is_empty() {
        let rows = AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .by_ids(&stores)
            .await?;
        changes.files.attach = stores
            .iter()
            .filter_map(|id| rows.iter().find(|row| row.id == *id).map(|row| row.file_id))
            .collect();
    }
    Ok((changes, stores))
}

// Version erasure leaves gaps in the numbers, so the base can't tell which version a store made.
async fn publish_attachment(
    write: &mut Write<'_>,
    caller: &Caller,
    (entry, changes): (entry::Model, KnowledgeChanges),
    row: &stored::Model,
    call: (Option<i64>, &[Uuid], &[String]),
) -> Result<KnowledgeEntry, CompleteUploadError> {
    let change = DirectChange::builder()
        .operation(call_operation(row))
        .entry(entry)
        .changes(changes)
        .copy(None)
        .build();
    let published = apply_direct_change(write, caller, change).await?;
    set_landed_attach_call(write.transaction(), row, call, published.version).await?;
    Ok(published)
}

async fn set_landed_attach_call(
    tx: &DatabaseTransaction,
    row: &stored::Model,
    (base, stores, removed): (Option<i64>, &[Uuid], &[String]),
    created_version: Option<i64>,
) -> Result<(), AgentFileError> {
    if stores.is_empty() {
        let Some(version) = created_version else {
            return Ok(());
        };
        let mut call = row.attach_call.clone().ok_or(AgentFileError::StoreEnded)?;
        call["created_version"] = json!(version);
        AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .set_attach_calls(row.tenant_id, from_ref(&row.id), call)
            .await?;
        return Ok(());
    }
    let operation = match call_operation(row) {
        WriteOperation::ChangeKnowledgeEntry => "change_knowledge_entry",
        WriteOperation::CreateKnowledgeEntry => "create_knowledge_entry",
        _ => "attach_knowledge",
    };
    let mut call = json!({
        "operation": operation,
        "stores": stores,
        "removed": removed,
    });
    if let Some(base) = base {
        call["version"] = json!(base);
    }
    if let Some(version) = created_version {
        call["created_version"] = json!(version);
    }
    // Strip `changes` and `staged` on landing so erased versions/proposals retain no entry text.
    AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .set_attach_calls(row.tenant_id, stores, call)
        .await?;
    Ok(())
}

pub(super) async fn replay_knowledge_upload(
    (state, handle): (&LibraryState, OperationHandle<'_>),
    caller: &Caller,
    (file, row): (&file::Model, &stored::Model),
) -> Result<KnowledgeUpload, CompleteUploadError> {
    let tx = handle.transaction();
    let mut outcome = if let Some(proposal) = file.proposal_id {
        KnowledgeWriteOutcome::Proposed(Box::new(
            replay_knowledge_submission((state, handle), caller, proposal).await?,
        ))
    } else {
        let entry = attachment_entry_row(tx, file).await?;
        if entry.deleted_at.is_some() {
            return Err(AgentFileError::NotFound.into());
        }
        let mut version = KnowledgeVersionRepository::builder()
            .connection(tx)
            .build()
            .in_tenant_by_number(file.tenant_id, entry.id, created_version(row)?)
            .await?;
        if version.erased_at.is_some() {
            version = latest(tx, &entry).await?;
        }
        KnowledgeWriteOutcome::Direct(KnowledgeEntryWrite {
            entry: named_entry((state, caller), handle, entry, version).await?,
            removed: Vec::new(),
        })
    };
    let removed = call_removed(row)?;
    match &mut outcome {
        KnowledgeWriteOutcome::Direct(entry) => entry.removed = removed,
        KnowledgeWriteOutcome::Proposed(request) => request.removed = removed,
    }
    Ok(KnowledgeUpload {
        file: call_stores(row)?
            .is_empty()
            .then(|| proposal_file(state.settings(), file)),
        outcome,
    })
}

fn attachment_base(row: &stored::Model) -> Result<i64, AgentFileError> {
    row.attach_call
        .as_ref()
        .and_then(|call| call.get("version"))
        .and_then(Value::as_i64)
        .ok_or(AgentFileError::StoreEnded)
}

fn created_version(row: &stored::Model) -> Result<i64, AgentFileError> {
    let recorded = row
        .attach_call
        .as_ref()
        .and_then(|call| call.get("created_version"))
        .and_then(Value::as_i64);
    match recorded {
        Some(version) => Ok(version),
        None => attachment_base(row)?
            .checked_add(1)
            .ok_or(AgentFileError::StoreEnded),
    }
}

async fn refuse_knowledge_store(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, fence): (&stored::Model, Option<ExtractFence>),
    error: KnowledgeError,
) -> Result<Result<CompletedUpload, CompleteUploadError>, CompleteUploadError> {
    let Some(code) = knowledge_refusal_code(&error) else {
        return Err(error.into());
    };
    if row.completed_at.is_some() {
        return Err(error.into());
    }
    if let Some(fence) = fence
        && !check_extract_fence(write, row.id, fence).await?
    {
        return Err(AgentFileError::StoreEnded.into());
    }
    queue_version_bytes_for_deletion(
        write.transaction(),
        from_ref(row),
        PurgeClass::Hour,
        SystemTime::now(),
    )
    .await?;
    let values = json!({"detail": error.message().english()});
    end_store(
        write,
        row,
        &caller.tenant_id,
        (code, Some(values)),
        WriteOperation::RefuseAgentFile,
    )
    .await?;
    Ok(Err(error.into()))
}

fn knowledge_refusal_code(error: &KnowledgeError) -> Option<&'static str> {
    match error {
        KnowledgeError::VersionChanged { .. } => Some("knowledge.version_changed"),
        KnowledgeError::RulesLimitReached { .. } => Some("knowledge.rules_limit_reached"),
        KnowledgeError::NotFound | KnowledgeError::Access(SpaceAccessError::NotFound) => {
            Some("not_found.generic")
        }
        KnowledgeError::Access(SpaceAccessError::PermissionRequired) => {
            Some("access.role_not_allowed")
        }
        KnowledgeError::Access(SpaceAccessError::Archived { .. }) => Some("space.archived"),
        KnowledgeError::Access(SpaceAccessError::Held { .. }) => Some("space.held"),
        KnowledgeError::EntryRemoved => Some("knowledge.entry_removed"),
        KnowledgeError::Access(_)
        | KnowledgeError::Caller(_)
        | KnowledgeError::ConfirmMismatch
        | KnowledgeError::Database(_)
        | KnowledgeError::EraseConfirm(_)
        | KnowledgeError::PreviewChanged(_)
        | KnowledgeError::File(_)
        | KnowledgeError::Input(_)
        | KnowledgeError::Internal(_)
        | KnowledgeError::InvalidCursor
        | KnowledgeError::InvalidFilter
        | KnowledgeError::InvalidHealthFlag
        | KnowledgeError::InvalidHealthFolder
        | KnowledgeError::InvalidInput { .. }
        | KnowledgeError::InvalidMarkBatch { .. }
        | KnowledgeError::InvalidMarkVersionConflict
        | KnowledgeError::InvalidPageSize(_)
        | KnowledgeError::InvalidReviewDate
        | KnowledgeError::KeywordTooLong(_)
        | KnowledgeError::MergeAvailable(..)
        | KnowledgeError::NameTaken { .. }
        | KnowledgeError::NameTakenByProposal { .. }
        | KnowledgeError::OwnVersionMark
        | KnowledgeError::ProposalOpen { .. }
        | KnowledgeError::RelayNotAllowed(_)
        | KnowledgeError::Unsupported => None,
    }
}

pub(super) fn upload_file_error(error: CompleteUploadError) -> AgentFileError {
    match error {
        CompleteUploadError::File(error) => error,
        CompleteUploadError::Database(error) => error.into(),
        CompleteUploadError::Knowledge(KnowledgeError::Access(error)) => error.into(),
        CompleteUploadError::Knowledge(KnowledgeError::NotFound) => AgentFileError::NotFound,
        CompleteUploadError::Knowledge(error) if knowledge_refusal_code(&error).is_some() => {
            AgentFileError::GoalRefused {
                code: knowledge_refusal_code(&error)
                    .unwrap_or("validation.failed")
                    .to_owned(),
                detail: error.message(),
            }
        }
        error => AgentFileError::Internal(error.into()),
    }
}

pub(super) fn proposal_file(
    settings: &LibrarySettings,
    file: &file::Model,
) -> KnowledgeProposalEntryFile {
    KnowledgeProposalEntryFile {
        id: file.id.to_string(),
        key: format_key(KeyKind::File, file.number),
        short_link: short_link(settings, LinkKind::File, &file.link_token),
        name: file_display_name(file),
    }
}

pub(super) async fn load_knowledge_attachment(
    tx: &DatabaseTransaction,
    caller: &Caller,
    file: &file::Model,
    version: Option<&stored::Model>,
) -> Result<(FileAttachment, HashMap<String, (String, bool)>), AgentFileError> {
    let entry = attachment_entry_row(tx, file).await?;
    let name = resolved_display_name(&entry);
    let proposal = load_attachment_proposal(tx, file, entry.id).await?;
    let version = version.ok_or(AgentFileError::NotFound)?;
    let person = version.person_id.ok_or(AgentFileError::NotFound)?;
    let people = people_with_former(tx, &caller.tenant_id, &[person.to_string()]).await?;
    let attached_by = file_adder(Some(person), &people)?;
    let attached_at = ApiTime(
        version
            .completed_at
            .ok_or(AgentFileError::NotFound)?
            .to_utc(),
    );
    let kind = if proposal.is_some() {
        AttachmentKind::Proposal
    } else {
        AttachmentKind::Entry
    };
    Ok((
        FileAttachment {
            kind,
            goal: None,
            check: None,
            proposal,
            entry: Some(AttachmentEntry {
                id: entry.id,
                key: format_key(KeyKind::Knowledge, entry.number),
                path: entry.path,
                name,
            }),
            attached_by,
            attached_at,
        },
        people,
    ))
}

async fn attachment_entry_row(
    tx: &DatabaseTransaction,
    file: &file::Model,
) -> Result<entry::Model, AgentFileError> {
    let id = file.knowledge_id.ok_or(AgentFileError::NotFound)?;
    KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .in_space_by_id((file.tenant_id, file.space_id), id)
        .await?
        .ok_or(AgentFileError::NotFound)
}

async fn load_attachment_proposal(
    tx: &DatabaseTransaction,
    file: &file::Model,
    entry: Uuid,
) -> Result<Option<AttachmentProposal>, AgentFileError> {
    if file.knowledge_name.is_some() {
        return Ok(None);
    }
    let id = file.proposal_id.ok_or(AgentFileError::NotFound)?;
    let row = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .in_tenant_by_id(file.tenant_id, id, Some((file.space_id, entry)))
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let number = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .read_in_tenant(&file.tenant_id.to_string(), &row.request_id.to_string())
        .await?
        .and_then(|request| request.number)
        .ok_or(AgentFileError::NotFound)?;
    Ok(Some(AttachmentProposal {
        id,
        request_id: row.request_id,
        request_key: format_key(KeyKind::Request, number),
    }))
}

pub(super) async fn place_proposal_files(
    tx: &DatabaseTransaction,
    proposal: &proposal::Model,
) -> Result<(), AgentFileError> {
    let ids = file_ids(proposal.attached_file_ids.as_ref())?;
    if ids.is_empty() {
        return Ok(());
    }
    let files = AgentFileRepository::builder().connection(tx).build();
    let mut names = HashSet::new();
    let mut ordered = files.in_tenant(proposal.tenant_id, &ids).await?;
    ordered.sort_by_key(|row| ids.iter().position(|id| *id == row.id));
    for row in ordered
        .into_iter()
        .filter(|row| row.knowledge_id == Some(proposal.knowledge_id) && row.proposal_id.is_none())
    {
        let name = numbered_file_name(&names, file_display_name(&row))?;
        names.insert(name.clone());
        let mut row = row.into_active_model();
        row.proposal_id = Set(Some(proposal.id));
        row.proposal_name = Set(Some(name.clone()));
        row.file_name = Set(Some(name));
        files.update(row).await?;
    }
    Ok(())
}

pub(super) struct RemovedEntryFiles {
    removed: Vec<(Option<ErasureRecord>, Refs)>,
}

impl RemovedEntryFiles {
    pub(super) fn record(self, write: &mut Write<'_>, tenant_id: &str) {
        for (erasure, refs) in self.removed {
            write.mark_mutated();
            if let Some(record) = erasure {
                write.record_erasure(record);
            }
            write.record(WriteOperation::RemoveFile, tenant_id, vec![refs]);
        }
    }
}

pub(super) async fn publish_entry_files(
    write: &mut Write<'_>,
    entry: &entry::Model,
    ids: &[Uuid],
) -> Result<bool, AgentFileError> {
    let published = publish_entry_files_in(write.transaction(), entry, ids).await?;
    if published {
        // The approval can still refuse; a refusal recorded on a key commits unmarked writes.
        write.mark_mutated();
    }
    Ok(published)
}

pub(super) async fn publish_entry_files_in(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
    ids: &[Uuid],
) -> Result<bool, AgentFileError> {
    if ids.is_empty() {
        return Ok(false);
    }
    let mut rows = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .knowledge_files(entry.tenant_id, &[entry.id])
        .await?;
    let mut names: HashSet<_> = rows
        .iter()
        .filter_map(|row| row.knowledge_reserved_name.clone())
        .collect();
    let versions = FileVisibility::load(tx, &rows).await?;
    let mut published = false;
    rows.sort_by_key(|row| ids.iter().position(|id| *id == row.id));
    for row in rows.into_iter().filter(|row| {
        ids.contains(&row.id) && row.knowledge_name.is_none() && versions.visible(row)
    }) {
        let name = match &row.knowledge_reserved_name {
            Some(name) => name.clone(),
            None => numbered_file_name(&names, file_display_name(&row))?,
        };
        names.insert(name.clone());
        let mut model = row.into_active_model();
        model.knowledge_reserved_name = Set(Some(name.clone()));
        model.knowledge_name = Set(Some(name.clone()));
        model.file_name = Set(Some(name));
        AgentFileRepository::builder()
            .connection(tx)
            .build()
            .update(model)
            .await?;
        published = true;
    }
    Ok(published)
}

pub(super) async fn remove_entry_files(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: &entry::Model,
    ids: &[Uuid],
) -> Result<(), AgentFileError> {
    remove_entry_files_in(write.transaction(), write, caller, entry, ids)
        .await?
        .record(write, &caller.tenant_id);
    Ok(())
}

pub(super) async fn remove_entry_files_in(
    tx: &DatabaseTransaction,
    write: &Write<'_>,
    caller: &Caller,
    entry: &entry::Model,
    ids: &[Uuid],
) -> Result<RemovedEntryFiles, AgentFileError> {
    if ids.is_empty() {
        return Ok(RemovedEntryFiles {
            removed: Vec::new(),
        });
    }
    let person = require_stored_id(caller.person_id())?;
    let (rows, versions) = lock_attachments_for_removal(
        tx,
        entry.tenant_id,
        ids,
        Condition::all()
            .add(FileColumn::KnowledgeId.eq(entry.id))
            .add(FileColumn::KnowledgeName.is_not_null()),
    )
    .await?;
    let mut removed = Vec::new();
    for file in rows {
        let Some(version) = versions
            .version(file.id)
            .filter(|_| versions.visible(&file))
        else {
            continue;
        };
        let (_, _, record) = erase_person_file_version_in(tx, write, version, person).await?;
        let mut refs = agent_file_refs(&file);
        refs.version = version.version_number;
        removed.push((record, refs));
    }
    Ok(RemovedEntryFiles { removed })
}

pub(super) async fn end_proposal_files(
    write: &mut Write<'_>,
    proposals: &[proposal::Model],
    actor: Option<Uuid>,
) -> Result<(), AgentFileError> {
    let mut by_tenant = BTreeMap::<_, HashMap<_, _>>::new();
    for proposal in proposals {
        let ids = file_ids(proposal.attached_file_ids.as_ref())?;
        for id in ids {
            by_tenant
                .entry(proposal.tenant_id)
                .or_default()
                .insert((proposal.id, id), actor.unwrap_or(proposal.requested_by));
        }
    }
    for (tenant, removers) in by_tenant {
        end_tenant_proposal_files(write, tenant, &removers).await?;
    }
    Ok(())
}

pub(super) async fn end_replayed_proposal_files(
    tx: &DatabaseTransaction,
    entitlements: &dyn Entitlements,
    proposals: &[proposal::Model],
    removal: (Uuid, DateTime<FixedOffset>),
) -> anyhow::Result<()> {
    let mut by_tenant = BTreeMap::<_, HashSet<_>>::new();
    for proposal in proposals {
        for id in file_ids(proposal.attached_file_ids.as_ref())? {
            by_tenant
                .entry(proposal.tenant_id)
                .or_default()
                .insert((proposal.id, id));
        }
    }
    let mut erasures = Vec::new();
    for (tenant, attachments) in by_tenant {
        let ids = attachments.iter().map(|&(_, id)| id).collect::<Vec<_>>();
        let pending = Condition::all()
            .add(FileColumn::ProposalId.is_not_null())
            .add(FileColumn::KnowledgeName.is_null());
        let (rows, versions) = lock_attachments_for_removal(tx, tenant, &ids, pending).await?;
        let mut removed = Vec::new();
        for file in rows.iter().filter(|file| versions.visible(file)) {
            if !file
                .proposal_id
                .is_some_and(|id| attachments.contains(&(id, file.id)))
            {
                continue;
            }
            let version = versions.version(file.id).ok_or(AgentFileError::NotFound)?;
            removed.push(version.clone());
            erasures.push(Erasure {
                scope: Scope {
                    kind: ScopeKind::Version,
                    id: version.id,
                },
                covers_record: None,
                tenant_id: Some(version.tenant_id),
                space_id: Some(version.space_id),
                cause: ErasureCause::Removal,
                class: PurgeClass::Hour,
            });
        }
        replay_file_version_removals(tx, entitlements, tenant, removed, removal).await?;
    }
    if !erasures.is_empty() {
        lorebay_storage::record_replay_erasures(erasures)?;
    }
    Ok(())
}

async fn end_tenant_proposal_files(
    write: &mut Write<'_>,
    tenant: Uuid,
    removers: &HashMap<(Uuid, Uuid), Uuid>,
) -> Result<(), AgentFileError> {
    let ids = removers.keys().map(|&(_, id)| id).collect::<Vec<_>>();
    let pending = Condition::all()
        .add(FileColumn::ProposalId.is_not_null())
        .add(FileColumn::KnowledgeName.is_null());
    let (rows, versions) =
        lock_attachments_for_removal(write.transaction(), tenant, &ids, pending).await?;
    for file in rows.iter().filter(|file| versions.visible(file)) {
        let Some(actor) = file.proposal_id.and_then(|id| removers.get(&(id, file.id))) else {
            continue;
        };
        let version = versions.version(file.id).ok_or(AgentFileError::NotFound)?;
        erase_knowledge_file_version(write, version, *actor).await?;
    }
    Ok(())
}

async fn lock_attachments_for_removal(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    ids: &[Uuid],
    selection: Condition,
) -> Result<(Vec<file::Model>, FileVisibility), DbErr> {
    // Rendition workers claim the file before the version. Keep both locks through cleanup
    // so the locations we read include any rendition committed by a worker already finishing.
    let rows = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .lock_in_tenant(tenant, ids, selection)
        .await?;
    let versions = FileVisibility::load_locked(tx, &rows).await?;
    Ok((rows, versions))
}

async fn erase_knowledge_file_version(
    write: &mut Write<'_>,
    version: &stored::Model,
    actor: Uuid,
) -> Result<(), AgentFileError> {
    write.mark_mutated();
    let (_, _, record) = erase_person_file_version(write, version, actor).await?;
    if let Some(record) = record {
        write.record_erasure(record);
    }
    Ok(())
}

pub(super) async fn unpublish_proposal_files(
    write: &mut Write<'_>,
    proposal: &proposal::Model,
) -> Result<(), DbErr> {
    let ids = file_ids(proposal.attached_file_ids.as_ref())?;
    for row in AgentFileRepository::builder()
        .connection(write.transaction())
        .build()
        .in_tenant(proposal.tenant_id, &ids)
        .await?
        .into_iter()
        .filter(|file| file.proposal_id == Some(proposal.id) && file.knowledge_name.is_some())
    {
        write.mark_mutated();
        let tx = write.transaction();
        PinRepository(tx)
            .delete_matching(
                (row.tenant_id, row.space_id),
                Expr::col(PinColumn::TargetId)
                    .eq(row.id)
                    .and(Expr::col(PinColumn::TargetKind).eq("file")),
            )
            .await?;
        let mut model = row.into_active_model();
        model.knowledge_name = Set(None);
        model.file_name = Set(model.proposal_name.as_ref().clone());
        AgentFileRepository::builder()
            .connection(tx)
            .build()
            .update(model)
            .await?;
    }
    Ok(())
}

// An unpublished file name is the proposer's words; text erasure leaves only the key.
pub(super) async fn scrub_proposal_file_names(
    tx: &DatabaseTransaction,
    proposal: &proposal::Model,
) -> Result<(), DbErr> {
    let ids = file_ids(proposal.attached_file_ids.as_ref())?;
    let files = AgentFileRepository::builder().connection(tx).build();
    for row in files
        .in_tenant(proposal.tenant_id, &ids)
        .await?
        .into_iter()
        .filter(|file| file.proposal_id == Some(proposal.id) && file.knowledge_name.is_none())
    {
        let key = format_key(KeyKind::File, row.number);
        let mut model = row.into_active_model();
        model.proposal_name = Set(Some(key.clone()));
        model.file_name = Set(Some(key));
        model.knowledge_reserved_name = Set(None);
        files.update(model).await?;
    }
    Ok(())
}

pub(super) async fn resolve_removed_files(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
    keep: &[Uuid],
) -> Result<Vec<Uuid>, KnowledgeError> {
    let current = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .live_knowledge_file_ids(entry.tenant_id, entry.id)
        .await?;
    let kept = keep.iter().copied().collect::<HashSet<_>>();
    if kept.len() != keep.len() || !kept.iter().all(|id| current.contains(id)) {
        return Err(KnowledgeInputError::InvalidFiles.into());
    }
    Ok(current
        .into_iter()
        .filter(|id| !kept.contains(id))
        .collect())
}

pub(super) async fn resolve_kept_files(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
    changes: &mut crate::KnowledgeChanges,
) -> Result<(), KnowledgeError> {
    if let Some(keep) = changes.files.keep.take() {
        changes.files.remove = resolve_removed_files(tx, entry, &keep).await?;
        if !changes.files.changes_files()
            && changes.path.is_none()
            && changes.display_name == DisplayNameChange::Keep
            && changes.summary.is_none()
            && changes.content.is_none()
            && changes.rule.is_none()
        {
            return Err(KnowledgeInputError::NoChanges.into());
        }
    }
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ReviewFile {
    pub(super) file: KnowledgeProposalEntryFile,
    pub(super) live: bool,
}

pub(super) type ReviewFiles = HashMap<Uuid, ReviewFile>;

pub(super) async fn review_files<'a>(
    (tx, settings, caller): (&DatabaseTransaction, &LibrarySettings, Option<&Caller>),
    tenant: Uuid,
    proposals: impl Iterator<Item = &'a proposal::Model>,
    versions: &[version::Model],
) -> Result<ReviewFiles, DbErr> {
    let mut ids = Vec::new();
    let mut pending = HashSet::new();
    for proposal in proposals {
        if proposal.status == "pending" {
            pending.insert(proposal.id);
        }
        ids.extend(file_ids(proposal.attached_file_ids.as_ref())?);
        ids.extend(file_ids(proposal.removed_file_ids.as_ref())?);
    }
    for version in versions {
        ids.extend(file_ids(version.file_ids.as_ref())?);
    }
    let files = AgentFileRepository::builder().connection(tx).build();
    let rows = files.in_tenant(tenant, &ids).await?;
    let access = review_file_access(tx, caller, &rows).await?;
    let rows = files.in_tenant_with(tenant, &ids, access).await?;
    let visibility = FileVisibility::load(tx, &rows).await?;
    Ok(rows
        .iter()
        .map(|row| {
            let mut file = proposal_file(settings, row);
            let current = row.knowledge_name.is_some()
                || row.proposal_id.is_some_and(|id| pending.contains(&id));
            let live = current && visibility.visible(row);
            if !live {
                file.short_link = None;
            }
            (row.id, ReviewFile { file, live })
        })
        .collect())
}

/// Reads hide a removed entry's files, but a restore keeps them: its review names them unlinked.
pub(super) async fn kept_files(
    tx: &DatabaseTransaction,
    settings: &LibrarySettings,
    tenant: Uuid,
    ids: &[Uuid],
) -> Result<ReviewFiles, DbErr> {
    let files = AgentFileRepository::builder().connection(tx).build();
    let rows = files.in_tenant(tenant, ids).await?;
    let visibility = FileVisibility::load(tx, &rows).await?;
    Ok(rows
        .iter()
        .filter(|row| row.knowledge_name.is_some() && visibility.visible(row))
        .map(|row| {
            let mut file = proposal_file(settings, row);
            file.short_link = None;
            (row.id, ReviewFile { file, live: true })
        })
        .collect())
}

async fn review_file_access(
    tx: &DatabaseTransaction,
    caller: Option<&Caller>,
    files: &[file::Model],
) -> Result<Condition, DbErr> {
    let Some(caller) = caller.filter(|caller| !caller.is_agent()) else {
        return Ok(published_attachment_condition());
    };
    let spaces = files
        .iter()
        .map(|file| file.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let roles = super::space_access::readable_space_roles(tx, caller, &spaces)
        .await
        .map_err(|error| DbErr::Custom(error.to_string()))?;
    let leads = roles
        .iter()
        .filter_map(|(space, role)| {
            matches!(role, SpaceRole::Owner | SpaceRole::Admin).then_some(*space)
        })
        .collect::<Vec<_>>();
    let contributors = roles
        .iter()
        .filter_map(|(space, role)| (*role == SpaceRole::Contributor).then_some(*space))
        .collect::<Vec<_>>();
    Ok(review_attachment_condition(
        require_stored_id(caller.person_id())?,
        (&leads, &contributors),
    ))
}
