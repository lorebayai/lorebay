use std::collections::BTreeMap;
use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, KeyRange, PurgeClass, PurgeFunction, PurgeRequest,
    PurgeStep, Scope, ScopeKind, StorageError, erase, unjournaled_entries_for_tenant,
};
use sea_orm::sea_query::{Expr, LockType};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::operator_record::OperatorRecord;
use super::person_request_list::effective_requests;
use super::record_field_catalogue::{
    FieldRows, FieldTable, RowKey, SelectedField, apply_rows, logical_field_rows, select_field,
};
use super::record_field_copies::{derived_copies, rewrite_names};
use super::record_field_goal_copies::{apply_goal_family_copies, collect_goal_extra_rows};
use super::request_decide::live_database_now;
use super::stored::{stored_time, wire_time};
use crate::entity::{
    space_checkpoint as checkpoint, space_goal, space_person_request as request, space_task,
    space_task_result as result,
};
use crate::messages;
use crate::operation::object_refs;
use crate::repository::{
    GoalRepository, MemberRepository, PersonRequestRepository, SpaceRepository, TaskRepository,
};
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

/// Replaces a field and all its stored copies under its outermost lock, bypassing space holds and archive.
pub async fn erase_record_field(
    write: &mut Write<'_>,
    record: &OperatorRecord,
    field: &str,
    (act, erased_at): (Uuid, i64),
) -> Result<ErasedRecordField> {
    write.begin_server_operation_as(WriteOperation::EraseRecordField)?;
    let tx = write.transaction();
    let outermost = lock_record(tx, record).await?;
    if let Some(space_id) = record.space_id {
        write.mark_space_open(space_id)?;
    }
    let SelectedField {
        rows,
        writer_person,
        writer_agent,
    } = select_field(tx, record, field).await?;
    let source_draft = match &outermost {
        OutermostRow::Task(task) => snapshot_source_draft(tx, record, task).await?,
        _ => None,
    };
    let mut part_rows = vec![rows];
    part_rows.extend(collect_goal_extra_rows(tx, record, field).await?);
    let part = RecordFieldPart {
        tenant: record.tenant_id,
        space: record.space_id,
        kind: record.kind.clone(),
        id: record.db_id,
        outermost: record.outermost_id,
        field: field.into(),
        rows: part_rows,
        source_draft,
        erased_at_millis: erased_at,
        act,
    };
    maybe_arm_question_removal_notice(tx, record, &outermost, field).await?;
    apply_field_erasure(tx, &part).await?;
    let mut people: Vec<Uuid> = if let Some(space_id) = record.space_id {
        MemberRepository::builder()
            .connection(tx)
            .build()
            .active_in_space(&record.tenant_id.to_string(), &space_id.to_string())
            .await?
            .into_iter()
            .filter(|member| member.role == "owner")
            .map(|member| member.account_id)
            .collect()
    } else {
        Vec::new()
    };
    if writer_agent.is_none() {
        people.extend(writer_person);
    }
    record_tombstone(write, &part).await?;
    record_erased_event(write, &outermost, act, field);
    Ok(ErasedRecordField {
        people,
        writer_agent,
    })
}

enum OutermostRow {
    Goal(space_goal::Model),
    Request(request::Model),
    Task(space_task::Model),
}

