use std::cmp::{max, min};

use chrono::Utc;
use lorebay_storage::{ErasureCause, Scope, ScopeKind, StorageError, covering_tombstones};
use sea_orm::sea_query::{Alias, CaseStatement, Expr, ExprTrait, OnConflict, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr,
    EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set,
};
use uuid::Uuid;

use crate::SpaceAccessError;
use crate::entity::{space_pin as pin, space_pin_lock as lock};

pub(crate) struct PinLockRepository<'a>(pub &'a DatabaseTransaction);

impl PinLockRepository<'_> {
    pub async fn lock(&self, tenant: Uuid, space: Uuid) -> Result<(), SpaceAccessError> {
        self.check_live(tenant, space).await?;
        lock::Entity::insert(lock::ActiveModel {
            space_id: Set(space),
            tenant_id: Set(tenant),
            created_at: Set(Utc::now().into()),
        })
        .on_conflict(
            OnConflict::column(lock::Column::SpaceId)
                .do_nothing()
                .to_owned(),
        )
        .exec_without_returning(self.0)
        .await?;
        if !self.lock_existing(tenant, space).await? {
            return Err(SpaceAccessError::NotFound);
        }
        self.check_live(tenant, space).await
    }

    pub async fn lock_existing(&self, tenant: Uuid, space: Uuid) -> Result<bool, DbErr> {
        let mut query = lock::Entity::find_by_id(space).filter(lock::Column::TenantId.eq(tenant));
        if self.0.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        Ok(query.one(self.0).await?.is_some())
    }

    pub async fn scope_gone(&self, tenant: Uuid, space: Uuid) -> Result<bool, StorageError> {
        let scopes = [
            Scope {
                kind: ScopeKind::Tenant,
                id: tenant,
            },
            Scope {
                kind: ScopeKind::Space,
                id: space,
            },
        ];
        Ok(covering_tombstones(self.0, &scopes)
            .await?
            .iter()
            .any(|tombstone| tombstone.cause != ErasureCause::Removal))
    }

    async fn check_live(&self, tenant: Uuid, space: Uuid) -> Result<(), SpaceAccessError> {
        if self
            .scope_gone(tenant, space)
            .await
            .map_err(anyhow::Error::from)?
        {
            return Err(SpaceAccessError::NotFound);
        }
        Ok(())
    }
}

pub(crate) struct PinRepository<'a>(pub &'a DatabaseTransaction);

