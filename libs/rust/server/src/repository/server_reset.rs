use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;

use crate::entity::server_reset::{ActiveModel, Column, Entity};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ServerResetRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> ServerResetRepository<'_, C> {
    /// False where the username's reset is already recorded.
    pub async fn insert_if_absent(&self, model: ActiveModel) -> Result<bool, DbErr> {
        let inserted = Entity::insert(model)
            .on_conflict(OnConflict::column(Column::Username).do_nothing().to_owned())
            .exec_without_returning(self.connection)
            .await?;
        Ok(inserted > 0)
    }

    pub async fn delete_unlisted(&self, usernames: &[String]) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::Username.is_not_in(usernames))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
