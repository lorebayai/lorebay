use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::{ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::stored_time;
use crate::entity::token_signing_key::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TokenSigningKeyRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TokenSigningKeyRepository<'_, C> {
    pub async fn live(&self, now: i64) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::Singleton.eq(true))
            .filter(
                Condition::any()
                    .add(Column::ExpiresAt.is_null())
                    .add(Column::ExpiresAt.gt(stored_time(now)?)),
            )
            .all(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(model)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn insert_if_absent(&self, model: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(model)
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn replace(&self, id: Uuid, expires_at: i64) -> Result<(), DbErr> {
        let result = Entity::update_many()
            .col_expr(
                Column::ExpiresAt,
                Expr::value(Some(stored_time(expires_at)?)),
            )
            .filter(Column::Id.eq(id))
            .filter(Column::ExpiresAt.is_null())
            .exec(self.connection)
            .await?;
        if result.rows_affected == 0 {
            return Err(DbErr::RecordNotUpdated);
        }
        Ok(())
    }
}
