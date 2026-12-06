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
    pub async fn pending(&self, cleanup_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::CleanupId.eq(cleanup_id))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn enqueue(
        &self,
        cleanup_id: Uuid,
        locations: Vec<String>,
    ) -> Result<Vec<Model>, DbErr> {
        if locations.is_empty() {
            return Ok(Vec::new());
        }
        let rows = locations.into_iter().map(|location| ActiveModel {
            id: Set(Uuid::now_v7()),
            cleanup_id: Set(cleanup_id),
            storage_key: Set(location),
        });
        let inserted = Entity::insert_many(rows)
            .on_conflict(
                OnConflict::column(Column::StorageKey)
                    .do_nothing()
                    .to_owned(),
            )
            .exec_with_returning(self.connection)
            .await?;
        Ok(inserted)
    }

    pub async fn acknowledge(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let rows = Entity::delete_many()
            .filter(Column::Id.eq(id))
            .exec_with_returning(self.connection)
            .await?;
        Ok(rows.into_iter().next())
    }
}
