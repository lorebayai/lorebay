use sea_orm::QueryOrder;
use sea_orm::QueryTrait;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::ExprTrait;
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_goal_terms::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalTermsRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalTermsRepository<'_, C> {
    pub async fn standing_starts(&self, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::GoalId.is_in(goals.iter().copied()))
            .filter(Column::Period.is_not_null())
            .order_by_asc(Column::Version)
            .all(self.connection)
            .await
    }

    pub async fn update(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.update(self.connection).await
    }

    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn at_version(&self, goal: Uuid, version: i64) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::Version.eq(version))
            .one(self.connection)
            .await
    }

    pub async fn by_decision(&self, goal: Uuid, decision: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::DecisionId.eq(decision))
            .one(self.connection)
            .await
    }

    pub async fn current_for(&self, goals: &[(Uuid, i64)]) -> Result<Vec<Model>, DbErr> {
        let mut condition = sea_orm::Condition::any();
        for &(goal, version) in goals {
            condition = condition.add(Column::GoalId.eq(goal).and(Column::Version.eq(version)));
        }
        Entity::find().filter(condition).all(self.connection).await
    }
}

impl<C: ConnectionTrait> GoalTermsRepository<'_, C> {
    pub async fn for_goals(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.is_in(super::unique_uuids(goals)))
            .order_by_asc(Column::GoalId)
            .order_by_asc(Column::Version)
            .all(self.connection)
            .await
    }

    pub async fn history_through(
        &self,
        tenant: Uuid,
        goal: Uuid,
        through: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.eq(goal))
            .apply_if(through, |q, at| q.filter(Column::MadeAt.lte(at)))
            .order_by_asc(Column::MadeAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }
}
