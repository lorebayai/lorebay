use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_cleanup::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CleanupRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> CleanupRepository<'_, C> {
    pub async fn load(&self, name: &str) -> Result<Model, DbErr> {
        if let Some(row) = Entity::find()
            .filter(Column::Name.eq(name))
            .one(self.connection)
            .await?
        {
            return Ok(row);
        }
        ActiveModel {
            id: Set(Uuid::now_v7().to_string()),
            name: Set(name.to_owned()),
            cursor: Set(None),
            cutoff_at: Set(None),
        }
        .insert(self.connection)
        .await
    }

    pub async fn save(&self, row: Model) -> Result<Model, DbErr> {
        let cursor = Set(row.cursor.clone());
        let cutoff_at = Set(row.cutoff_at);
        ActiveModel {
            cursor,
            cutoff_at,
            ..row.into()
        }
        .update(self.connection)
        .await
    }
}
