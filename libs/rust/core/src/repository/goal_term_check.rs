use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_goal_term_check::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalTermCheckRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalTermCheckRepository<'_, C> {
    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        super::insert_batched::<Entity, _>(self.connection, rows).await
    }

    pub async fn delete_at_version(&self, goal: Uuid, version: i64) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::Version.eq(version))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn at_version(&self, goal: Uuid, version: i64) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::Version.eq(version))
            .order_by_asc(Column::Position)
            .all(self.connection)
            .await
    }

    pub async fn for_goals(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.is_in(super::unique_uuids(goals)))
            .order_by_asc(Column::GoalId)
            .order_by_asc(Column::Version)
            .order_by_asc(Column::Position)
            .all(self.connection)
            .await
    }

    pub async fn for_versions(&self, pairs: &[(Uuid, i64)]) -> Result<Vec<Model>, DbErr> {
        let mut condition = Condition::any();
        for &(goal, version) in pairs {
            condition = condition.add(Column::GoalId.eq(goal).and(Column::Version.eq(version)));
        }
        Entity::find()
            .filter(condition)
            .order_by_asc(Column::Position)
            .all(self.connection)
            .await
    }

    /// The highest `wording_version` across each goal's terms history up to its given version.
    pub async fn latest_wording_versions(
        &self,
        pairs: &[(Uuid, i64)],
    ) -> Result<Vec<(Uuid, i64)>, DbErr> {
        let mut condition = Condition::any();
        for &(goal, version) in pairs {
            condition = condition.add(Column::GoalId.eq(goal).and(Column::Version.lte(version)));
        }
        Entity::find()
            .select_only()
            .column(Column::GoalId)
            .column_as(Expr::col(Column::WordingVersion).max(), "max_wording")
            .filter(condition)
            .group_by(Column::GoalId)
            .into_tuple()
            .all(self.connection)
            .await
    }
}
