use lorebay_lib_core::{Person, person_by_id, person_by_username};
use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;

use crate::domain::TENANT_ID;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct People<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> People<'_, C> {
    pub async fn by_id(&self, id: &str) -> Result<Option<Person>, DbErr> {
        person_by_id(self.connection, TENANT_ID, id).await
    }

    pub async fn by_username(&self, username: &str) -> Result<Option<Person>, DbErr> {
        person_by_username(self.connection, TENANT_ID, username).await
    }
}
