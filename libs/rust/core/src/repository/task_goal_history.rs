use std::collections::HashMap;

use sea_orm::entity::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, OnConflict, Query};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, unique_uuids};
use crate::entity::space_task_goal_history::{ActiveModel, Column, Entity};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskGoalHistoryRepository<'a, C> {
    pub connection: &'a C,
    pub tenant_id: Uuid,
}

impl<C: ConnectionTrait> TaskGoalHistoryRepository<'_, C> {
    pub async fn latest_changed_at(
        &self,
        tasks: &[Uuid],
    ) -> Result<HashMap<Uuid, DateTimeWithTimeZone>, DbErr> {
        if tasks.is_empty() {
            return Ok(HashMap::new());
        }
        let unique = unique_uuids(tasks);
        let mut latest = HashMap::new();
        for chunk in unique.chunks(RESULT_BATCH) {
            let rows: Vec<(Uuid, DateTimeWithTimeZone)> = Entity::find()
                .filter(Column::TenantId.eq(self.tenant_id))
                .filter(Column::TaskId.is_in(chunk.iter().copied()))
                .select_only()
                .column(Column::TaskId)
                .column_as(Column::ChangedAt.max(), "latest")
                .group_by(Column::TaskId)
                .into_tuple()
                .all(self.connection)
                .await?;
            latest.extend(rows);
        }
        Ok(latest)
    }

    pub async fn upsert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        let mut models = models.into_iter();
        loop {
            let batch: Vec<_> = models.by_ref().take(RESULT_BATCH).collect();
            if batch.is_empty() {
                break;
            }
            Entity::insert_many(batch)
                .on_conflict(
                    OnConflict::columns([Column::TenantId, Column::TaskId, Column::ChangedAt])
                        .update_columns([Column::GoalId, Column::State, Column::UpdatedAt])
                        .to_owned(),
                )
                .exec_without_returning(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn goal_work_counts_at(
        &self,
        goal_id: Uuid,
        at: DateTimeWithTimeZone,
    ) -> Result<Vec<(String, i64)>, DbErr> {
        let later = Alias::new("later");
        let other = |column| Expr::col((later.clone(), column));
        let newer = Query::select()
            .expr(Expr::val(1))
            .from_as(Entity, later.clone())
            .and_where(other(Column::TenantId).equals((Entity, Column::TenantId)))
            .and_where(other(Column::TaskId).equals((Entity, Column::TaskId)))
            .and_where(other(Column::ChangedAt).gt(Expr::col((Entity, Column::ChangedAt))))
            .and_where(other(Column::ChangedAt).lte(at))
            .to_owned();
        Entity::find()
            .filter(Column::TenantId.eq(self.tenant_id))
            .filter(Column::GoalId.eq(goal_id))
            .filter(Column::ChangedAt.lte(at))
            .filter(Expr::exists(newer).not())
            .select_only()
            .column(Column::State)
            .column_as(Column::Id.count(), "total")
            .group_by(Column::State)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn delete_for_task(&self, task: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(self.tenant_id))
            .filter(Column::TaskId.eq(task))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
