use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account_deletion::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountDeletionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountDeletionRepository<'_, C> {
    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        if models.is_empty() {
            return Ok(());
        }
        Entity::insert_many(models).exec(self.connection).await?;
        Ok(())
    }

    pub async fn by_change(&self, account_change_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountChangeId.eq(account_change_id))
            .order_by_asc(Column::Issuer)
            .order_by_asc(Column::Subject)
            .all(self.connection)
            .await
    }

    pub async fn has_pair(&self, issuer: &str, subject: &str) -> Result<bool, DbErr> {
        Ok(Entity::find()
            .filter(Column::Issuer.eq(issuer))
            .filter(Column::Subject.eq(subject))
            .one(self.connection)
            .await?
            .is_some())
    }

    pub async fn delete_by_change(&self, account_change_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountChangeId.eq(account_change_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
