use sea_orm::sea_query::OnConflict;
use sea_orm::{ConnectionTrait, DbErr, EntityTrait};
use typed_builder::TypedBuilder;

use crate::entity::server_setting::{ActiveModel, Column, Entity};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ServerSettingRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> ServerSettingRepository<'_, C> {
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
