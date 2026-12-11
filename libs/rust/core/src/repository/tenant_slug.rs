use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, OnConflict, Query};
use sea_orm::{ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter, Set};
use typed_builder::TypedBuilder;

use crate::domain::stored::{require_stored_id, stored_id, stored_time};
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
        let tenant = require_stored_id(tenant)?;
        Entity::insert(ActiveModel {
            slug: Set(slug.to_owned()),
            tenant_id: Set(tenant),
            retained_at: Set(None),
        })
        .on_conflict(
            OnConflict::column(Column::Slug)
                .update_column(Column::RetainedAt)
                .action_and_where(Expr::col((Entity, Column::TenantId)).eq(tenant))
                .to_owned(),
        )
        .exec_without_returning(self.connection)
        .await
    }

    pub async fn lock(&self, slug: &str) -> Result<(), DbErr> {
        if self.connection.get_database_backend() == DbBackend::Postgres {
            let hash = Func::cust(Alias::new("hashtextextended"))
                .args([Expr::val(slug), Expr::val(0_i64)]);
            self.connection
                .execute(
                    &Query::select()
                        .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(hash))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    pub async fn retain(&self, slug: &str, tenant: &str, now: i64) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::RetainedAt, Expr::value(stored_time(now)?))
            .filter(Column::Slug.eq(slug))
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_slug(&self, slug: &str, tenant: &str) -> Result<(), DbErr> {
        let Some(tenant) = stored_id(tenant) else {
            return Ok(());
        };
        Entity::delete_many()
            .filter(Column::Slug.eq(slug))
            .filter(Column::TenantId.eq(tenant))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_reservations(&self, tenant: &str, current: &str) -> Result<(), DbErr> {
        let Some(tenant) = stored_id(tenant) else {
            return Ok(());
        };
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::RetainedAt.is_not_null())
            .filter(Column::Slug.ne(current))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_for_tenant(&self, tenant: &str) -> Result<(), DbErr> {
        let Some(tenant) = stored_id(tenant) else {
            return Ok(());
        };
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
