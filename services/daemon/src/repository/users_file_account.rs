use std::collections::BTreeMap;

use sea_orm::{ActiveModelTrait, ConnectionTrait, DbErr, EntityTrait};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::lorebayd_users_file_account::{ActiveModel, Entity};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UsersFileAccountRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> UsersFileAccountRepository<'_, C> {
    pub async fn all(&self) -> Result<BTreeMap<String, Uuid>, DbErr> {
        Ok(Entity::find()
            .all(self.connection)
            .await?
            .into_iter()
            .map(|row| (row.name, row.account_id))
            .collect())
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<(), DbErr> {
        model.insert(self.connection).await?;
        Ok(())
    }
}
