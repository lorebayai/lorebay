use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseTransaction};
use serde_json::Value;
use uuid::Uuid;

use super::space_rows_purge::{
    PURGE_STEPS, delete_batch, ids, purge_row_batches, purge_space_batch, remove_next_batch,
    require_deletion,
};
use crate::entity::agent_org_join;
use crate::entity::{
    agent_activity as activity, agent_arrival as arrival, agent_arrival_ack as ack,
    agent_arrival_counter as counter, space_hold as hold, space_person as person,
    space_person_request as request, space_request_assignment as assignment,
    space_request_hold as request_hold, space_tenant as tenant,
};
use crate::repository::{SpaceRepository, TenantSlugRepository};

/// Registers the purge of a deleted tenant's spaces and requests, then its people, slugs and row.
/// A Host whose purge function reads `space_tenant` or `space_person` names it to sort before `tenant.`.
pub fn tenant_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![Arc::new(TenantSpaceRows), Arc::new(TenantPeople)]
}

const PEOPLE_STEPS: usize = 7;
const UNSPACED_REQUEST_STEPS: usize = 5;

struct TenantSpaceRows;

impl PurgeFunction for TenantSpaceRows {
    fn name(&self) -> &'static str {
        "core.tenant_rows"
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Tenant
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async { Ok(Vec::new()) }.boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        purge_next_content(tx, request).boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async { Ok(()) }.boxed()
    }
}

struct TenantPeople;

impl PurgeFunction for TenantPeople {
    // Sorts last: every other purge function may still read the tenant and its people.
    fn name(&self) -> &'static str {
        "tenant.2_people"
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Tenant
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async { Ok(Vec::new()) }.boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        purge_row_batches(
            tx,
            request,
            ScopeKind::Tenant,
            PEOPLE_STEPS,
            move |step, limit| remove_people_batch(tx, request.scope.id, step, limit),
        )
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async { Ok(()) }.boxed()
    }
}

async fn purge_next_content(
    tx: &DatabaseTransaction,
    request: &PurgeRequest<'_>,
) -> Result<PurgeStep, StorageError> {
    if request.scope.kind != ScopeKind::Tenant || request.to.is_some() {
        return Err(StorageError::Corrupt);
    }
    require_deletion(tx, request.scope).await?;
    let cursor = request
        .from
        .map(|from| from.split_once(':').ok_or(StorageError::Corrupt))
        .transpose()?;
    let resume = |id: Uuid| {
        let named = cursor.filter(|(key, _)| *key == id.to_string());
        named.map(|(_, from)| from)
    };
    let spaces = SpaceRepository::builder().connection(tx).build();
    // `core.space_rows` can empty the same space first, so only finding no space ends the spaces.
    while let Some(space) = spaces
        .first_id_in(request.scope.id)
        .await
        .map_err(anyhow::Error::from)?
    {
        let remove = |step, limit| async move {
            Ok(purge_space_batch(tx, space, step, limit)
                .await
                .map_err(anyhow::Error::from)?)
        };
        if let Some(last_key) =
            remove_next_batch(resume(space), PURGE_STEPS, request.row_ceiling(), remove).await?
        {
            return Ok(PurgeStep {
                done: false,
                last_key: Some(format!("{space}:{last_key}")),
            });
        }
    }
    // A host approval request names no space, so it outlives the spaces.
    let id = request.scope.id;
    let remove = |step, limit| remove_unspaced_request_batch(tx, id, step, limit);
    let last_key = remove_next_batch(
        resume(id),
        UNSPACED_REQUEST_STEPS,
        request.row_ceiling(),
        remove,
    )
    .await?;
    Ok(PurgeStep {
        done: last_key.is_none(),
        last_key: last_key.map(|last_key| format!("{id}:{last_key}")),
    })
}

async fn remove_unspaced_request_batch(
    tx: &DatabaseTransaction,
    id: Uuid,
    step: usize,
    limit: u64,
) -> Result<u64, StorageError> {
    let requests = || {
        ids(
            request::Entity,
            request::Column::Id,
            request::Column::TenantId.eq(id),
        )
    };
    // The purge cursor persists these step numbers across restarts.
    let delete = match step {
        0 => delete_batch(arrival::Entity, arrival::Column::TenantId.eq(id), limit),
        1 => delete_batch(
            assignment::Entity,
            assignment::Column::RequestId.in_subquery(requests()),
            limit,
        ),
        2 => delete_batch(
            request_hold::Entity,
            request_hold::Column::RequestId.in_subquery(requests()),
            limit,
        ),
        3 => delete_batch(
            agent_org_join::Entity,
            agent_org_join::Column::TenantId.eq(id),
            limit,
        ),
        4 => delete_batch(request::Entity, request::Column::TenantId.eq(id), limit),
        _ => return Err(StorageError::Corrupt),
    };
    let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
    Ok(deleted.rows_affected())
}

// All but the people, slugs and tenant row are gone already, unless a restored backup returned them.
async fn remove_people_batch(
    tx: &DatabaseTransaction,
    id: Uuid,
    step: usize,
    limit: u64,
) -> Result<u64, StorageError> {
    // The purge cursor persists these step numbers across restarts.
    let delete = match step {
        0 => delete_batch(ack::Entity, ack::Column::TenantId.eq(id), limit),
        1 => delete_batch(counter::Entity, counter::Column::TenantId.eq(id), limit),
        2 => delete_batch(hold::Entity, hold::Column::TenantId.eq(id), limit),
        3 => delete_batch(activity::Entity, activity::Column::TenantId.eq(id), limit),
        4 => delete_batch(person::Entity, person::Column::TenantId.eq(id), limit),
        // A handful of rows, kept so that no other namespace gets the slugs.
        5 => {
            let slugs = TenantSlugRepository::builder().connection(tx).build();
            return Ok(slugs.forget_tenant(id).await.map_err(anyhow::Error::from)?);
        }
        6 => delete_batch(tenant::Entity, tenant::Column::Id.eq(id), limit),
        _ => return Err(StorageError::Corrupt),
    };
    let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
    Ok(deleted.rows_affected())
}
