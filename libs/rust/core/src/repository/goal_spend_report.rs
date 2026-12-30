use chrono::{DateTime, Utc};
use sea_orm::QueryTrait;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, Expr, ExprTrait, Func, Order, OverStatement, Query, SelectStatement, WindowStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, QueryFilter,
    QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, unique_uuids};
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

    pub async fn for_goals(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for batch in unique_uuids(goals).chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::GoalId.is_in(batch.iter().copied()))
                    .order_by_asc(Column::GoalId)
                    .order_by_asc(Column::AsOf)
                    .order_by_asc(Column::CreatedAt)
                    .order_by_asc(Column::Id)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn series(
        &self,
        (tenant, space): (Uuid, Uuid),
        goals: &[Uuid],
        (start, end): (DateTime<Utc>, DateTime<Utc>),
    ) -> Result<Vec<Model>, DbErr> {
        let before = ranked(tenant, goals, ReportGrouping::Cumulative, None)
            .and_where(Column::SpaceId.eq(space))
            .and_where(Column::AsOf.lt(start))
            .to_owned();
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::GoalId.is_in(goals.iter().copied()))
            .filter(Column::AsOf.lte(end))
            .filter(
                Condition::any()
                    .add(Column::AsOf.gte(start))
                    .add(Column::Id.in_subquery(winners(before))),
            )
            .order_by_asc(Column::GoalId)
            .order_by_asc(Column::AgentId)
            .order_by_asc(Column::UnitKey)
            .order_by_asc(Column::AsOf)
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn latest_for(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::Id.in_subquery(winners(ranked(
                tenant,
                goals,
                ReportGrouping::Cumulative,
                None,
            ))))
            .order_by_asc(Column::AgentId)
            .order_by_asc(Column::Unit)
            .all(self.connection)
            .await
    }

    pub async fn period_reports(
        &self,
        tenant: Uuid,
        goals: &[Uuid],
        through: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.is_in(goals.iter().copied()))
            .filter(Column::PeriodNumber.is_not_null())
            .apply_if(through, |q, at| q.filter(Column::CreatedAt.lte(at)))
            .all(self.connection)
            .await
    }

    pub async fn period_totals(
        &self,
        tenant: Uuid,
        periods: &[(Uuid, i64)],
        through: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<(Uuid, String, f64)>, DbErr> {
        if periods.is_empty() {
            return Ok(Vec::new());
        }
        let goals: Vec<_> = periods.iter().map(|(g, _)| *g).collect();
        let condition = periods.iter().fold(Condition::any(), |c, (g, p)| {
            c.add(
                Expr::col(Column::GoalId)
                    .eq(*g)
                    .and(Expr::col(Column::PeriodNumber).eq(*p)),
            )
        });
        let query = Query::select()
            .column(Column::GoalId)
            .column(Column::UnitKey)
            .expr_as(
                Func::sum(Expr::col(Column::PeriodAmount)),
                Alias::new("amount"),
            )
            .from_subquery(
                ranked(tenant, &goals, ReportGrouping::Period, through),
                Alias::new("ranked"),
            )
            .and_where(Expr::col(Alias::new("place")).eq(1))
            .cond_where(condition)
            .and_where(Expr::col(Column::PeriodAmount).is_not_null())
            .group_by_col(Column::GoalId)
            .group_by_col(Column::UnitKey)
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

    pub async fn totals(
        &self,
        tenant: Uuid,
        goals: &[Uuid],
    ) -> Result<Vec<(Uuid, String, f64)>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        let query = Query::select()
            .column(Column::GoalId)
            .column(Column::UnitKey)
            .expr_as(Func::sum(Expr::col(Column::Amount)), Alias::new("amount"))
            .from_subquery(
                ranked(tenant, goals, ReportGrouping::Cumulative, None),
                Alias::new("ranked"),
            )
            .and_where(Expr::col(Alias::new("place")).eq(1))
            .group_by_col(Column::GoalId)
            .group_by_col(Column::UnitKey)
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

#[derive(Clone, Copy)]
enum ReportGrouping {
    Cumulative,
    Period,
}

fn winners(rows: SelectStatement) -> SelectStatement {
    Query::select()
        .column(Column::Id)
        .from_subquery(rows, Alias::new("ranked"))
        .and_where(Expr::col(Alias::new("place")).eq(1))
        .to_owned()
}

fn ranked(
    tenant: Uuid,
    goals: &[Uuid],
    grouping: ReportGrouping,
    through: Option<DateTimeWithTimeZone>,
) -> SelectStatement {
    let mut window = WindowStatement::partition_by(Column::GoalId);
    window
        .partition_by(Column::AgentId)
        .partition_by(Column::UnitKey);
    if matches!(grouping, ReportGrouping::Period) {
        window.partition_by(Column::PeriodNumber);
    }
    let mut query = Query::select();
    query
        .column(Column::Id)
        .column(Column::GoalId)
        .column(Column::Unit)
        .column(Column::UnitKey)
        .column(Column::Amount)
        .column(Column::PeriodNumber)
        .column(Column::PeriodAmount)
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
        .and_where(Column::TenantId.eq(tenant))
        .and_where(Column::GoalId.is_in(goals.iter().copied()));
    if let Some(at) = through {
        query.and_where(Column::CreatedAt.lte(at));
    }
    query
}

impl<C: ConnectionTrait> GoalSpendReportRepository<'_, C> {
    pub async fn history_through(
        &self,
        tenant: Uuid,
        goal: Uuid,
        through: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.eq(goal))
            .apply_if(through, |q, at| q.filter(Column::CreatedAt.lte(at)))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }
}
