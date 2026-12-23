use std::collections::HashSet;

use lorebay_storage::{Scope, ScopeKind};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::Query;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    QueryTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::preview_grant::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PreviewGrantRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> PreviewGrantRepository<'_, C> {
    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        Entity::insert_many(rows).exec(self.connection).await?;
        Ok(())
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_ids(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn renew_many(
        &self,
        tenant: Uuid,
        ids: &[Uuid],
        expires_at: DateTimeWithTimeZone,
        updated_at: DateTimeWithTimeZone,
    ) -> Result<HashSet<Uuid>, DbErr> {
        let rows = self
            .connection
            .query_all(
                Query::update()
                    .table(Entity)
                    .value(Column::ExpiresAt, expires_at)
                    .value(Column::UpdatedAt, updated_at)
                    .and_where(Column::TenantId.eq(tenant))
                    .and_where(Column::Id.is_in(ids.iter().copied()))
                    .returning_col(Column::Id),
            )
            .await?;
        rows.into_iter()
            .map(|row| row.try_get_by_index(0))
            .collect()
    }

    pub async fn ranged(
        &self,
        scope: &Scope,
        from: Option<Uuid>,
        to: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Uuid>, DbErr> {
        let column = match scope.kind {
            ScopeKind::Tenant => Column::TenantId,
            ScopeKind::Space => Column::SpaceId,
            ScopeKind::Record => Column::TaskId,
            ScopeKind::File => Column::FileId,
            ScopeKind::Version => Column::VersionId,
            ScopeKind::Account => Column::AccountId,
            _ => return Ok(Vec::new()),
        };
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(column.eq(scope.id))
            .apply_if(from, |query, id| query.filter(Column::Id.gt(id)))
            .apply_if(to, |query, id| query.filter(Column::Id.lte(id)))
            .order_by_asc(Column::Id)
            .limit(limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn delete_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
