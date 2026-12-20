use sea_orm::sea_query::OnConflict;
use sea_orm::{ConnectionTrait, DbErr, EntityTrait, Set};
use typed_builder::TypedBuilder;

use crate::entity::short_link::{ActiveModel, Column, Entity};

#[derive(TypedBuilder)]
pub(crate) struct ShortLinkRepository<'a, C: ConnectionTrait> {
    connection: &'a C,
}

impl<C: ConnectionTrait> ShortLinkRepository<'_, C> {
    pub async fn reserve(&self, token: &str, kind: &str) -> Result<bool, DbErr> {
        let inserted = Entity::insert(ActiveModel {
            token: Set(token.to_owned()),
            kind: Set(kind.to_owned()),
        })
        .on_conflict(OnConflict::column(Column::Token).do_nothing().to_owned())
        .exec_without_returning(self.connection)
        .await?;
        Ok(inserted > 0)
    }

    pub async fn kind_of(&self, token: &str) -> Result<Option<String>, DbErr> {
        Ok(Entity::find_by_id(token)
            .one(self.connection)
            .await?
            .map(|link| link.kind))
    }
}
