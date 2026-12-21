use sea_orm::sea_query::ExprTrait;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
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

    pub async fn at_version(&self, goal: Uuid, version: i64) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::Version.eq(version))
            .order_by_asc(Column::Position)
            .all(self.connection)
            .await
    }

    pub async fn for_versions(&self, pairs: &[(Uuid, i64)]) -> Result<Vec<Model>, DbErr> {
        let mut condition = sea_orm::Condition::any();
        for &(goal, version) in pairs {
            condition = condition.add(Column::GoalId.eq(goal).and(Column::Version.eq(version)));
        }
        Entity::find()
            .filter(condition)
            .order_by_asc(Column::Position)
            .all(self.connection)
            .await
    }
}
