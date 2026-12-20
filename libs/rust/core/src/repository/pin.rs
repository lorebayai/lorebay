use chrono::Utc;
use lorebay_storage::{ErasureCause, Scope, ScopeKind, StorageError, covering_tombstones};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, OnConflict, Query};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Set,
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
    pub async fn list_for_space(&self, space: Uuid) -> Result<Vec<pin::Model>, DbErr> {
        pin::Entity::find()
            .filter(pin::Column::SpaceId.eq(space))
            .order_by_asc(pin::Column::Place)
            .all(self.0)
            .await
    }

    pub async fn delete_for_file(&self, space: Uuid, id: Uuid) -> Result<(), DbErr> {
        use pin::Column::{TargetId, TargetKind};
        self.delete_matching(
            space,
            Expr::col(TargetId)
                .eq(id)
                .and(Expr::col(TargetKind).is_in(["file", "link"])),
        )
        .await
    }

    pub async fn delete_for_entry(&self, space: Uuid, id: Uuid) -> Result<(), DbErr> {
        use pin::Column::{TargetId, TargetKind};
        self.delete_matching(
            space,
            Expr::col(TargetId)
                .eq(id)
                .and(Expr::col(TargetKind).eq("entry")),
        )
        .await
    }

    pub async fn delete_for_outer(&self, space: Uuid, id: Uuid) -> Result<(), DbErr> {
        self.delete_matching(space, Expr::col(pin::Column::OuterId).eq(id))
            .await
    }

    pub async fn delete_matching(&self, space: Uuid, removing: Expr) -> Result<(), DbErr> {
        use pin::Column::{Place, SpaceId};

        let first = pin::Entity::find()
            .filter(SpaceId.eq(space))
            .filter(removing.clone())
            .order_by_asc(Place)
            .one(self.0)
            .await?;
        let Some(first) = first else {
            return Ok(());
        };
        let staged_above = self.stage_compaction(space, first.place, &removing).await?;
        pin::Entity::delete_many()
            .filter(SpaceId.eq(space))
            .filter(removing)
            .exec(self.0)
            .await?;
        if let Some(high) = staged_above {
            pin::Entity::update_many()
                .filter(SpaceId.eq(space))
                .filter(Place.gt(high))
                .col_expr(Place, Expr::col(Place).sub(high))
                .col_expr(pin::Column::UpdatedAt, Expr::val(Utc::now()))
                .exec(self.0)
                .await?;
        }
        Ok(())
    }

    async fn stage_compaction(
        &self,
        space: Uuid,
        first: i64,
        removing: &Expr,
    ) -> Result<Option<i64>, DbErr> {
        use pin::{
            Column::{Id, Place, SpaceId},
            Entity,
        };

        let high = Entity::find()
            .filter(SpaceId.eq(space))
            .order_by_desc(Place)
            .one(self.0)
            .await?
            .map_or(first, |pin| pin.place);
        if high == first {
            return Ok(None);
        }
        let removed = Alias::new("removed");
        let before = Query::select()
            .expr(Expr::col((removed.clone(), Id)).count())
            .from_as(Entity, removed.clone())
            .and_where(Expr::col((removed.clone(), SpaceId)).eq(space))
            .and_where(Expr::col((removed, Place)).lt(Expr::col((Entity, Place))))
            .and_where(removing.clone())
            .to_owned();
        // Keep the removed rows in place while counting gaps and stage survivors above the unique place range.
        let staged = Entity::update_many()
            .filter(SpaceId.eq(space))
            .filter(Place.gt(first))
            .filter(removing.clone().not())
            .col_expr(Place, Expr::col(Place).add(high).sub(Expr::from(before)))
            .exec(self.0)
            .await?;
        Ok((staged.rows_affected != 0).then_some(high))
    }
}