impl PinRepository<'_> {
    pub async fn at_version(
        &self,
        tenant: Uuid,
        space: Uuid,
        version: Uuid,
    ) -> Result<Vec<pin::Model>, DbErr> {
        pin::Entity::find()
            .filter(pin::Column::TenantId.eq(tenant))
            .filter(pin::Column::SpaceId.eq(space))
            .filter(pin::Column::VersionId.eq(version))
            .order_by_asc(pin::Column::Place)
            .all(self.0)
            .await
    }

    pub async fn by_target(
        &self,
        space: Uuid,
        kind: &str,
        target: Uuid,
    ) -> Result<Option<pin::Model>, DbErr> {
        pin::Entity::find()
            .filter(pin::Column::SpaceId.eq(space))
            .filter(pin::Column::TargetKind.eq(kind))
            .filter(pin::Column::TargetId.eq(target))
            .one(self.0)
            .await
    }

    pub async fn by_id(&self, space: Uuid, id: Uuid) -> Result<Option<pin::Model>, DbErr> {
        pin::Entity::find_by_id(id)
            .filter(pin::Column::SpaceId.eq(space))
            .one(self.0)
            .await
    }

    pub async fn insert(&self, model: pin::ActiveModel) -> Result<pin::Model, DbErr> {
        pin::Entity::insert(model).exec_with_returning(self.0).await
    }

    pub async fn update(&self, model: pin::ActiveModel) -> Result<pin::Model, DbErr> {
        model.update(self.0).await
    }

    pub async fn delete_and_compact(&self, row: &pin::Model) -> Result<(), DbErr> {
        self.delete_matching(
            (row.tenant_id, row.space_id),
            Expr::col(pin::Column::Id).eq(row.id),
        )
        .await
    }

    pub async fn ids_at_version(
        &self,
        scope: (Uuid, Uuid),
        version: Uuid,
        limit: u64,
    ) -> Result<Vec<Uuid>, DbErr> {
        use pin::Column::{Id, VersionId};

        pin::Entity::find()
            .filter(pin_space_condition(scope))
            .filter(VersionId.eq(version))
            .select_only()
            .column(Id)
            .order_by_asc(Id)
            .limit(limit)
            .into_tuple()
            .all(self.0)
            .await
    }

    pub async fn delete_for_entry(&self, scope: (Uuid, Uuid), id: Uuid) -> Result<(), DbErr> {
        use pin::Column::{TargetId, TargetKind};
        self.delete_matching(
            scope,
            Expr::col(TargetId)
                .eq(id)
                .and(Expr::col(TargetKind).eq("entry")),
        )
        .await
    }

    pub async fn delete_for_outer(&self, scope: (Uuid, Uuid), id: Uuid) -> Result<(), DbErr> {
        self.delete_matching(scope, Expr::col(pin::Column::OuterId).eq(id))
            .await
    }

    /// Keep `removing` unqualified so the compaction subquery matches its own rows.
    pub async fn delete_matching(&self, scope: (Uuid, Uuid), removing: Expr) -> Result<(), DbErr> {
        use pin::Column::Place;

        let in_space = pin_space_condition(scope);
        let first = pin::Entity::find()
            .filter(in_space.clone())
            .filter(removing.clone())
            .order_by_asc(Place)
            .one(self.0)
            .await?;
        let Some(first) = first else {
            return Ok(());
        };
        let staged_above = self.stage_compaction(scope, first.place, &removing).await?;
        pin::Entity::delete_many()
            .filter(in_space.clone())
            .filter(removing)
            .exec(self.0)
            .await?;
        if let Some(high) = staged_above {
            pin::Entity::update_many()
                .filter(in_space)
                .filter(Place.gt(high))
                .col_expr(Place, Expr::col(Place).sub(high))
                .col_expr(pin::Column::UpdatedAt, Expr::val(Utc::now()))
                .exec(self.0)
                .await?;
        }
        Ok(())
    }

    pub async fn purge_matching(&self, scope: (Uuid, Uuid), ids: &[Uuid]) -> Result<usize, DbErr> {
        use pin::Column::{Id, Place};

        const SHIFT_ROWS: i64 = 500;
        let Some(&first_id) = ids.first() else {
            return Ok(0);
        };
        let removing = Expr::col(Id).is_in(ids.iter().copied());
        let Some(first) = pin::Entity::find()
            .filter(pin_space_condition(scope))
            .filter(removing.clone())
            .order_by_asc(Place)
            .one(self.0)
            .await?
        else {
            return Ok(ids.len());
        };
        let high = self.max_place(scope).await?.unwrap_or(first.place);
        if high - first.place < SHIFT_ROWS {
            self.delete_matching(scope, removing).await?;
            return Ok(ids.len());
        }

        let Some(pin) = pin::Entity::find_by_id(first_id)
            .filter(pin_space_condition(scope))
            .one(self.0)
            .await?
        else {
            return Ok(1);
        };
        if high - pin.place < SHIFT_ROWS {
            self.delete_matching(scope, Expr::col(Id).eq(pin.id))
                .await?;
            return Ok(1);
        }
        // The tombstone hides this pin while it advances toward the tail across steps.
        self.shift_place(&pin, pin.place + SHIFT_ROWS - 1, high)
            .await?;
        Ok(0)
    }

    pub async fn max_place(&self, scope: (Uuid, Uuid)) -> Result<Option<i64>, DbErr> {
        use pin::Column::Place;
        pin::Entity::find()
            .filter(pin_space_condition(scope))
            .select_only()
            .column(Place)
            .order_by_desc(Place)
            .into_tuple()
            .one(self.0)
            .await
    }

    pub async fn move_place(&self, pin: &pin::Model, end: i64) -> Result<(), DbErr> {
        let high = self
            .max_place((pin.tenant_id, pin.space_id))
            .await?
            .unwrap_or(pin.place);
        self.shift_place(pin, end, high).await
    }

    async fn shift_place(&self, pin: &pin::Model, end: i64, high: i64) -> Result<(), DbErr> {
        use pin::Column::{Id, Place, UpdatedAt};
        let in_space = pin_space_condition((pin.tenant_id, pin.space_id));
        pin::Entity::update_many()
            .filter(in_space.clone())
            .filter(Place.between(min(pin.place, end), max(pin.place, end)))
            .col_expr(Place, Expr::col(Place).add(high))
            .exec(self.0)
            .await?;
        pin::Entity::update_many()
            .filter(in_space)
            .filter(Place.gt(high))
            .col_expr(
                Place,
                CaseStatement::new()
                    .case(Id.eq(pin.id), end)
                    .finally(Expr::col(Place).sub(if end > pin.place {
                        high + 1
                    } else {
                        high - 1
                    }))
                    .into(),
            )
            .col_expr(UpdatedAt, Expr::val(Utc::now()))
            .exec(self.0)
            .await?;
        Ok(())
    }

    async fn stage_compaction(
        &self,
        (tenant, space): (Uuid, Uuid),
        first: i64,
        removing: &Expr,
    ) -> Result<Option<i64>, DbErr> {
        use pin::{
            Column::{Id, Place, SpaceId, TenantId},
            Entity,
        };

        let high = self.max_place((tenant, space)).await?.unwrap_or(first);
        if high == first {
            return Ok(None);
        }
        let removed = Alias::new("removed");
        let before = Query::select()
            .expr(Expr::col((removed.clone(), Id)).count())
            .from_as(Entity, removed.clone())
            .and_where(Expr::col((removed.clone(), TenantId)).eq(tenant))
            .and_where(Expr::col((removed.clone(), SpaceId)).eq(space))
            .and_where(Expr::col((removed.clone(), Place)).gte(first))
            .and_where(Expr::col((removed, Place)).lt(Expr::col((Entity, Place))))
            .and_where(removing.clone())
            .to_owned();
        // Keep the removed rows in place while counting gaps and stage survivors above the unique place range.
        let staged = Entity::update_many()
            .filter(pin_space_condition((tenant, space)))
            .filter(Place.gt(first))
            .filter(removing.clone().not())
            .col_expr(Place, Expr::col(Place).add(high).sub(Expr::from(before)))
            .exec(self.0)
            .await?;
        Ok((staged.rows_affected != 0).then_some(high))
    }
}

fn pin_space_condition((tenant, space): (Uuid, Uuid)) -> Expr {
    use pin::Column::{SpaceId, TenantId};
    TenantId.eq(tenant).and(SpaceId.eq(space))
}
