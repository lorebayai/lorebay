use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveModelTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QuerySelect};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_request_rotation::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestRotationRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> RequestRotationRepository<'_, C> {
    pub async fn establish(&self, model: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(model)
            .on_conflict(OnConflict::column(Column::SpaceId).do_nothing().to_owned())
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }
    pub async fn locked(&self, space: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(space);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }
    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }
}
