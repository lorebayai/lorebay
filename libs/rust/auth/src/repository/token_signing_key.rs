use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;

use crate::entity::token_signing_key::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TokenSigningKeyRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TokenSigningKeyRepository<'_, C> {
    pub async fn get(&self) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::Singleton.eq(true))
            .one(self.connection)
            .await
    }

    pub async fn insert_if_absent(&self, model: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(model)
            .on_conflict(
                OnConflict::column(Column::Singleton)
                    .do_nothing()
                    .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }
}
