use chrono::{DateTime, FixedOffset};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveEnum, ColumnTrait, ConnectionTrait, DbErr, DeriveActiveEnum, EntityTrait, EnumIter,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::operator_act_recipient::{ActiveModel, Column, Entity, Model};

// Five bound columns per recipient must fit SQLite's 999-parameter minimum.
pub(crate) const RECIPIENT_BATCH: usize = 199;

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub enum MessageRecipientState {
    #[sea_orm(string_value = "marked")]
    Marked,
    #[sea_orm(string_value = "pending")]
    Pending,
    #[sea_orm(string_value = "sent")]
    Sent,
    #[sea_orm(string_value = "skipped")]
    Skipped,
}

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
            Entity::insert_many(rows)
                .exec_without_returning(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn counts(&self, act: Uuid) -> Result<Vec<(String, i64)>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::State)
            .column_as(Column::AccountId.count(), "count")
            .filter(Column::ActId.eq(act))
            .group_by(Column::State)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn for_acts(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, Uuid, String)>, DbErr> {
        let mut rows = Vec::new();
        for chunk in ids.chunks(RECIPIENT_BATCH) {
            rows.extend(
                Entity::find()
                    .select_only()
                    .columns([Column::ActId, Column::AccountId, Column::State])
                    .filter(Column::ActId.is_in(chunk.iter().copied()))
                    .order_by_asc(Column::AccountId)
                    .into_tuple::<(Uuid, Uuid, String)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn set_state(
        &self,
        ids: (Uuid, Uuid),
        states: (MessageRecipientState, MessageRecipientState),
        now: DateTime<FixedOffset>,
    ) -> Result<u64, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::State, Expr::value(states.1.to_value()))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::ActId.eq(ids.0))
            .filter(Column::AccountId.eq(ids.1))
            .filter(Column::State.eq(states.0.to_value()))
            .exec(self.connection)
            .await?
            .rows_affected)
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
