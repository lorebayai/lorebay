use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::session::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SessionRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn by_refresh_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        let query = Entity::find().filter(Column::RefreshTokenHash.eq(hash));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn live_session(
        &self,
        id: Uuid,
        cutoff: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id)
            .filter(Column::EndedAt.is_null())
            .filter(Column::LastUsedAt.gt(cutoff))
            .one(self.connection)
            .await
    }

    pub async fn end(
        &self,
        id: Uuid,
        ended_at: DateTimeWithTimeZone,
        reason: &str,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::EndedAt, Expr::value(ended_at))
            .col_expr(Column::EndReason, Expr::value(reason))
            .col_expr(
                Column::RefreshTokenHash,
                Expr::value(Option::<String>::None),
            )
            .filter(Column::Id.eq(id))
            .filter(Column::EndedAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
