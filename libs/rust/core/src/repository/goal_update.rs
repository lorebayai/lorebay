use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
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
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let later = Alias::new("later_update");
        let newer = Query::select()
            .expr(Expr::val(1))
            .from_as(Entity, later.clone())
            .and_where(Expr::col((later.clone(), Column::GoalId)).equals((Entity, Column::GoalId)))
            .and_where(
                Expr::col((later.clone(), Column::CreatedAt))
                    .gt(Expr::col((Entity, Column::CreatedAt)))
                    .or(Expr::col((later.clone(), Column::CreatedAt))
                        .eq(Expr::col((Entity, Column::CreatedAt)))
                        .and(Expr::col((later, Column::Id)).gt(Expr::col((Entity, Column::Id))))),
            )
            .to_owned();
        Entity::find()
            .filter(Column::GoalId.is_in(ids.iter().copied()))
            .filter(Expr::exists(newer).not())
            .all(self.connection)
            .await
    }
}

impl<C: ConnectionTrait> GoalUpdateRepository<'_, C> {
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
