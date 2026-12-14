use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, Func, Order, Query, WindowStatement};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, FromQueryResult,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{stored_id, stored_time};
use crate::entity::space_checkpoint::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> CheckpointRepository<'_, C> {
    pub async fn by_id(&self, task_id: &str, id: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskId.eq(stored_id(task_id)))
            .filter(Column::Id.eq(stored_id(id)))
            .one(self.connection)
            .await
    }

    pub async fn latest_time(&self, task_id: &str) -> Result<Option<DateTimeWithTimeZone>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::CreatedAt)
            .filter(Column::TaskId.eq(stored_id(task_id)))
            .order_by_desc(Column::CreatedAt)
            .into_tuple()
            .one(self.connection)
            .await
    }

    pub async fn latest_content_for_task(
        &self,
        task_id: Uuid,
    ) -> Result<Option<(String, DateTimeWithTimeZone)>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::Content, Column::CreatedAt])
            .filter(Column::TaskId.eq(task_id))
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .into_tuple()
            .one(self.connection)
            .await
    }

    pub async fn list(
        &self,
        task_id: &str,
        after: Option<i64>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find().filter(Column::TaskId.eq(stored_id(task_id)));
        if let Some(after) = after {
            query = query.filter(Column::CreatedAt.gt(stored_time(after)?));
        }
        query
            .order_by_asc(Column::CreatedAt)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn first_pages(&self, tasks: &[Uuid], limit: u64) -> Result<Vec<Model>, DbErr> {
        let ranked = Query::select()
            .column(Asterisk)
            .expr_window_as(
                Func::cust(Alias::new("row_number")),
                WindowStatement::partition_by(Column::TaskId)
                    .order_by(Column::CreatedAt, Order::Asc)
                    .take(),
                Alias::new("position"),
            )
            .from(Entity)
            .and_where(Expr::col(Column::TaskId).is_in(tasks.iter().copied()))
            .to_owned();
        let query = Query::select()
            .columns([
                Column::Id,
                Column::TaskId,
                Column::AgentId,
                Column::Content,
                Column::CreatedAt,
            ])
            .from_subquery(ranked, Alias::new("ranked"))
            .and_where(Expr::col(Alias::new("position")).lte(limit))
            .order_by(Column::TaskId, Order::Asc)
            .order_by(Column::CreatedAt, Order::Asc)
            .to_owned();
        Model::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn delete_by_time(&self, task_id: &str, time: i64) -> Result<Option<Model>, DbErr> {
        let result = Entity::delete_many()
            .filter(Column::TaskId.eq(stored_id(task_id)))
            .filter(Column::CreatedAt.eq(stored_time(time)?))
            .exec_with_returning(self.connection)
            .await?;
        Ok(result.into_iter().next())
    }
}
