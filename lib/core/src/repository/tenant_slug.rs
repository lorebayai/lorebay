use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, Set};
use typed_builder::TypedBuilder;

use crate::entity::space_tenant_slug::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TenantSlugRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TenantSlugRepository<'_, C> {
    pub async fn by_slugs(&self, slugs: &[String]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::Slug.is_in(slugs.iter().cloned()))
            .all(self.connection)
            .await
    }

    pub async fn claim(&self, slug: &str, tenant: &str) -> Result<u64, DbErr> {
        Entity::insert(ActiveModel {
            slug: Set(slug.to_owned()),
            tenant_id: Set(tenant.to_owned()),
            retired_at: Set(None),
        })
        .on_conflict(
            OnConflict::column(Column::Slug)
                .update_columns([Column::TenantId, Column::RetiredAt])
                .action_and_where(Expr::col((Entity, Column::RetiredAt)).is_not_null())
                .to_owned(),
        )
        .exec_without_returning(self.connection)
        .await
    }

    pub async fn retire(&self, slug: &str, tenant: &str, now: i64) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::RetiredAt, Expr::value(now))
            .filter(Column::Slug.eq(slug))
            .filter(Column::TenantId.eq(tenant))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
