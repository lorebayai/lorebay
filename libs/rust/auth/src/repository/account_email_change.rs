use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::Cond;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, IntoActiveModel,
    QueryFilter,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account_email_change::{Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountEmailChangeRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountEmailChangeRepository<'_, C> {
    pub async fn by_account(&self, account_id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .one(self.connection)
            .await
    }

    pub async fn live_by_account(
        &self,
        account_id: Uuid,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::ExpiresAt.gt(now))
            .one(self.connection)
            .await
    }

    pub async fn replace(&self, model: Model) -> Result<(), DbErr> {
        self.delete_by_account(model.account_id).await?;
        model.into_active_model().insert(self.connection).await?;
        Ok(())
    }

    /// Deletes the change to `confirmed`, and any other that started before `before`.
    pub async fn delete_confirmed(
        &self,
        account_id: Uuid,
        confirmed: &str,
        before: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        let settled = Cond::any()
            .add(Column::NewAddress.eq(confirmed))
            .add(Column::StartedAt.lt(before));
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .filter(settled)
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_by_account(&self, account_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
