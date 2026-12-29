use lorebay_storage::{Scope, ScopeKind};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{LockBehavior, LockType, OnConflict};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait, Order, QueryFilter,
    QueryOrder, QuerySelect, QueryTrait, Select, Set,
};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::outside_erased_scopes;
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

    pub async fn for_versions(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let unique = super::unique_uuids(ids);
        let mut rows = Vec::new();
        for chunk in unique.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::VersionId.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    /// The next claimable job of a converted `(file kind, rendition kind)` pair, `still` first,
    /// locked past other claimers.
    pub async fn claim(
        &self,
        pairs: &[(&str, &str)],
        skipped: &[Uuid],
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = pending(pairs)
            .filter(
                Condition::any()
                    .add(Column::ClaimedUntil.is_null())
                    .add(Column::ClaimedUntil.lt(now)),
            )
            .filter(Column::Id.is_not_in(skipped.iter().copied()))
            .order_by(Column::RenditionKind.eq("extract"), Order::Desc)
            .order_by(Column::RenditionKind.eq("still"), Order::Desc)
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .limit(1);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
        }
        query.one(self.connection).await
    }

    /// How many jobs of the pairs are pending, claimed or not, counted up to `limit`.
    pub async fn pending_count(&self, pairs: &[(&str, &str)], limit: u64) -> Result<usize, DbErr> {
        let ids = pending(pairs)
            .select_only()
            .column(Column::Id)
            .limit(limit)
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await?;
        Ok(ids.len())
    }

    /// The `(version, rendition kind)` of every job of the versions, whatever its tenant.
    pub async fn rendition_kinds(&self, versions: &[Uuid]) -> Result<Vec<(Uuid, String)>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::VersionId, Column::RenditionKind])
            .filter(Column::VersionId.is_in(versions.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn lock(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    pub async fn by_attempt(&self, attempt: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::AttemptId.eq(attempt))
            .one(self.connection)
            .await
    }

    pub async fn start_attempt(
        &self,
        job: &Model,
        (attempt, location, grant_hash): (Uuid, &str, String),
        (now, until): (DateTimeWithTimeZone, DateTimeWithTimeZone),
    ) -> Result<(), DbErr> {
        self.update(
            job.id,
            ActiveModel {
                attempts: Set(job.attempts + 1),
                attempt_id: Set(Some(attempt)),
                location: Set(Some(location.to_owned())),
                grant_hash: Set(Some(grant_hash)),
                claimed_until: Set(Some(until)),
                updated_at: Set(now),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn release(&self, id: Uuid, now: DateTimeWithTimeZone) -> Result<(), DbErr> {
        self.update(
            id,
            ActiveModel {
                claimed_until: Set(None),
                updated_at: Set(now),
                ..Default::default()
            },
        )
        .await
    }

    /// Takes the job's attempt back uncounted; the job can be claimed again from `until`.
    pub async fn hand_back(
        &self,
        job: &Model,
        (now, until): (DateTimeWithTimeZone, DateTimeWithTimeZone),
    ) -> Result<(), DbErr> {
        self.release_until(job.id, job.attempts - 1, (now, until))
            .await
    }

    /// Spaces a counted extract attempt until `until` while clearing its active claim fields.
    pub async fn space_attempt(
        &self,
        job: &Model,
        (now, until): (DateTimeWithTimeZone, DateTimeWithTimeZone),
    ) -> Result<(), DbErr> {
        self.release_until(job.id, job.attempts, (now, until)).await
    }

    async fn release_until(
        &self,
        id: Uuid,
        attempts: i16,
        (now, until): (DateTimeWithTimeZone, DateTimeWithTimeZone),
    ) -> Result<(), DbErr> {
        self.update(
            id,
            ActiveModel {
                attempts: Set(attempts),
                attempt_id: Set(None),
                location: Set(None),
                grant_hash: Set(None),
                claimed_until: Set(Some(until)),
                updated_at: Set(now),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn record(
        &self,
        id: Uuid,
        (size, parts, facts): (i64, i32, Value),
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        self.update(
            id,
            ActiveModel {
                state: Set("recorded".into()),
                recorded_at: Set(Some(now)),
                rendition_size: Set(Some(size)),
                parts: Set(Some(parts)),
                facts: Set(Some(facts)),
                claimed_until: Set(None),
                updated_at: Set(now),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn fail(
        &self,
        id: Uuid,
        reason: &str,
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        self.update(
            id,
            ActiveModel {
                state: Set("failed".into()),
                reason: Set(Some(reason.to_owned())),
                failed_at: Set(Some(now)),
                claimed_until: Set(None),
                updated_at: Set(now),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn recorded_locations_for_versions(
        &self,
        tenant: Uuid,
        ids: &[Uuid],
    ) -> Result<Vec<String>, DbErr> {
        self.recorded_locations(
            Column::VersionId,
            ids,
            Condition::all().add(Column::TenantId.eq(tenant)),
        )
        .await
    }

    pub async fn recorded_locations_for_ids(&self, ids: &[Uuid]) -> Result<Vec<String>, DbErr> {
        self.recorded_locations(Column::Id, ids, Condition::all())
            .await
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

    pub async fn delete_for_versions(&self, tenant: Uuid, ids: &[Uuid]) -> Result<(), DbErr> {
        for chunk in ids.chunks(super::RESULT_BATCH) {
            Entity::delete_many()
                .filter(Column::TenantId.eq(tenant))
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

    pub async fn delete_extract_for_version(
        &self,
        tenant: Uuid,
        version_id: Uuid,
    ) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::VersionId.eq(version_id))
            .filter(Column::RenditionKind.eq("extract"))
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
            ScopeKind::Record => Column::RecordId,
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

    async fn recorded_locations(
        &self,
        by: Column,
        ids: &[Uuid],
        scope: Condition,
    ) -> Result<Vec<String>, DbErr> {
        let mut locations = Vec::new();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            locations.extend(
                Entity::find()
                    .select_only()
                    .column(Column::Location)
                    .filter(scope.clone())
                    .filter(Column::State.eq("recorded"))
                    .filter(by.is_in(chunk.iter().copied()))
                    .into_tuple::<String>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(locations)
    }

    async fn update(&self, id: Uuid, row: ActiveModel) -> Result<(), DbErr> {
        Entity::update_many()
            .set(row)
            .filter(Column::Id.eq(id))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}

/// The pending jobs of the `(file kind, rendition kind)` pairs.
fn pending(pairs: &[(&str, &str)]) -> Select<Entity> {
    let converted = pairs
        .iter()
        .fold(Condition::any(), |any, &(file_kind, rendition_kind)| {
            any.add(
                Condition::all()
                    .add(Column::FileKind.eq(file_kind))
                    .add(Column::RenditionKind.eq(rendition_kind)),
            )
        });
    let query = Entity::find()
        .filter(Column::State.eq("pending"))
        .filter(converted);
    // An erased scope's jobs wait for their purge and must not hold back the others.
    outside_erased_scopes(
        query,
        [
            Column::TenantId,
            Column::SpaceId,
            Column::RecordId,
            Column::FileId,
            Column::VersionId,
        ],
    )
}
