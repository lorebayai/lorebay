use std::collections::HashMap;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, Asterisk, Expr, ExprTrait, Func, Order, Query, SelectStatement, WindowStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{stored_id, stored_time};
use crate::entity::space_checkpoint::{ActiveModel, Column, Entity, Model};
use crate::entity::{space, space_checkpoint as cp, space_task as task};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> CheckpointRepository<'_, C> {
    pub async fn for_tasks(&self, tenant: Uuid, tasks: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if tasks.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::TaskId.is_in(tasks.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn by_id(&self, task_id: &str, id: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskId.eq(stored_id(task_id)))
            .filter(Column::Id.eq(stored_id(id)))
            .one(self.connection)
            .await
    }

    pub async fn by_ids(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn latest_text_for_task(
        &self,
        task_id: Uuid,
    ) -> Result<Option<(String, DateTimeWithTimeZone)>, DbErr> {
        let checkpoint: Option<(String, Option<String>, DateTimeWithTimeZone)> = Entity::find()
            .select_only()
            .columns([Column::Headline, Column::Body, Column::CreatedAt])
            .filter(Column::TaskId.eq(task_id))
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .into_tuple()
            .one(self.connection)
            .await?;
        Ok(checkpoint.map(|(headline, body, at)| {
            (
                body.filter(|body| !body.trim().is_empty())
                    .unwrap_or(headline),
                at,
            )
        }))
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

    pub async fn newest(
        &self,
        task_id: Uuid,
        before: Option<(DateTimeWithTimeZone, Uuid)>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find().filter(Column::TaskId.eq(task_id));
        if let Some((created_at, id)) = before {
            query = query.filter(
                Condition::any().add(Column::CreatedAt.lt(created_at)).add(
                    Condition::all()
                        .add(Column::CreatedAt.eq(created_at))
                        .add(Column::Id.lt(id)),
                ),
            );
        }
        query
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn latest_id_for_task(&self, task_id: Uuid) -> Result<Option<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TaskId.eq(task_id))
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .into_tuple()
            .one(self.connection)
            .await
    }

    pub async fn delete_for_task(&self, task_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TaskId.eq(task_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    /// Each task's newest headlines since `since`, newest first, as `(task, agent, headline, time)`.
    /// The reader's own count only on the tasks in `elsewhere`.
    pub async fn newest_headlines(
        &self,
        (tasks, elsewhere): (&[Uuid], &[Uuid]),
        (agent, since): (Uuid, DateTimeWithTimeZone),
        per_task: i64,
    ) -> Result<Vec<(Uuid, Uuid, String, DateTimeWithTimeZone)>, DbErr> {
        let rank = Alias::new("rank");
        let columns = [
            Column::TaskId,
            Column::AgentId,
            Column::Headline,
            Column::CreatedAt,
        ];
        let ranked = Query::select()
            .columns(columns)
            .expr_window_as(
                Func::cust(Alias::new("row_number")),
                WindowStatement::partition_by(Column::TaskId)
                    .order_by(Column::CreatedAt, Order::Desc)
                    .take(),
                rank.clone(),
            )
            .from(Entity)
            .and_where(Column::TaskId.is_in(tasks.iter().copied()))
            .and_where(Column::CreatedAt.gte(since))
            .cond_where(
                Condition::any()
                    .add(Column::AgentId.ne(agent))
                    .add(Column::TaskId.is_in(elsewhere.iter().copied())),
            )
            .to_owned();
        let query = Query::select()
            .columns(columns)
            .from_subquery(ranked, Alias::new("ranked"))
            .and_where(Expr::col(rank).lte(per_task))
            .order_by(Column::CreatedAt, Order::Desc)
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
                    row.try_get_by_index(3)?,
                ))
            })
            .collect()
    }

    pub async fn median_gaps(
        &self,
        tenant: Uuid,
        mut agents: Vec<Uuid>,
        min_gaps: u32,
    ) -> anyhow::Result<HashMap<Uuid, f64>> {
        agents.sort_unstable();
        agents.dedup();
        if agents.is_empty() {
            return Ok(HashMap::new());
        }
        let gap = Alias::new("gap");
        let rank = Alias::new("rank");
        let count = Alias::new("count");
        let gaps = checkpoint_gaps(self.connection.get_database_backend(), tenant, agents);
        let ranked = Query::select()
            .column(cp::Column::AgentId)
            .column(gap.clone())
            .expr_window_as(
                Func::cust(Alias::new("row_number")),
                WindowStatement::partition_by(cp::Column::AgentId)
                    .order_by(gap.clone(), Order::Asc)
                    .take(),
                rank.clone(),
            )
            .expr_window_as(
                Expr::col(Asterisk).count(),
                WindowStatement::partition_by(cp::Column::AgentId).take(),
                count.clone(),
            )
            .from_subquery(gaps, Alias::new("gaps"))
            .to_owned();
        let query = Query::select()
            .column(cp::Column::AgentId)
            .expr_as(Expr::col(gap).avg(), Alias::new("median"))
            .from_subquery(ranked, Alias::new("ranked"))
            .and_where(Expr::col(count.clone()).gte(i64::from(min_gaps)))
            .and_where(
                Expr::col(rank.clone())
                    .eq(Expr::col(count.clone()).add(1).div(2))
                    .or(Expr::col(rank).eq(Expr::col(count).add(2).div(2))),
            )
            .group_by_col(cp::Column::AgentId)
            .to_owned();
        let rows = self.connection.query_all(&query).await?;
        rows.into_iter()
            .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
            .collect()
    }
}

fn checkpoint_gaps(backend: DbBackend, tenant: Uuid, agents: Vec<Uuid>) -> SelectStatement {
    let previous = Alias::new("previous");
    let gap = Alias::new("gap");
    let prior = Query::select()
        .columns([cp::Column::AgentId, cp::Column::CreatedAt])
        .expr_window_as(
            Func::cust(Alias::new("lag")).arg(Expr::col(cp::Column::CreatedAt)),
            WindowStatement::partition_by(cp::Column::AgentId)
                .order_by(cp::Column::CreatedAt, Order::Asc)
                .order_by(cp::Column::Id, Order::Asc)
                .take(),
            previous.clone(),
        )
        .from(cp::Entity)
        .and_where(Expr::col(cp::Column::AgentId).is_in(agents))
        .and_where(
            Expr::col(cp::Column::TaskId).in_subquery(
                Query::select()
                    .column((task::Entity, task::Column::Id))
                    .from(task::Entity)
                    .inner_join(
                        space::Entity,
                        Expr::col((space::Entity, space::Column::Id))
                            .equals((task::Entity, task::Column::SpaceId)),
                    )
                    .and_where(Expr::col((space::Entity, space::Column::TenantId)).eq(tenant))
                    .to_owned(),
            ),
        )
        .to_owned();
    let difference = if backend == DbBackend::Postgres {
        Expr::expr(Func::cust(Alias::new("date_part")).args([
            Expr::val("epoch"),
            Expr::col(cp::Column::CreatedAt).sub(Expr::col(previous.clone())),
        ]))
        .mul(1000)
    } else {
        Expr::expr(Func::cust(Alias::new("julianday")).arg(Expr::col(cp::Column::CreatedAt)))
            .sub(Func::cust(Alias::new("julianday")).arg(Expr::col(previous.clone())))
            .mul(86_400_000)
    };
    Query::select()
        .column(cp::Column::AgentId)
        .expr_as(difference, gap.clone())
        .from_subquery(prior, Alias::new("prior"))
        .and_where(Expr::col(previous).is_not_null())
        .to_owned()
}
