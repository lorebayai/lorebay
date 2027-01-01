use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_goal_update::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalUpdateRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalUpdateRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }
    pub async fn update(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.update(self.connection).await
    }
    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }
    pub async fn latest_for(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.latest_in(ids, None, &[]).await
    }

    pub async fn latest_before(
        &self,
        ids: &[Uuid],
        end: DateTime<Utc>,
        excluded_agents: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        self.latest_in(ids, Some((end, false)), excluded_agents)
            .await
    }

    pub async fn latest_through(
        &self,
        ids: &[Uuid],
        end: DateTime<Utc>,
    ) -> Result<Vec<Model>, DbErr> {
        self.latest_in(ids, Some((end, true)), &[]).await
    }

    async fn latest_in(
        &self,
        ids: &[Uuid],
        end: Option<(DateTime<Utc>, bool)>,
        excluded_agents: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let later = Alias::new("later_update");
        let mut newer = Query::select()
            .expr(Expr::val(1))
            .from_as(Entity, later.clone())
            .and_where(Expr::col((later.clone(), Column::GoalId)).equals((Entity, Column::GoalId)))
            .and_where(
                Expr::col((later.clone(), Column::CreatedAt))
                    .gt(Expr::col((Entity, Column::CreatedAt)))
                    .or(Expr::col((later.clone(), Column::CreatedAt))
                        .eq(Expr::col((Entity, Column::CreatedAt)))
                        .and(
                            Expr::col((later.clone(), Column::Id))
                                .gt(Expr::col((Entity, Column::Id))),
                        )),
            )
            .to_owned();
        let mut query = Entity::find().filter(Column::GoalId.is_in(ids.iter().copied()));
        if !excluded_agents.is_empty() {
            newer.and_where(
                Expr::col((later.clone(), Column::AgentId))
                    .is_not_in(excluded_agents.iter().copied()),
            );
            query = query.filter(Column::AgentId.is_not_in(excluded_agents.iter().copied()));
        }
        if let Some((end, inclusive)) = end {
            let end = end.fixed_offset();
            if inclusive {
                newer.and_where(Expr::col((later, Column::CreatedAt)).lte(end));
                query = query.filter(Column::CreatedAt.lte(end));
            } else {
                newer.and_where(Expr::col((later, Column::CreatedAt)).lt(end));
                query = query.filter(Column::CreatedAt.lt(end));
            }
        }
        query
            .filter(Expr::exists(newer).not())
            .all(self.connection)
            .await
    }
}

impl<C: ConnectionTrait> GoalUpdateRepository<'_, C> {
    pub async fn for_goals(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.is_in(super::unique_uuids(goals)))
            .order_by_asc(Column::GoalId)
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn for_periods(
        &self,
        (tenant, goal): (Uuid, Uuid),
        ids: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.eq(goal))
            .filter(Column::PeriodId.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }
}
