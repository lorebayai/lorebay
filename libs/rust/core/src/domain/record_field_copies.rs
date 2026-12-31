use anyhow::Result;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, IntoActiveModel, QueryFilter,
    QuerySelect, QueryTrait, Set,
};
use serde_json::json;
use uuid::Uuid;

use super::operator_record::OperatorRecord;
use super::record_field_catalogue::{FieldColumn, FieldRows, FieldTable};
use crate::entity::{
    moment_fact as fact, moment_fact_scope as scope, space_checkpoint as checkpoint,
    space_person_request as request, space_task as task, space_task_result as result,
};
use crate::repository::SearchNameRepository;

pub(super) async fn derived_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
    rows: &[FieldRows],
) -> Result<Vec<FieldRows>> {
    if record.kind == "checkpoint" && field == "headline" {
        return checkpoint_headline_copies(tx, record).await;
    }
    if record.kind == "result" && field == "headline" {
        return result_headline_copies(tx, record, rows).await;
    }
    Ok(Vec::new())
}

async fn checkpoint_headline_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
) -> Result<Vec<FieldRows>> {
    let Some(checkpoint) = checkpoint::Entity::find_by_id(record.db_id).one(tx).await? else {
        return Ok(Vec::new());
    };
    let Some(task) = task::Entity::find_by_id(record.outermost_id)
        .one(tx)
        .await?
    else {
        return Ok(Vec::new());
    };
    if task.latest_checkpoint_at != Some(checkpoint.created_at) {
        return Ok(Vec::new());
    }
    Ok(vec![
        FieldRows::builder()
            .table(FieldTable::Task)
            .column(FieldColumn::LatestCheckpointHeadline)
            .ids(vec![task.id])
            .build(),
    ])
}

async fn result_headline_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    rows: &[FieldRows],
) -> Result<Vec<FieldRows>> {
    let result_ids: Vec<Uuid> = rows
        .iter()
        .filter(|r| matches!(r.table, FieldTable::Result))
        .flat_map(|r| r.ids.iter().copied())
        .collect();
    if result_ids.is_empty() {
        return Ok(Vec::new());
    }
    let results = result::Entity::find()
        .filter(result::Column::TenantId.eq(record.tenant_id))
        .filter(result::Column::Id.is_in(result_ids))
        .all(tx)
        .await?;
    if results.is_empty() {
        return Ok(Vec::new());
    }
    let max_submitted = results
        .iter()
        .filter(|r| r.version > 0 && r.checkpoint_id.is_none())
        .map(|r| r.version)
        .max();
    let mut copies = Vec::new();
    if let Some(task_copy) = result_headline_task_copy(tx, record, &results, max_submitted).await? {
        copies.push(task_copy);
    }
    if let Some(max_version) = max_submitted
        && let Some(request_copy) = result_headline_request_copy(tx, record, max_version).await?
    {
        copies.push(request_copy);
    }
    Ok(copies)
}

async fn result_headline_task_copy(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    results: &[result::Model],
    max_submitted: Option<i64>,
) -> Result<Option<FieldRows>> {
    let active_draft_id: Option<Uuid> = result::Entity::find()
        .select_only()
        .column(result::Column::Id)
        .filter(result::Column::TenantId.eq(record.tenant_id))
        .filter(result::Column::TaskId.eq(record.outermost_id))
        .filter(result::Column::Version.eq(0))
        .filter(result::Column::CheckpointId.is_null())
        .into_tuple()
        .one(tx)
        .await?;
    let ids = match (active_draft_id, max_submitted) {
        (Some(draft_id), _) if results.iter().any(|r| r.id == draft_id) => {
            vec![record.outermost_id]
        }
        (Some(_), _) | (None, None) => Vec::new(),
        (None, Some(max_version)) => {
            task::Entity::find()
                .select_only()
                .column(task::Column::Id)
                .filter(task::Column::TenantId.eq(record.tenant_id))
                .filter(task::Column::Id.eq(record.outermost_id))
                .filter(task::Column::ResultVersion.gt(0))
                .filter(task::Column::ResultVersion.lte(max_version))
                .into_tuple()
                .all(tx)
                .await?
        }
    };
    Ok((!ids.is_empty()).then_some(
        FieldRows::builder()
            .table(FieldTable::Task)
            .column(FieldColumn::ResultHeadline)
            .ids(ids)
            .build(),
    ))
}

async fn result_headline_request_copy(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    max_version: i64,
) -> Result<Option<FieldRows>> {
    let ids = request::Entity::find()
        .select_only()
        .column(request::Column::Id)
        .filter(request::Column::TenantId.eq(record.tenant_id))
        .filter(request::Column::FromTaskId.eq(record.outermost_id))
        .filter(request::Column::Kind.eq("result"))
        .filter(request::Column::TargetVersion.lte(max_version))
        .into_tuple()
        .all(tx)
        .await?;
    Ok((!ids.is_empty()).then_some(
        FieldRows::builder()
            .table(FieldTable::Request)
            .column(FieldColumn::Prompt)
            .ids(ids)
            .build(),
    ))
}

pub(super) async fn rewrite_names(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    task: Uuid,
    text: &str,
) -> Result<()> {
    if let Some(task_row) = task::Entity::find_by_id(task)
        .filter(task::Column::TenantId.eq(tenant))
        .one(tx)
        .await?
    {
        SearchNameRepository(tx).rename(&task_row).await?;
    }
    rewrite_record_names(tx, tenant, task, text).await
}

pub(super) async fn rewrite_record_names(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    record_id: Uuid,
    text: &str,
) -> Result<()> {
    let events = scope::Entity::find()
        .select_only()
        .column(scope::Column::EventId)
        .filter(scope::Column::ScopeKind.eq("record"))
        .filter(scope::Column::ScopeId.eq(record_id))
        .into_query();
    // Each event keeps a different map of names; retain all unrelated entries.
    // Seek by PK `event_id` rather than `tenant_id` to avoid a tenant-wide scan.
    for row in fact::Entity::find()
        .filter(fact::Column::EventId.in_subquery(events))
        .all(tx)
        .await?
    {
        if row.tenant_id != Some(tenant) {
            continue;
        }
        let mut names = row.names.clone();
        if let Some(value) = names.get_mut(record_id.to_string()) {
            *value = json!(text);
            let mut active = row.into_active_model();
            active.names = Set(names);
            active.update(tx).await?;
        }
    }
    Ok(())
}