fn record_erased_event(write: &mut Write<'_>, outermost: &OutermostRow, act: Uuid, field: &str) {
    let mut metadata = BTreeMap::from([
        ("operator_act".into(), json!(act)),
        ("field".into(), json!(field)),
    ]);
    let (tenant_id, mut reference) = match outermost {
        OutermostRow::Task(task) => {
            metadata.insert(
                TARGET_PUBLIC_ID.into(),
                json!(crate::encode_task_id(task.random_id)),
            );
            let mut refs = object_refs("task", task.id, Some(task.space_id));
            if let Some(record) = refs.record.as_mut() {
                record.key = Some(format_key(KeyKind::Task, task.number));
                record.token = Some(task.link_token.clone());
            }
            (task.tenant_id, refs)
        }
        OutermostRow::Goal(goal) => {
            let mut refs = object_refs("goal", goal.id, Some(goal.space_id));
            if let Some(record) = refs.record.as_mut() {
                record.key = Some(format_key(KeyKind::Goal, goal.number));
                record.token = Some(goal.link_token.clone());
            }
            (goal.tenant_id, refs)
        }
        OutermostRow::Request(req) => {
            let mut refs = object_refs("request", req.id, req.space_id);
            if let Some(record) = refs.record.as_mut() {
                record.key = req.number.map(|n| format_key(KeyKind::Request, n));
                record.token = Some(req.link_token.clone());
            }
            (req.tenant_id, refs)
        }
    };
    let _ = &mut reference;
    write.record_kind_metadata(
        WriteOperation::EraseRecordField,
        RECORD_FIELD_ERASED,
        &tenant_id.to_string(),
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
    space: Option<Uuid>,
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

async fn lock_record(tx: &DatabaseTransaction, record: &OperatorRecord) -> Result<OutermostRow> {
    lock_tenant_for_write(tx, &record.tenant_id.to_string()).await?;
    if let Some(space_id) = record.space_id {
        SpaceRepository::builder()
            .connection(tx)
            .build()
            .lock_by_id(&space_id.to_string())
            .await?
            .context("record not found")?;
        SpaceRepository::builder()
            .connection(tx)
            .build()
            .live_by_id(&space_id.to_string())
            .await?
            .context("record not found")?;
    }
    lock_outermost(tx, record).await
}

async fn lock_outermost(tx: &DatabaseTransaction, record: &OperatorRecord) -> Result<OutermostRow> {
    match record.outermost_kind.as_str() {
        "task" => {
            let task = TaskRepository::builder()
                .connection(tx)
                .build()
                .lock_by_id_with(&record.outermost_id.to_string(), LockType::NoKeyUpdate)
                .await?
                .context("record not found")?;
            ensure!(
                task.tenant_id == record.tenant_id && Some(task.space_id) == record.space_id,
                "record not found"
            );
            Ok(OutermostRow::Task(task))
        }
        "goal" => {
            let goal = GoalRepository::builder()
                .connection(tx)
                .build()
                .lock_by_ids(&[record.outermost_id])
                .await?
                .into_iter()
                .next()
                .context("record not found")?;
            ensure!(
                goal.tenant_id == record.tenant_id && Some(goal.space_id) == record.space_id,
                "record not found"
            );
            Ok(OutermostRow::Goal(goal))
        }
        _ => {
            let req = PersonRequestRepository::builder()
                .connection(tx)
                .build()
                .locked_ids(&[record.outermost_id])
                .await?
                .into_iter()
                .next()
                .context("record not found")?;
            ensure!(
                req.tenant_id == record.tenant_id && req.space_id == record.space_id,
                "record not found"
            );
            Ok(OutermostRow::Request(req))
        }
    }
}

async fn record_tombstone(write: &mut Write<'_>, part: &RecordFieldPart) -> Result<()> {
    let journal = write.personal_context_erasure()?;
    let erasure = Erasure::builder()
        .scope(Scope {
            kind: ScopeKind::Record,
            id: part.act,
        })
        .tenant_id(Some(part.tenant))
        .space_id(part.space)
        .covers_record(Some(part.outermost))
        .cause(ErasureCause::Removal)
        .class(PurgeClass::Hour)
        .build();
    let parts = ErasureParts::from([(PART.into(), serde_json::to_value(part)?)]);
    let erasure = erase(write.transaction(), journal.registry(), &[erasure], &parts).await?;
    write.record_erasure(erasure);
    Ok(())
}

fn outermost_kind_for(kind: &str) -> &'static str {
    match kind {
        "task" | "checkpoint" | "result" => "task",
        "goal" | "plan" | "round" | "update" => "goal",
        _ => "request",
    }
}

fn is_question_words_field(field: &str) -> bool {
    if field == "prompt" {
        return true;
    }
    let mut parts = field.split('.');
    matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some("options"), Some(_), Some("label"), None)
    )
}

