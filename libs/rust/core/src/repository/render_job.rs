use lorebay_storage::{Scope, ScopeKind};
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    QueryTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::render_job::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RenderJobRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> RenderJobRepository<'_, C> {
    pub async fn insert_pending(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        if rows.is_empty() {
            return Ok(());
        }
        Entity::insert_many(rows)
            .on_conflict(
                OnConflict::columns([Column::VersionId, Column::RenditionKind])
                    .do_nothing()
                    .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn for_version(&self, id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::VersionId.eq(id))
            .all(self.connection)
            .await
    }

    pub async fn recorded_locations_for_versions(
        &self,
        ids: &[Uuid],
    ) -> Result<Vec<String>, DbErr> {
        self.recorded_locations(Column::VersionId, ids).await
    }

    pub async fn recorded_locations_for_ids(&self, ids: &[Uuid]) -> Result<Vec<String>, DbErr> {
        self.recorded_locations(Column::Id, ids).await
    }

    /// The asked `locations` a recorded rendition holds.
    pub async fn recorded_among(&self, locations: &[String]) -> Result<Vec<String>, DbErr> {
        let mut held = Vec::new();
        for chunk in locations.chunks(super::RESULT_BATCH) {
            held.extend(
                Entity::find()
                    .select_only()
                    .column(Column::Location)
                    .filter(Column::State.eq("recorded"))
                    .filter(Column::Location.is_in(chunk))
                    .into_tuple::<String>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(held)
    }

    pub async fn delete_for_versions(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        for chunk in ids.chunks(super::RESULT_BATCH) {
            Entity::delete_many()
                .filter(Column::VersionId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn delete_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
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

    async fn recorded_locations(&self, by: Column, ids: &[Uuid]) -> Result<Vec<String>, DbErr> {
        let mut locations = Vec::new();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            locations.extend(
                Entity::find()
                    .select_only()
                    .column(Column::Location)
                    .filter(Column::State.eq("recorded"))
                    .filter(by.is_in(chunk.iter().copied()))
                    .into_tuple::<String>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(locations)
    }
}
