use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, DbErr, DeriveActiveEnum, EntityTrait, EnumIter,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account_change::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub(crate) enum AccountChangeKind {
    #[sea_orm(string_value = "profile")]
    Profile,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountChangeRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountChangeRepository<'_, C> {
    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn open_oldest_first(&self) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn upsert_or_restart(&self, model: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(model)
            .on_conflict(
                OnConflict::columns([Column::AccountId, Column::Kind])
                    .value(
                        Column::Revision,
                        Expr::col((Entity, Column::Revision)).add(1),
                    )
                    .update_columns([Column::FinishedTenantId, Column::UpdatedAt])
                    .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn lock_for_update(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    pub async fn save_progress(
        &self,
        id: Uuid,
        revision: i64,
        finished_tenant_id: Uuid,
        updated_at: DateTimeWithTimeZone,
    ) -> Result<u64, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::FinishedTenantId, Expr::value(finished_tenant_id))
            .col_expr(Column::UpdatedAt, Expr::value(updated_at))
            .filter(Column::Id.eq(id))
            .filter(Column::Revision.eq(revision))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn delete_if_revision(&self, id: Uuid, revision: i64) -> Result<u64, DbErr> {
        Ok(Entity::delete_many()
            .filter(Column::Id.eq(id))
            .filter(Column::Revision.eq(revision))
            .exec(self.connection)
            .await?
            .rows_affected)
    }
}
