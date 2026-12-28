use std::collections::{BTreeSet, HashMap};

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::stored_id;
use crate::entity::space_task_result::{ActiveModel, Column, Entity, Model, Relation};
use crate::search_text::folded_text;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResultRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TaskResultRepository<'_, C> {
    pub async fn counts_since_goals(
        &self,
        tenant: Uuid,
        goals: &[(Uuid, DateTimeWithTimeZone)],
    ) -> Result<HashMap<Uuid, u64>, DbErr> {
        use crate::entity::space_task as task;
        use sea_orm::sea_query::ExprTrait;
        use sea_orm::{Condition, JoinType, RelationTrait};
        if goals.is_empty() {
            return Ok(HashMap::new());
        }
        let filter = goals.iter().fold(Condition::any(), |any, (goal, since)| {
            any.add(
                task::Column::GoalId
                    .eq(*goal)
                    .and(Column::CreatedAt.gt(*since)),
            )
        });
        let rows: Vec<(Uuid, i64)> = Entity::find()
            .select_only()
            .column(task::Column::GoalId)
            .column_as(Expr::col((Entity, Column::Id)).count(), "count")
            .join(JoinType::InnerJoin, Relation::SpaceTask.def())
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Version.gte(1))
            .filter(Column::CheckpointId.is_null())
            .filter(filter)
            .group_by(task::Column::GoalId)
            .into_tuple()
            .all(self.connection)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(goal, count)| (goal, u64::try_from(count).unwrap_or(0)))
            .collect())
    }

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

    pub async fn by_task_version(
        &self,
        task_id: Uuid,
        version: i64,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskId.eq(task_id))
            .filter(Column::Version.eq(version))
            .filter(Column::CheckpointId.is_null())
            .one(self.connection)
            .await
    }

    pub async fn for_tasks(&self, task_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let ids = super::unique_uuids(task_ids);
        let mut rows = Vec::new();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TaskId.is_in(chunk.iter().copied()))
                    .filter(Column::CheckpointId.is_null())
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn for_checkpoints(&self, checkpoint_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let ids = super::unique_uuids(checkpoint_ids);
        let mut rows = Vec::new();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::CheckpointId.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn set_no_reviewer_yet(
        &self,
        task_id: Uuid,
        version: i64,
        value: bool,
        updated_at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::NoReviewerYet, Expr::value(value))
            .col_expr(Column::UpdatedAt, Expr::value(updated_at))
            .filter(Column::TaskId.eq(task_id))
            .filter(Column::Version.eq(version))
            .filter(Column::CheckpointId.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn set_review(
        &self,
        id: Uuid,
        review_state: &str,
        review_changed_at: Option<DateTimeWithTimeZone>,
        updated_at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::ReviewState, Expr::value(review_state))
            .col_expr(Column::ReviewChangedAt, Expr::value(review_changed_at))
            .col_expr(Column::UpdatedAt, Expr::value(updated_at))
            .filter(Column::Id.eq(id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn mark_used(
        &self,
        ids: &[Uuid],
        agent_id: Uuid,
        at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        let ids = super::unique_uuids(ids);
        for chunk in ids.chunks(super::RESULT_BATCH) {
            Entity::update_many()
                .col_expr(Column::UsedByAgentId, Expr::value(agent_id))
                .col_expr(Column::UsedAt, Expr::value(at))
                .col_expr(Column::UpdatedAt, Expr::value(at))
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .filter(Column::UsedByAgentId.is_null())
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn latest_for_tasks(&self, task_ids: &[Uuid]) -> Result<HashMap<Uuid, Model>, DbErr> {
        if task_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let ids: Vec<_> = task_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut latest = HashMap::new();
        for chunk in ids.chunks(500) {
            let rows = Entity::find()
                .filter(Column::TaskId.is_in(chunk.iter().copied()))
                .filter(Column::CheckpointId.is_null())
                .order_by_asc(Column::TaskId)
                .order_by_desc(Column::Version)
                .all(self.connection)
                .await?;
            for row in rows {
                latest.entry(row.task_id).or_insert(row);
            }
        }
        Ok(latest)
    }

    pub async fn last_accepted_versions(
        &self,
        task_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, i64>, DbErr> {
        if task_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let ids: Vec<_> = task_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut accepted = HashMap::new();
        for chunk in ids.chunks(500) {
            let rows: Vec<(Uuid, i64)> = Entity::find()
                .select_only()
                .column(Column::TaskId)
                .column(Column::Version)
                .filter(Column::TaskId.is_in(chunk.iter().copied()))
                .filter(Column::ReviewState.eq("accepted"))
                .order_by_asc(Column::TaskId)
                .order_by_desc(Column::Version)
                .into_tuple()
                .all(self.connection)
                .await?;
            for (task_id, version) in rows {
                accepted.entry(task_id).or_insert(version);
            }
        }
        Ok(accepted)
    }

    pub async fn update(&self, mut model: ActiveModel) -> Result<Model, DbErr> {
        if model.headline.is_set() || model.next.is_set() || model.confidence_reason.is_set() {
            let fields = [&model.headline, &model.next, &model.confidence_reason]
                .map(|field| field.try_as_ref().and_then(Option::as_deref));
            model.text_folded = Set(Some(folded_text(fields)));
        }
        model.update(self.connection).await
    }

    pub async fn ids_for_task(&self, task_id: Uuid) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TaskId.eq(task_id))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn delete_for_task(&self, task_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TaskId.eq(task_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn list(
        &self,
        task_id: &str,
        before: Option<i64>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TaskId.eq(stored_id(task_id)))
            .filter(Column::Version.gt(0));
        if let Some(before) = before {
            query = query.filter(Column::Version.lt(before));
        }
        query
            .order_by_desc(Column::Version)
            .limit(limit)
            .all(self.connection)
            .await
    }
}
