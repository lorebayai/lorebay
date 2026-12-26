use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::space_slug::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceSlugRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SpaceSlugRepository<'_, C> {
    pub async fn by_slug(&self, tenant: &str, slug: &str) -> Result<Option<Model>, DbErr> {
        let Some(tenant) = stored_id(tenant) else {
            return Ok(None);
        };
        Entity::find_by_id((tenant, slug.to_owned()))
            .one(self.connection)
            .await
    }

    pub async fn by_slugs(&self, tenant: &str, slugs: &[String]) -> Result<Vec<Model>, DbErr> {
        if slugs.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::Slug.is_in(slugs.iter().cloned()))
            .all(self.connection)
            .await
    }

    pub async fn current(&self, space: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(Column::RetainedAt.is_null())
            .one(self.connection)
            .await
    }

    pub async fn current_of(&self, spaces: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if spaces.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::RetainedAt.is_null())
            .all(self.connection)
            .await
    }

    /// Current slugs of `spaces` where `(tenant, sponsor, agent)` still holds an active membership.
    pub async fn current_of_agent_active(
        &self,
        spaces: &[Uuid],
        (tenant, sponsor, agent): (Uuid, Uuid, Uuid),
    ) -> Result<Vec<Model>, DbErr> {
        if spaces.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::RetainedAt.is_null())
            .filter(Column::SpaceId.in_subquery(super::agent_active_spaces(tenant, sponsor, agent)))
            .all(self.connection)
            .await
    }

    pub async fn claim(
        &self,
        tenant: &str,
        slug: &str,
        space: &str,
        now: i64,
    ) -> Result<u64, DbErr> {
        Entity::insert(ActiveModel {
            tenant_id: Set(require_stored_id(tenant)?),
            slug: Set(slug.to_owned()),
            space_id: Set(require_stored_id(space)?),
            retained_at: Set(None),
            created_at: Set(stored_time(now)?),
            updated_at: Set(stored_time(now)?),
        })
        .on_conflict(
            OnConflict::columns([Column::TenantId, Column::Slug])
                .update_columns([Column::SpaceId, Column::RetainedAt, Column::UpdatedAt])
                .action_and_where(
                    Expr::col((Entity, Column::SpaceId)).eq(require_stored_id(space)?),
                )
                .to_owned(),
        )
        .exec_without_returning(self.connection)
        .await
    }

    pub async fn delete_for_space(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::SpaceId.eq(id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn retire(&self, space: &str, keep: &str, now: i64) -> Result<u64, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::RetainedAt, Expr::value(stored_time(now)?))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(now)?))
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(Column::RetainedAt.is_null())
            .filter(Column::Slug.ne(keep))
            .exec(self.connection)
            .await?
            .rows_affected)
    }
}
