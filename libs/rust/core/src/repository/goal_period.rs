use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::SimpleExpr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, DynIden, EntityTrait, QueryFilter,
    QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_goal_period::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPeriodRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalPeriodRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }
    pub async fn update(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.update(self.connection).await
    }
    pub async fn update_many(&self, ids: &[Uuid], changes: ActiveModel) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        Entity::update_many()
            .set(changes)
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }
    pub async fn for_goals(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::GoalId.is_in(ids.iter().copied()))
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }
}

impl<C: ConnectionTrait> GoalPeriodRepository<'_, C> {
    pub async fn due_for_agent(
        &self,
        tenant: Uuid,
        person: Uuid,
        agent: Uuid,
    ) -> Result<Vec<(Uuid, i64, DateTimeWithTimeZone, String)>, DbErr> {
        use crate::entity::{
            space_goal as goal, space_goal_period::Relation, space_goal_pursuit as pursuit,
        };
        use sea_orm::sea_query::{Alias, Expr, ExprTrait, IntoIden, Query};
        use sea_orm::{JoinType, QuerySelect, RelationTrait};
        let earlier = Alias::new("earlier_period");
        let open = Query::select()
            .expr(Expr::val(1))
            .from_as(Entity, earlier.clone())
            .and_where(
                Expr::col((earlier.clone(), Column::GoalId)).equals((Entity, Column::GoalId)),
            )
            .and_where(needs_update(earlier.clone().into_iden()))
            .and_where(Expr::col((earlier, Column::Number)).lt(Expr::col((Entity, Column::Number))))
            .to_owned();
        Entity::find()
            .select_only()
            .column(goal::Column::Id)
            .column(goal::Column::Number)
            .column(Column::DueAt)
            .column(Column::Zone)
            .join(JoinType::InnerJoin, Relation::SpaceGoal.def())
            .join_rev(JoinType::InnerJoin, pursuit::Relation::SpaceGoal.def())
            .filter(Column::TenantId.eq(tenant))
            .filter(needs_update(Entity.into_iden()))
            .filter(
                Expr::col((Entity, Column::StartsAt))
                    .gte(Expr::col((goal::Entity, goal::Column::ActiveSince))),
            )
            .filter(Expr::exists(open).not())
            .filter(pursuit::Column::AgentId.eq(agent))
            .filter(pursuit::Column::SponsorPersonId.eq(person))
            .filter(pursuit::Column::EndedAt.is_null())
            .filter(goal::Column::State.eq("active"))
            .filter(goal::Column::SpaceId.in_subquery(super::reader_active_spaces(person)))
            .filter(
                goal::Column::SpaceId
                    .in_subquery(super::agent_active_spaces(tenant, person, agent)),
            )
            .order_by_asc(goal::Column::Number)
            .into_tuple()
            .all(self.connection)
            .await
    }
}

fn needs_update(period: DynIden) -> SimpleExpr {
    use crate::entity::{space_goal_pursuit as pursuit, space_goal_update as update};
    use sea_orm::sea_query::{Expr, ExprTrait, Query};
    let posted = Query::select()
        .expr(Expr::val(1))
        .from(update::Entity)
        .and_where(
            Expr::col((update::Entity, update::Column::GoalId))
                .equals((period.clone(), Column::GoalId)),
        )
        .and_where(
            Expr::col((update::Entity, update::Column::CreatedAt))
                .gte(Expr::col((period.clone(), Column::EndedAt))),
        )
        .to_owned();
    Expr::col((period.clone(), Column::Outcome))
        .is_null()
        .or(Expr::col((period.clone(), Column::Outcome))
            .eq("missing")
            .and(
                Expr::col((period, Column::EndedAt))
                    .gte(Expr::col((pursuit::Entity, pursuit::Column::StartedAt))),
            )
            .and(Expr::exists(posted).not()))
}
