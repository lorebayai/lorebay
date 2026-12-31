use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use lorebay_messages::message;
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones, guard_tombstones};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Set,
};
use uuid::Uuid;

use super::feed::FeedError;
use crate::entity::{member, seen_position as position};
use crate::repository::reader_spaces_within;
use crate::{Caller, CallerError, LibraryState, lock_tenant_for_write, messages};

pub(super) const PART: usize = 1_000;

pub(super) fn invalid_position() -> FeedError {
    FeedError::Invalid(
        "as_of",
        message!(messages, "core-validation-failed-seen-position"),
    )
}

/// Exact read membership survives reindexing and stays outside the mark request envelope.
#[derive(Default)]
pub(super) struct Coverage {
    positions: Vec<(Uuid, SpaceChanges)>,
}

type SpaceChanges = Vec<(Uuid, Vec<Uuid>)>;

impl Coverage {
    pub fn add(&mut self, spaces: SpaceChanges) -> Option<Uuid> {
        if spaces.iter().all(|(_, changes)| changes.is_empty()) {
            return None;
        }
        let id = Uuid::now_v7();
        self.positions.push((id, spaces));
        Some(id)
    }

    pub async fn store(
        self,
        state: &LibraryState,
        caller: &Caller,
        tenant: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), FeedError> {
        if self.positions.is_empty() {
            return Ok(());
        }
        let account = caller
            .account_id
            .as_deref()
            .map(str::parse::<Uuid>)
            .transpose()
            .map_err(anyhow::Error::from)?;
        state
            .run_write(async |write| {
                write.begin_server_operation()?;
                let tx = write.transaction();
                if let Some(account) = account {
                    state
                        .display_accounts()
                        .lock_display_account_in_transaction(tx, account)
                        .await??;
                }
                lock_tenant_for_write(tx, &caller.tenant_id).await?;
                let scopes = self.scopes(tenant, account);
                guard_tombstones(tx, scopes.iter().copied())
                    .await
                    .map_err(anyhow::Error::from)?;
                let mut erased_spaces = BTreeSet::new();
                for row in covering_tombstones(tx, &scopes)
                    .await
                    .map_err(anyhow::Error::from)?
                    .into_iter()
                    .filter(|row| row.cause != ErasureCause::Removal)
                {
                    match row.scope.kind {
                        ScopeKind::Account => return Err(CallerError::AccountDeleted.into()),
                        ScopeKind::Space => {
                            erased_spaces.insert(row.scope.id);
                        }
                        _ => return Err(FeedError::NotFound),
                    }
                }
                self.insert(tx, (tenant, account), now, &erased_spaces)
                    .await?;
                write.finish_without_record();
                Ok(())
            })
            .await
    }

    fn scopes(&self, tenant: Uuid, account: Option<Uuid>) -> Vec<Scope> {
        let spaces = self
            .positions
            .iter()
            .flat_map(|(_, spaces)| spaces.iter())
            .filter(|(_, changes)| !changes.is_empty())
            .map(|(space, _)| *space)
            .collect::<BTreeSet<_>>();
        spaces
            .into_iter()
            .map(|id| Scope {
                kind: ScopeKind::Space,
                id,
            })
            .chain([Scope {
                kind: ScopeKind::Tenant,
                id: tenant,
            }])
            .chain(account.map(|id| Scope {
                kind: ScopeKind::Account,
                id,
            }))
            .collect()
    }

    async fn insert(
        self,
        tx: &DatabaseTransaction,
        (tenant, account): (Uuid, Option<Uuid>),
        now: DateTime<Utc>,
        erased_spaces: &BTreeSet<Uuid>,
    ) -> Result<(), FeedError> {
        let mut rows = Vec::new();
        for (position, spaces) in self.positions {
            let header = position::ActiveModel {
                id: Set(position),
                position_id: Set(position),
                account_id: Set(account),
                tenant_id: Set(tenant),
                space_id: Set(None),
                created_at: Set(now.fixed_offset()),
                examined: Set(None),
                changes: Set(serde_json::Value::Null),
            };
            for (space, ids) in spaces {
                if erased_spaces.contains(&space) {
                    continue;
                }
                for ids in ids.chunks(PART) {
                    rows.push(position::ActiveModel {
                        id: Set(Uuid::now_v7()),
                        space_id: Set(Some(space)),
                        changes: Set(serde_json::to_value(ids).map_err(anyhow::Error::from)?),
                        ..header.clone()
                    });
                }
            }
            rows.push(header);
        }
        for rows in rows.chunks(PART) {
            position::Entity::insert_many(rows.iter().cloned())
                .exec_without_returning(tx)
                .await?;
        }
        Ok(())
    }
}

pub(super) struct CoveragePart {
    pub id: Uuid,
    pub space: Uuid,
    pub changes: Vec<Uuid>,
}

pub(super) async fn next_part(
    tx: &DatabaseTransaction,
    position: Uuid,
    tenant: Uuid,
    person: Uuid,
    token_space: Option<Uuid>,
) -> Result<Option<CoveragePart>, FeedError> {
    use position::Column as P;
    // The header serializes retries even when the host has no account row.
    let mut header = position::Entity::find_by_id(position).filter(P::TenantId.eq(tenant));
    if tx.get_database_backend() == DbBackend::Postgres {
        header = header.lock_exclusive();
    }
    let header = header.one(tx).await?.ok_or_else(invalid_position)?;
    let mut spaces = reader_spaces_within(person, token_space);
    spaces.and_where(member::Column::TenantId.eq(tenant));
    let mut query = position::Entity::find()
        .filter(P::PositionId.eq(position))
        .filter(P::SpaceId.in_subquery(spaces))
        .order_by_asc(P::Id);
    if let Some(after) = header.examined {
        query = query.filter(P::Id.gt(after));
    }
    let Some(row) = query.one(tx).await? else {
        return Ok(None);
    };
    Ok(Some(CoveragePart {
        id: row.id,
        space: row.space_id.ok_or_else(invalid_position)?,
        changes: serde_json::from_value(row.changes).map_err(anyhow::Error::from)?,
    }))
}

pub(super) async fn examined(
    tx: &DatabaseTransaction,
    position: Uuid,
    through: Option<Uuid>,
) -> Result<(), FeedError> {
    position::Entity::update(position::ActiveModel {
        id: Set(position),
        examined: Set(Some(through.unwrap_or(Uuid::from_u128(u128::MAX)))),
        ..Default::default()
    })
    .exec(tx)
    .await?;
    Ok(())
}
