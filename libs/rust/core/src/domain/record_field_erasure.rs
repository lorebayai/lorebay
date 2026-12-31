use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, KeyRange, PurgeClass, PurgeFunction, PurgeRequest,
    PurgeStep, Scope, ScopeKind, StorageError, erase, unjournaled_entries_for_tenant,
};
use sea_orm::sea_query::LockType;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::operator_record::OperatorRecord;
use super::record_field_catalogue::{
    FieldRows, FieldTable, SelectedField, apply_rows, logical_field_rows, select_field,
};
use super::record_field_copies::{derived_copies, rewrite_names};
use super::stored::{stored_time, wire_time};
use crate::entity::{space_checkpoint as checkpoint, space_task, space_task_result as result};
use crate::messages;
use crate::operation::object_refs;
use crate::repository::{MemberRepository, SpaceRepository, TaskRepository};
use crate::{
    RECORD_FIELD_ERASED, TARGET_PUBLIC_ID, TenantError, Write, WriteOperation,
    lock_tenant_for_write, require_live_tenant,
};

const PART: &str = "core.record_field_erasure";

/// The field's writer and the space's Owners, used by auth to address private notices.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ErasedRecordField {
    pub people: Vec<Uuid>,
    pub writer_agent: Option<Uuid>,
}

/// Validates a catalogued field for a preview, with no writes or mail requirements.
pub async fn preview_record_field(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<()> {
    select_field(tx, record, field).await?;
    Ok(())
}

/// Act IDs whose erasures of this field still need a journal append.
pub async fn pending_record_field_acts(
    db: &impl ConnectionTrait,
    record: &OperatorRecord,
    field: &str,
) -> Result<Vec<Uuid>> {
    let entries = unjournaled_entries_for_tenant(db, record.tenant_id, ScopeKind::Record).await?;
    let parts: Vec<RecordFieldPart> = entries
        .into_iter()
        .filter_map(|(_, mut parts)| parts.remove(PART))
        .map(serde_json::from_value)
        .collect::<Result<_, _>>()?;
    Ok(parts
        .into_iter()
        .filter(|part| part.id == record.db_id && part.field == field)
        .map(|part| part.act)
        .collect())
}

/// Replaces a field and all its stored copies under its task lock, bypassing space holds and archive.
pub async fn erase_record_field(
    write: &mut Write<'_>,
    record: &OperatorRecord,
    field: &str,
    (act, erased_at): (Uuid, i64),
) -> Result<ErasedRecordField> {
    write.begin_server_operation_as(WriteOperation::EraseRecordField)?;
    let tx = write.transaction();
    let task = lock_record(tx, record).await?;
    write.mark_space_open(record.space_id)?;
    let SelectedField {
        rows,
        writer_person,
        writer_agent,
    } = select_field(tx, record, field).await?;
    let source_draft = snapshot_source_draft(tx, record, &task).await?;
    let part = RecordFieldPart {
        tenant: record.tenant_id,
        space: record.space_id,
        kind: record.kind.clone(),
        id: record.db_id,
        outermost: record.outermost_id,
        field: field.into(),
        rows: vec![rows],
        source_draft,
        erased_at_millis: erased_at,
        act,
    };
    apply_field_erasure(tx, &part).await?;
    let mut people: Vec<Uuid> = MemberRepository::builder()
        .connection(tx)
        .build()
        .active_in_space(&record.tenant_id.to_string(), &record.space_id.to_string())
        .await?
        .into_iter()
        .filter(|member| member.role == "owner")
        .map(|member| member.account_id)
        .collect();
    if writer_agent.is_none() {
        people.extend(writer_person);
    }
    record_tombstone(write, &part).await?;
    record_erased_event(write, &task, act, field);
    Ok(ErasedRecordField {
        people,
        writer_agent,
    })
}

fn record_erased_event(write: &mut Write<'_>, task: &space_task::Model, act: Uuid, field: &str) {
    let metadata = BTreeMap::from([
        ("operator_act".into(), json!(act)),
        ("field".into(), json!(field)),
        (
            TARGET_PUBLIC_ID.into(),
            json!(crate::encode_task_id(task.random_id)),
        ),
    ]);
    let mut reference = object_refs("task", task.id, Some(task.space_id));
    if let Some(record) = reference.record.as_mut() {
        record.key = Some(format_key(KeyKind::Task, task.number));
        record.token = Some(task.link_token.clone());
    }
    write.record_kind_metadata(
        WriteOperation::EraseRecordField,
        RECORD_FIELD_ERASED,
        &task.tenant_id.to_string(),
        (vec![reference], metadata),
    );
}

/// The purge is deliberately a no-op; only journal replay may rewrite a later-restored backup.
pub fn record_field_erasure_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![Arc::new(RecordFieldErasurePurge)]
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SnapshotSourceDraft {
    id: Uuid,
    before_millis: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RecordFieldPart {
    tenant: Uuid,
    space: Uuid,
    kind: String,
    id: Uuid,
    outermost: Uuid,
    field: String,
    rows: Vec<FieldRows>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_draft: Option<SnapshotSourceDraft>,
    erased_at_millis: i64,
    act: Uuid,
}

async fn snapshot_source_draft(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    task: &space_task::Model,
) -> Result<Option<SnapshotSourceDraft>> {
    if record.kind != "result" {
        return Ok(None);
    }
    let target = result::Entity::find_by_id(record.db_id)
        .filter(result::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
        .context("record not found")?;
    let Some(cp_id) = target.checkpoint_id else {
        return Ok(None);
    };
    let cp = checkpoint::Entity::find_by_id(cp_id)
        .filter(checkpoint::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
        .context("checkpoint not found")?;
    let drafts_and_submitted = result::Entity::find()
        .filter(result::Column::TenantId.eq(record.tenant_id))
        .filter(result::Column::TaskId.eq(record.outermost_id))
        .filter(result::Column::CheckpointId.is_null())
        .order_by_asc(result::Column::Version)
        .all(tx)
        .await?;
    let submitted_after = drafts_and_submitted.iter().find(|row| {
        row.version > 0
            && (row.created_at >= cp.created_at
                || (row.version == task.result_version && task.state == "done"))
    });
    let draft_id = submitted_after
        .or_else(|| drafts_and_submitted.iter().find(|row| row.version == 0))
        .map(|row| row.id);
    Ok(draft_id.map(|id| SnapshotSourceDraft {
        id,
        before_millis: wire_time(target.created_at).min(wire_time(cp.created_at)),
    }))
}

async fn lock_record(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
) -> Result<space_task::Model> {
    lock_tenant_for_write(tx, &record.tenant_id.to_string()).await?;
    SpaceRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id(&record.space_id.to_string())
        .await?
        .context("record not found")?;
    SpaceRepository::builder()
        .connection(tx)
        .build()
        .live_by_id(&record.space_id.to_string())
        .await?
        .context("record not found")?;
    let task = TaskRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id_with(&record.outermost_id.to_string(), LockType::NoKeyUpdate)
        .await?
        .context("record not found")?;
    ensure!(
        task.tenant_id == record.tenant_id && task.space_id == record.space_id,
        "record not found"
    );
    Ok(task)
}

async fn record_tombstone(write: &mut Write<'_>, part: &RecordFieldPart) -> Result<()> {
    let journal = write.personal_context_erasure()?;
    let erasure = Erasure::builder()
        .scope(Scope {
            kind: ScopeKind::Record,
            id: part.act,
        })
        .tenant_id(Some(part.tenant))
        .space_id(Some(part.space))
        .covers_record(Some(part.outermost))
        .cause(ErasureCause::Removal)
        .class(PurgeClass::Hour)
        .build();
    let parts = ErasureParts::from([(PART.into(), serde_json::to_value(part)?)]);
    let erasure = erase(write.transaction(), journal.registry(), &[erasure], &parts).await?;
    write.record_erasure(erasure);
    Ok(())
}

async fn apply_field_erasure(tx: &DatabaseTransaction, part: &RecordFieldPart) -> Result<()> {
    match require_live_tenant(tx, &part.tenant.to_string()).await {
        Ok(()) => {}
        Err(TenantError::NotFound) => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    if SpaceRepository::builder()
        .connection(tx)
        .build()
        .live_by_id(&part.space.to_string())
        .await?
        .is_none()
    {
        return Ok(());
    }
    if space_task::Entity::find_by_id(part.outermost)
        .one(tx)
        .await?
        .is_none()
    {
        return Ok(());
    }
    let date = DateTime::<Utc>::from_timestamp_millis(part.erased_at_millis)
        .context("invalid erasure date")?;
    let text = message!(
        messages,
        "record-field-erased",
        date = MessageValue::Text(date.format("%b %-d").to_string())
    )
    .english();
    for rows in &part.rows {
        apply_rows(tx, part.tenant, rows, &text).await?;
    }
    let record = OperatorRecord {
        kind: part.kind.clone(),
        db_id: part.id,
        public_id: String::new(),
        tenant_id: part.tenant,
        space_id: part.space,
        outermost_id: part.outermost,
        key: String::new(),
    };
    if let Some(logical) = logical_field_rows(tx, &record, &part.field).await? {
        apply_rows(tx, part.tenant, &logical, &text).await?;
    }
    let mut copy_rows = part.rows.clone();
    if let Some(extra) = apply_snapshot_source_draft(tx, &record, part, &text).await? {
        copy_rows.push(extra);
    }
    for copy in derived_copies(tx, &record, &part.field, &copy_rows).await? {
        apply_rows(tx, part.tenant, &copy, &text).await?;
    }
    if part.kind == "task" && part.field == "title" {
        rewrite_names(tx, part.tenant, part.outermost, &text).await?;
    }
    Ok(())
}

async fn apply_snapshot_source_draft(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    part: &RecordFieldPart,
    text: &str,
) -> Result<Option<FieldRows>> {
    let Some(source) = part.source_draft.as_ref() else {
        return Ok(None);
    };
    // Only pre-checkpoint backups lack the snapshot row; post-checkpoint backups keep newer live drafts.
    let snapshot_exists = result::Entity::find_by_id(part.id)
        .filter(result::Column::TenantId.eq(part.tenant))
        .one(tx)
        .await?
        .is_some();
    if snapshot_exists {
        return Ok(None);
    }
    let before = stored_time(source.before_millis)?;
    let Some(draft) = result::Entity::find_by_id(source.id)
        .filter(result::Column::TenantId.eq(part.tenant))
        .filter(result::Column::TaskId.eq(part.outermost))
        .filter(result::Column::Version.eq(0))
        .filter(result::Column::CheckpointId.is_null())
        .filter(result::Column::CreatedAt.lt(before))
        .one(tx)
        .await?
    else {
        return Ok(None);
    };
    let Some(first) = part.rows.first() else {
        return Ok(None);
    };
    if matches!(first.table, FieldTable::Result) {
        let rows = FieldRows {
            table: FieldTable::Result,
            column: first.column,
            ids: vec![draft.id],
        };
        apply_rows(tx, part.tenant, &rows, text).await?;
        return Ok(Some(rows));
    }
    let draft_record = OperatorRecord {
        db_id: draft.id,
        ..record.clone()
    };
    if let Some(logical) = logical_field_rows(tx, &draft_record, &part.field).await? {
        apply_rows(tx, part.tenant, &logical, text).await?;
    }
    Ok(None)
}

struct RecordFieldErasurePurge;

impl PurgeFunction for RecordFieldErasurePurge {
    fn name(&self) -> &'static str {
        PART
    }
    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Record
    }
    fn cause(&self) -> ErasureCause {
        ErasureCause::Removal
    }
    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async { Ok(Vec::new()) }.boxed()
    }
    fn purge<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async {
            Ok(PurgeStep {
                done: true,
                last_key: None,
            })
        }
        .boxed()
    }
    fn replay<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async move {
            let part = serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
            apply_field_erasure(tx, &part).await?;
            Ok(())
        }
        .boxed()
    }
}
