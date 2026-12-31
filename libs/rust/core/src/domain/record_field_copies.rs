use anyhow::{Context, Result};
use sea_orm::sea_query::Expr;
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
    space_person_request as request, space_search_name as name, space_task as task,
    space_task_result as result,
};
use crate::repository::NameKind;

pub(super) async fn copy_rows(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    rows: &FieldRows,
) -> Result<Vec<FieldRows>> {
    let mut copies = Vec::new();
    if record.kind == "checkpoint" && matches!(rows.column, FieldColumn::Headline) {
        let checkpoint = checkpoint::Entity::find_by_id(record.db_id)
            .one(tx)
            .await?
            .context("checkpoint not found")?;
        let task = task::Entity::find_by_id(record.outermost_id)
            .one(tx)
            .await?
            .context("task not found")?;
        if task.latest_checkpoint_at == Some(checkpoint.created_at) {
            copies.push(FieldRows {
                table: FieldTable::Task,
                column: FieldColumn::LatestCheckpointHeadline,
                ids: vec![task.id],
            });
        }
    }
    if record.kind == "result" && matches!(rows.column, FieldColumn::Headline) {
        let result = result::Entity::find_by_id(record.db_id)
            .one(tx)
            .await?
            .context("result not found")?;
        let ids = task::Entity::find()
            .select_only()
            .column(task::Column::Id)
            .filter(task::Column::Id.eq(record.outermost_id))
            .filter(task::Column::ResultVersion.lte(result.version))
            .into_tuple()
            .all(tx)
            .await?;
        if !ids.is_empty() {
            copies.push(FieldRows {
                table: FieldTable::Task,
                column: FieldColumn::ResultHeadline,
                ids,
            });
        }
        let ids = request::Entity::find()
            .select_only()
            .column(request::Column::Id)
            .filter(request::Column::TenantId.eq(record.tenant_id))
            .filter(request::Column::FromTaskId.eq(record.outermost_id))
            .filter(request::Column::Kind.eq("result"))
            .filter(request::Column::TargetVersion.lte(result.version))
            .into_tuple()
            .all(tx)
            .await?;
        if !ids.is_empty() {
            copies.push(FieldRows {
                table: FieldTable::Request,
                column: FieldColumn::Prompt,
                ids,
            });
        }
    }
    Ok(copies)
}

pub(super) async fn rewrite_names(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    task: Uuid,
    text: &str,
) -> Result<()> {
    name::Entity::update_many()
        .col_expr(name::Column::Name, Expr::value(text))
        .filter(name::Column::TenantId.eq(tenant))
        .filter(name::Column::Kind.eq(NameKind::Task.as_str()))
        .filter(name::Column::ObjectId.eq(task))
        .exec(tx)
        .await?;
    let events = scope::Entity::find()
        .select_only()
        .column(scope::Column::EventId)
        .filter(scope::Column::ScopeKind.eq("record"))
        .filter(scope::Column::ScopeId.eq(task))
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
        if let Some(value) = names.get_mut(task.to_string()) {
            *value = json!(text);
            let mut active = row.into_active_model();
            active.names = Set(names);
            active.update(tx).await?;
        }
    }
    Ok(())
}
