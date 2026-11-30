use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_cleanup_file::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CleanupFileRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> CleanupFileRepository<'_, C> {
    pub async fn pending(&self, cleanup_id: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::CleanupId.eq(cleanup_id))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn enqueue(&self, cleanup_id: &str, locations: Vec<String>) -> Result<(), DbErr> {
        if locations.is_empty() {
            return Ok(());
        }
        let rows = locations.into_iter().map(|location| ActiveModel {
            id: Set(Uuid::now_v7().to_string()),
            cleanup_id: Set(cleanup_id.to_owned()),
            storage_key: Set(location),
        });
        Entity::insert_many(rows)
            .on_conflict(
                OnConflict::column(Column::StorageKey)
                    .do_nothing()
                    .to_owned(),
            )
            .try_insert()
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn acknowledge(&self, ids: Vec<String>) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::Id.is_in(ids))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
