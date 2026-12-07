use sea_orm::{ActiveModelTrait, ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;

use crate::entity::account_person::{ActiveModel, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountPersonRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountPersonRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
}
