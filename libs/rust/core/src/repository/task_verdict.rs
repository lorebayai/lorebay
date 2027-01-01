use std::collections::{BTreeSet, HashMap};

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, Query, SimpleExpr};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_task_verdict::{ActiveModel, Column, Entity, Model};
use crate::entity::{space_request_relay, space_task_result};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskVerdictRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TaskVerdictRepository<'_, C> {
    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<_> = ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut rows = Vec::new();
        for chunk in ids.chunks(500) {
            rows.extend(
                Entity::find()
                    .filter(Column::Id.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn for_results(&self, result_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if result_ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<_> = result_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut rows = Vec::new();
        for chunk in ids.chunks(500) {
            rows.extend(
                Entity::find()
                    .filter(Column::TaskResultId.is_in(chunk.iter().copied()))
                    .order_by_asc(Column::TaskResultId)
                    .order_by_asc(Column::Sequence)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn latest_for_result(&self, result_id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskResultId.eq(result_id))
            .filter(standing_verdict())
            .order_by_desc(Column::Sequence)
            .one(self.connection)
            .await
    }

    pub async fn latest_for_results(
        &self,
        result_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, Model>, DbErr> {
        if result_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let ids: Vec<_> = result_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut latest = HashMap::new();
        for chunk in ids.chunks(500) {
            let rows = Entity::find()
                .filter(Column::TaskResultId.is_in(chunk.iter().copied()))
                .filter(standing_verdict())
                .order_by_asc(Column::TaskResultId)
                .order_by_desc(Column::Sequence)
                .all(self.connection)
                .await?;
            for row in rows {
                latest.entry(row.task_result_id).or_insert(row);
            }
        }
        Ok(latest)
    }

    pub async fn standing_for_tasks(
        &self,
        tenant_id: Uuid,
        task_ids: &[Uuid],
    ) -> Result<Vec<(Uuid, Uuid, Uuid, String, DateTimeWithTimeZone, bool)>, DbErr> {
        let ids = super::unique_uuids(task_ids);
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut rows = Vec::new();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .select_only()
                    .column(space_task_result::Column::TaskId)
                    .column(Column::TaskResultId)
                    .column(Column::Id)
                    .column(Column::Verdict)
                    .column(Column::CreatedAt)
                    .column(Column::OwnParty)
                    .inner_join(space_task_result::Entity)
                    .filter(space_task_result::Column::TenantId.eq(tenant_id))
                    .filter(Column::TenantId.eq(tenant_id))
                    .filter(space_task_result::Column::TaskId.is_in(chunk.iter().copied()))
                    .filter(space_task_result::Column::CheckpointId.is_null())
                    .filter(standing_verdict())
                    .order_by_asc(space_task_result::Column::TaskId)
                    .order_by_asc(space_task_result::Column::Version)
                    .order_by_desc(Column::Sequence)
                    .into_tuple::<(Uuid, Uuid, Uuid, String, DateTimeWithTimeZone, bool)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    /// Lists the tasks with a result declined as a duplicate of `task_id`.
    pub async fn tasks_declined_as(&self, task_id: Uuid) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(space_task_result::Column::TaskId)
            .distinct()
            .inner_join(space_task_result::Entity)
            .filter(Column::DeclineOfTaskId.eq(task_id))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn clear_decline_of(
        &self,
        task_id: Uuid,
        updated_at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::DeclineOfTaskId, Expr::value(Option::<Uuid>::None))
            .col_expr(Column::UpdatedAt, Expr::value(updated_at))
            .filter(Column::DeclineOfTaskId.eq(task_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_for_results(&self, result_ids: &[Uuid]) -> Result<(), DbErr> {
        let ids: Vec<_> = result_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        for chunk in ids.chunks(500) {
            Entity::delete_many()
                .filter(Column::TaskResultId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }
}

fn standing_verdict() -> SimpleExpr {
    Expr::not_exists(
        Query::select()
            .column(space_request_relay::Column::Id)
            .from(space_request_relay::Entity)
            .and_where(
                Expr::col((space_request_relay::Entity, space_request_relay::Column::Id))
                    .eq(Expr::col((Entity, Column::Id))),
            )
            .and_where(
                Expr::col((
                    space_request_relay::Entity,
                    space_request_relay::Column::VoidedAt,
                ))
                .is_not_null(),
            )
            .to_owned(),
    )
}
