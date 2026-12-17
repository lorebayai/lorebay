use std::collections::{BTreeSet, HashMap};

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, IntoColumnRef};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::RESULT_BATCH;
use super::knowledge::keyword_condition;
use crate::domain::stored::stored_id;
use crate::entity::space_task_result::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResultRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TaskResultRepository<'_, C> {
    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_task_version(
        &self,
        task_id: Uuid,
        version: i64,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskId.eq(task_id))
            .filter(Column::Version.eq(version))
            .one(self.connection)
            .await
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
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn latest_review_flags(
        &self,
        task_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, bool>, DbErr> {
        if task_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let ids: Vec<_> = task_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut flags = HashMap::new();
        for chunk in ids.chunks(500) {
            let rows: Vec<(Uuid, bool)> = Entity::find()
                .select_only()
                .column(Column::TaskId)
                .column(Column::NoReviewerYet)
                .filter(Column::TaskId.is_in(chunk.iter().copied()))
                .order_by_asc(Column::TaskId)
                .order_by_desc(Column::Version)
                .into_tuple()
                .all(self.connection)
                .await?;
            for (task_id, no_reviewer_yet) in rows {
                flags.entry(task_id).or_insert(no_reviewer_yet);
            }
        }
        Ok(flags)
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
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

    pub async fn result_task_map(&self, task_ids: &[Uuid]) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        let mut pairs = Vec::new();
        for chunk in task_ids.chunks(RESULT_BATCH) {
            pairs.extend(
                Entity::find()
                    .select_only()
                    .columns([Column::Id, Column::TaskId])
                    .filter(Column::TaskId.is_in(chunk.iter().copied()))
                    .into_tuple::<(Uuid, Uuid)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(pairs)
    }

    pub async fn task_ids_matching_keyword(
        &self,
        task_ids: &[Uuid],
        keyword: &str,
    ) -> Result<Vec<Uuid>, DbErr> {
        let backend = self.connection.get_database_backend();
        let condition = keyword_condition(
            backend,
            keyword,
            [
                (Entity, Column::Headline).into_column_ref(),
                (Entity, Column::Next).into_column_ref(),
                (Entity, Column::ConfidenceReason).into_column_ref(),
            ],
        );
        let mut matched = Vec::new();
        for chunk in task_ids.chunks(RESULT_BATCH) {
            matched.extend(
                Entity::find()
                    .select_only()
                    .column(Column::TaskId)
                    .filter(Column::TaskId.is_in(chunk.iter().copied()))
                    .filter(condition.clone())
                    .distinct()
                    .into_tuple::<Uuid>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(matched)
    }
}
