use chrono::{DateTime, FixedOffset};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveEnum, ColumnTrait, ConnectionTrait, DbErr, DeriveActiveEnum, EntityTrait, EnumIter,
    QueryFilter,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::operator_act_recipient::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub enum OperatorRecipientState {
    #[sea_orm(string_value = "accepted")]
    Accepted,
    #[sea_orm(string_value = "pending")]
    Pending,
    #[sea_orm(string_value = "refused")]
    Refused,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OperatorActRecipientRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> OperatorActRecipientRepository<'_, C> {
    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        if !rows.is_empty() {
            Entity::insert_many(rows).exec(self.connection).await?;
        }
        Ok(())
    }

    pub async fn for_act(&self, act: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::ActId.eq(act))
            .all(self.connection)
            .await
    }

    pub async fn mark_mailed(
        &self,
        act: Uuid,
        account: Uuid,
        state: OperatorRecipientState,
        now: DateTime<FixedOffset>,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::State, Expr::value(state.to_value()))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::ActId.eq(act))
            .filter(Column::AccountId.eq(account))
            .filter(Column::State.eq(OperatorRecipientState::Pending.to_value()))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
