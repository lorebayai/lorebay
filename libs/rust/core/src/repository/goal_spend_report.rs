use sea_orm::sea_query::{
    Alias, Expr, ExprTrait, Func, Order, OverStatement, Query, SelectStatement, WindowStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_goal_spend_report::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalSpendReportRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalSpendReportRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn latest_for(&self, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        let ids = Query::select()
            .column(Column::Id)
            .from_subquery(ranked(goals), Alias::new("ranked"))
            .and_where(Expr::col(Alias::new("place")).eq(1))
            .to_owned();
        Entity::find()
            .filter(Column::Id.in_subquery(ids))
            .order_by_asc(Column::AgentId)
            .order_by_asc(Column::Unit)
            .all(self.connection)
            .await
    }

    pub async fn totals(&self, goals: &[Uuid]) -> Result<Vec<(Uuid, String, f64)>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        let unit = Func::lower(Expr::col(Column::Unit));
        let query = Query::select()
            .column(Column::GoalId)
            .expr_as(unit.clone(), Alias::new("unit"))
            .expr_as(Func::sum(Expr::col(Column::Amount)), Alias::new("amount"))
            .from_subquery(ranked(goals), Alias::new("ranked"))
            .and_where(Expr::col(Alias::new("place")).eq(1))
            .group_by_col(Column::GoalId)
            .add_group_by([unit.into()])
            .to_owned();
        self.connection
            .query_all(&query)
            .await?
            .into_iter()
            .map(|row| {
                Ok((
                    row.try_get_by_index(0)?,
                    row.try_get_by_index(1)?,
                    row.try_get_by_index(2)?,
                ))
            })
            .collect()
    }
}

fn ranked(goals: &[Uuid]) -> SelectStatement {
    let mut window = WindowStatement::partition_by(Column::GoalId);
    window
        .partition_by(Column::AgentId)
        .add_partition_by(Func::lower(Expr::col(Column::Unit)).into());
    Query::select()
        .column(Column::Id)
        .column(Column::GoalId)
        .column(Column::Unit)
        .column(Column::Amount)
        .expr_window_as(
            Func::cust(Alias::new("row_number")),
            window
                .order_by(Column::AsOf, Order::Desc)
                .order_by(Column::CreatedAt, Order::Desc)
                .order_by(Column::Id, Order::Desc)
                .take(),
            Alias::new("place"),
        )
        .from(Entity)
        .and_where(Column::GoalId.is_in(goals.iter().copied()))
        .to_owned()
}
