use sea_orm::{ActiveModelTrait, ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;

use crate::entity::session::{ActiveModel, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SessionRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
}
