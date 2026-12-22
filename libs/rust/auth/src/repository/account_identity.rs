use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account_identity::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountIdentityRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountIdentityRepository<'_, C> {
    pub async fn by_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .order_by_asc(Column::Issuer)
            .order_by_asc(Column::Subject)
            .all(self.connection)
            .await
    }

    pub async fn listed_by_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::Provider.is_not_null())
            .order_by_asc(Column::LinkedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn by_pair(&self, issuer: &str, subject: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::Issuer.eq(issuer))
            .filter(Column::Subject.eq(subject))
            .one(self.connection)
            .await
    }

    pub async fn delete_by_account(&self, account_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<(), DbErr> {
        model.insert(self.connection).await?;
        Ok(())
    }
}