async fn maybe_arm_question_removal_notice(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    outermost: &OutermostRow,
    field: &str,
) -> Result<()> {
    let OutermostRow::Request(req) = outermost else {
        return Ok(());
    };
    if record.kind != "request"
        || req.kind != "question"
        || req.words_removed
        || req.requester_agent_id.is_none()
        || !is_question_words_field(field)
    {
        return Ok(());
    }
    let now = live_database_now(tx).await?;
    let is_open = effective_requests(tx, from_ref(req), now)
        .await?
        .first()
        .is_some_and(|effective| effective.status == "pending");
    if !is_open {
        return Ok(());
    }
    request::Entity::update_many()
        .col_expr(
            request::Column::WordsRemovedNoticePending,
            Expr::value(true),
        )
        .filter(request::Column::TenantId.eq(req.tenant_id))
        .filter(request::Column::Id.eq(req.id))
        .exec(tx)
        .await?;
    Ok(())
}

async fn apply_field_erasure(tx: &DatabaseTransaction, part: &RecordFieldPart) -> Result<()> {
    let Some(outer_kind) = replay_target_live(tx, part).await? else {
        return Ok(());
    };
    let date = DateTime::<Utc>::from_timestamp_millis(part.erased_at_millis)
        .context("invalid erasure date")?;
    let text = message!(
        messages,
        "record-field-erased",
        date = MessageValue::Text(date.format("%b %-d").to_string())
    )
    .english();
    // Lock referenced requests before mutating proposal versions or request rows (`goal -> request -> proposal_version`).
    lock_part_requests(tx, &part.rows).await?;
    if part.kind == "request" && is_question_words_field(&part.field) {
        request::Entity::update_many()
            .col_expr(request::Column::WordsRemoved, Expr::value(true))
            .filter(request::Column::TenantId.eq(part.tenant))
            .filter(request::Column::Id.eq(part.id))
            .filter(request::Column::Kind.eq("question"))
            .exec(tx)
            .await?;
    }
    for rows in &part.rows {
        apply_rows(tx, part.tenant, rows, &text).await?;
    }
    let record = OperatorRecord {
        kind: part.kind.clone(),
        db_id: part.id,
        public_id: String::new(),
        tenant_id: part.tenant,
        space_id: part.space,
        outermost_kind: outer_kind.into(),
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
    let copies = derived_copies(tx, &record, &part.field, &copy_rows).await?;
    lock_part_requests(tx, &copies).await?;
    for copy in &copies {
        apply_rows(tx, part.tenant, copy, &text).await?;
    }
    if part.kind == "task" && part.field == "title" {
        rewrite_names(tx, part.tenant, part.outermost, &text).await?;
    }
    apply_goal_family_copies(tx, &record, &part.field, &part.rows, &text).await?;
    Ok(())
}

async fn lock_part_requests(tx: &DatabaseTransaction, rows: &[FieldRows]) -> Result<()> {
    let mut req_ids = Vec::new();
    for field_rows in rows {
        match field_rows.table {
            FieldTable::Request => req_ids.extend(field_rows.ids.iter().copied()),
            FieldTable::GoalProposalVersion => {
                for key in &field_rows.keys {
                    if let RowKey::ProposalVersion { request_id, .. } = key {
                        req_ids.push(*request_id);
                    }
                }
            }
            _ => {}
        }
    }
    req_ids.sort_unstable();
    req_ids.dedup();
    if !req_ids.is_empty() {
        PersonRequestRepository::builder()
            .connection(tx)
            .build()
            .locked_ids(&req_ids)
            .await?;
    }
    Ok(())
}

async fn replay_target_live(
    tx: &DatabaseTransaction,
    part: &RecordFieldPart,
) -> Result<Option<&'static str>> {
    match require_live_tenant(tx, &part.tenant.to_string()).await {
        Ok(()) => {}
        Err(TenantError::NotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    if let Some(space_id) = part.space
        && SpaceRepository::builder()
            .connection(tx)
            .build()
            .live_by_id(&space_id.to_string())
            .await?
            .is_none()
    {
        return Ok(None);
    }
    let outer_kind = outermost_kind_for(&part.kind);
    let exists = match outer_kind {
        "task" => space_task::Entity::find_by_id(part.outermost)
            .one(tx)
            .await?
            .is_some(),
        "goal" => space_goal::Entity::find_by_id(part.outermost)
            .one(tx)
            .await?
            .is_some(),
        _ => request::Entity::find_by_id(part.outermost)
            .one(tx)
            .await?
            .is_some(),
    };
    Ok(exists.then_some(outer_kind))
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
        let rows = FieldRows::builder()
            .table(FieldTable::Result)
            .column(first.column)
            .ids(vec![draft.id])
            .build();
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
