use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRecord, ErasureRegistry, KeyRange, PurgeClass,
    PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError, erase,
    unjournaled_entries_for_tenant,
};
use sea_orm::sea_query::{Expr, LockType};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::entity::{
    member, space_person, space_personal_context as doc, space_personal_context_proposal as prop,
};

/// One private-context scope retired or declined by a personal-context erasure entry.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "tag", rename_all = "snake_case")]
pub enum PersonalContextScope {
    Owner {
        id: Uuid,
        tenant_id: Uuid,
        person_id: Uuid,
    },
    Proposal {
        id: Uuid,
        tenant_id: Uuid,
        space_id: Uuid,
    },
    Revision {
        id: Uuid,
        tenant_id: Uuid,
        space_id: Uuid,
        person_id: Uuid,
    },
}

/// Core's reserved purge and replay function for `personal_context` tombstones.
pub fn personal_context_purge_function() -> Arc<dyn PurgeFunction> {
    Arc::new(PersonalContextPurge)
}

/// Returns unjournaled Personal context owner erasure records scoped to `person_id` in `tenant_id`.
pub async fn unjournaled_person_personal_context_erasures<C: ConnectionTrait>(
    db: &C,
    tenant_id: Uuid,
    person_id: Uuid,
) -> Result<Vec<ErasureRecord>, StorageError> {
    let entries = unjournaled_entries_for_tenant(db, tenant_id, ScopeKind::PersonalContext).await?;
    Ok(entries
        .into_iter()
        .filter_map(|(record, parts)| {
            let part = parts.get(PERSONAL_CONTEXT_FUNCTION)?;
            let scopes: Vec<PersonalContextScope> = serde_json::from_value(part.clone()).ok()?;
            scopes
                .iter()
                .any(|scope| {
                    matches!(
                        *scope,
                        PersonalContextScope::Owner {
                            tenant_id: t,
                            person_id: p,
                            ..
                        } if t == tenant_id && p == person_id
                    )
                })
                .then_some(record)
        })
        .collect())
}

pub(crate) async fn erase_personal_context(
    tx: &DatabaseTransaction,
    registry: &ErasureRegistry,
    scopes: &[PersonalContextScope],
    class: PurgeClass,
) -> Result<ErasureRecord, StorageError> {
    let erasures: Vec<_> = scopes.iter().map(|scope| scope.erasure(class)).collect();
    let parts = ErasureParts::from([(
        PERSONAL_CONTEXT_FUNCTION.to_owned(),
        serde_json::to_value(scopes).map_err(anyhow::Error::from)?,
    )]);
    erase(tx, registry, &erasures, &parts).await
}

const DELETE_CHUNK: usize = 1_000;
const DOC_PREFIX: &str = "d/";
const PERSONAL_CONTEXT_FUNCTION: &str = "core.personal_context";
const PROPOSAL_PREFIX: &str = "p/";

struct PersonalContextPurge;

enum PurgeFrom {
    Documents(Option<Uuid>),
    Proposals(Option<Uuid>),
}

impl PersonalContextScope {
    fn id(self) -> Uuid {
        match self {
            Self::Owner { id, .. } | Self::Proposal { id, .. } | Self::Revision { id, .. } => id,
        }
    }

    fn erasure(self, class: PurgeClass) -> Erasure {
        let (tenant_id, space_id) = match self {
            Self::Owner { tenant_id, .. } => (tenant_id, None),
            Self::Proposal {
                tenant_id,
                space_id,
                ..
            }
            | Self::Revision {
                tenant_id,
                space_id,
                ..
            } => (tenant_id, Some(space_id)),
        };
        Erasure::builder()
            .scope(Scope {
                kind: ScopeKind::PersonalContext,
                id: self.id(),
            })
            .tenant_id(tenant_id)
            .space_id(space_id)
            .cause(ErasureCause::Erasure)
            .class(class)
            .build()
    }
}

impl PurgeFunction for PersonalContextPurge {
    fn name(&self) -> &'static str {
        PERSONAL_CONTEXT_FUNCTION
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::PersonalContext
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Erasure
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
        run_purge(tx, request).boxed()
    }

    fn replay<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        run_replay(tx, part).boxed()
    }
}

pub(super) async fn delete_tenant_personal_context(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
) -> Result<(), DbErr> {
    select_lock_delete::<doc::Entity>(
        tx,
        doc::Column::Id,
        Condition::all().add(doc::Column::TenantId.eq(tenant_id)),
        None,
        None,
    )
    .await?;
    select_lock_delete::<prop::Entity>(
        tx,
        prop::Column::Id,
        Condition::all().add(prop::Column::TenantId.eq(tenant_id)),
        None,
        None,
    )
    .await?;
    Ok(())
}

async fn run_purge(
    tx: &DatabaseTransaction,
    request: &PurgeRequest<'_>,
) -> Result<PurgeStep, StorageError> {
    let part = request.part.ok_or(StorageError::Corrupt)?;
    let scopes: Vec<PersonalContextScope> =
        serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
    let target = scopes
        .into_iter()
        .find(|scope| scope.id() == request.scope.id)
        .ok_or(StorageError::Corrupt)?;
    match target {
        PersonalContextScope::Proposal { id, tenant_id, .. } => {
            prop::Entity::delete_many()
                .filter(prop::Column::TenantId.eq(tenant_id))
                .filter(prop::Column::Id.eq(id))
                .exec(tx)
                .await
                .map_err(database_error)?;
            Ok(PurgeStep {
                done: true,
                last_key: None,
            })
        }
        PersonalContextScope::Owner {
            id,
            tenant_id,
            person_id,
        } => {
            let doc_filter = Condition::all()
                .add(doc::Column::TenantId.eq(tenant_id))
                .add(doc::Column::PersonId.eq(person_id))
                .add(doc::Column::ContextOwner.eq(id));
            let prop_filter = Condition::all()
                .add(prop::Column::TenantId.eq(tenant_id))
                .add(prop::Column::PersonId.eq(person_id))
                .add(prop::Column::ContextOwner.eq(id));
            purge_scoped_rows(tx, request, doc_filter, prop_filter).await
        }
        PersonalContextScope::Revision {
            id,
            tenant_id,
            space_id,
            person_id,
        } => {
            let doc_filter = Condition::all()
                .add(doc::Column::TenantId.eq(tenant_id))
                .add(doc::Column::SpaceId.eq(space_id))
                .add(doc::Column::PersonId.eq(person_id))
                .add(doc::Column::Revision.eq(id));
            let prop_filter = Condition::all()
                .add(prop::Column::TenantId.eq(tenant_id))
                .add(prop::Column::SpaceId.eq(space_id))
                .add(prop::Column::PersonId.eq(person_id))
                .add(prop::Column::Revision.eq(id));
            purge_scoped_rows(tx, request, doc_filter, prop_filter).await
        }
    }
}

async fn purge_scoped_rows(
    tx: &DatabaseTransaction,
    request: &PurgeRequest<'_>,
    doc_filter: Condition,
    prop_filter: Condition,
) -> Result<PurgeStep, StorageError> {
    let (proposal_after, budget) = match parse_from(request.from)? {
        PurgeFrom::Documents(after) => {
            let (deleted, last) = select_lock_delete::<doc::Entity>(
                tx,
                doc::Column::Id,
                doc_filter,
                after,
                Some(request.row_ceiling()),
            )
            .await
            .map_err(database_error)?;
            if deleted == request.row_ceiling() {
                return Ok(PurgeStep {
                    done: false,
                    last_key: last.map(|id| format!("{DOC_PREFIX}{id}")),
                });
            }
            (None, request.row_ceiling() - deleted)
        }
        PurgeFrom::Proposals(after) => (after, request.row_ceiling()),
    };
    let (deleted, last) = select_lock_delete::<prop::Entity>(
        tx,
        prop::Column::Id,
        prop_filter,
        proposal_after,
        Some(budget),
    )
    .await
    .map_err(database_error)?;
    if deleted == budget {
        return Ok(PurgeStep {
            done: false,
            last_key: last.map(|id| format!("{PROPOSAL_PREFIX}{id}")),
        });
    }
    Ok(PurgeStep {
        done: true,
        last_key: None,
    })
}

fn parse_from(from: Option<&str>) -> Result<PurgeFrom, StorageError> {
    let Some(from) = from else {
        return Ok(PurgeFrom::Documents(None));
    };
    if let Some(id) = from.strip_prefix(DOC_PREFIX) {
        let parsed = Uuid::parse_str(id).map_err(|_| StorageError::Corrupt)?;
        return Ok(PurgeFrom::Documents(Some(parsed)));
    }
    if let Some(id) = from.strip_prefix(PROPOSAL_PREFIX) {
        let parsed = Uuid::parse_str(id).map_err(|_| StorageError::Corrupt)?;
        return Ok(PurgeFrom::Proposals(Some(parsed)));
    }
    Err(StorageError::Corrupt)
}

async fn select_lock_delete<E>(
    tx: &DatabaseTransaction,
    id_col: E::Column,
    filter: Condition,
    after: Option<Uuid>,
    limit: Option<u64>,
) -> Result<(u64, Option<Uuid>), DbErr>
where
    E: EntityTrait,
    E::Column: ColumnTrait + Copy,
{
    let mut query = E::find()
        .select_only()
        .column(id_col)
        .filter(filter.clone())
        .order_by_asc(id_col);
    if let Some(after) = after {
        query = query.filter(id_col.gt(after));
    }
    if let Some(limit) = limit {
        query = query.limit(limit);
    }
    if tx.get_database_backend() == DbBackend::Postgres {
        query = query.lock_exclusive();
    }
    let ids: Vec<Uuid> = query.into_tuple().all(tx).await?;
    let Some(last) = ids.last().copied() else {
        return Ok((0, None));
    };
    let mut deleted = 0_u64;
    for chunk in ids.chunks(DELETE_CHUNK) {
        let result = E::delete_many()
            .filter(filter.clone())
            .filter(id_col.is_in(chunk.iter().copied()))
            .exec(tx)
            .await?;
        deleted += result.rows_affected;
    }
    Ok((deleted, Some(last)))
}

async fn run_replay(tx: &DatabaseTransaction, part: &Value) -> Result<(), StorageError> {
    let scopes: Vec<PersonalContextScope> =
        serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
    let mut owners = Vec::new();
    let mut revisions = Vec::new();
    let mut proposals = Vec::new();
    for scope in scopes {
        match scope {
            PersonalContextScope::Owner {
                id,
                tenant_id,
                person_id,
            } => owners.push((person_id, tenant_id, id)),
            PersonalContextScope::Revision {
                id,
                tenant_id,
                space_id,
                person_id,
            } => revisions.push((tenant_id, space_id, person_id, id)),
            PersonalContextScope::Proposal { id, tenant_id, .. } => {
                proposals.push((tenant_id, id));
            }
        }
    }
    replay_owners(tx, owners).await?;
    replay_revisions(tx, revisions).await?;
    replay_proposals(tx, proposals).await
}

async fn replay_owners(
    tx: &DatabaseTransaction,
    mut owners: Vec<(Uuid, Uuid, Uuid)>,
) -> Result<(), StorageError> {
    owners.sort_unstable();
    owners.dedup();
    // Each retired owner row rotates independently to its own fresh UUIDv7.
    for (person_id, tenant_id, owner) in owners {
        space_person::Entity::update_many()
            .filter(space_person::Column::TenantId.eq(tenant_id))
            .filter(space_person::Column::Id.eq(person_id))
            .filter(space_person::Column::ContextOwner.eq(owner))
            .col_expr(
                space_person::Column::ContextOwner,
                Expr::val(Uuid::now_v7()),
            )
            .exec(tx)
            .await
            .map_err(database_error)?;
    }
    Ok(())
}

async fn replay_revisions(
    tx: &DatabaseTransaction,
    mut revisions: Vec<(Uuid, Uuid, Uuid, Uuid)>,
) -> Result<(), StorageError> {
    if revisions.is_empty() {
        return Ok(());
    }
    revisions.sort_unstable();
    revisions.dedup();
    let branches = revisions.into_iter().fold(
        Condition::any(),
        |any, (tenant_id, space_id, person_id, revision)| {
            any.add(
                Condition::all()
                    .add(member::Column::TenantId.eq(tenant_id))
                    .add(member::Column::SpaceId.eq(space_id))
                    .add(member::Column::AccountId.eq(person_id))
                    .add(member::Column::ContextRevision.eq(revision)),
            )
        },
    );
    let mut query = member::Entity::find()
        .select_only()
        .columns([member::Column::Id, member::Column::TenantId])
        .filter(member::Column::AgentId.is_null())
        .filter(branches)
        .order_by_asc(member::Column::Id);
    if tx.get_database_backend() == DbBackend::Postgres {
        query = query.lock(LockType::NoKeyUpdate);
    }
    let locked: Vec<(Uuid, Uuid)> = query.into_tuple().all(tx).await.map_err(database_error)?;
    if locked.is_empty() {
        return Ok(());
    }
    // Each retired membership revision rotates independently to its own fresh UUIDv7 without touching shared member timestamps.
    for (member_id, tenant_id) in locked {
        member::Entity::update_many()
            .filter(member::Column::TenantId.eq(tenant_id))
            .filter(member::Column::Id.eq(member_id))
            .col_expr(member::Column::ContextRevision, Expr::val(Uuid::now_v7()))
            .exec(tx)
            .await
            .map_err(database_error)?;
    }
    Ok(())
}

async fn replay_proposals(
    tx: &DatabaseTransaction,
    mut proposals: Vec<(Uuid, Uuid)>,
) -> Result<(), StorageError> {
    if proposals.is_empty() {
        return Ok(());
    }
    proposals.sort_unstable();
    proposals.dedup();
    let filter = proposals
        .into_iter()
        .fold(Condition::any(), |any, (tenant_id, id)| {
            any.add(
                Condition::all()
                    .add(prop::Column::TenantId.eq(tenant_id))
                    .add(prop::Column::Id.eq(id)),
            )
        });
    select_lock_delete::<prop::Entity>(tx, prop::Column::Id, filter, None, None)
        .await
        .map_err(database_error)?;
    Ok(())
}

async fn exists_in<E: EntityTrait>(
    tx: &DatabaseTransaction,
    id_col: E::Column,
    filter: Condition,
) -> Result<bool, DbErr>
where
    E::Column: ColumnTrait,
{
    Ok(E::find()
        .select_only()
        .column(id_col)
        .filter(filter)
        .limit(1)
        .into_tuple::<Uuid>()
        .one(tx)
        .await?
        .is_some())
}

/// Checks in O(1) via `(tenant_id, context_owner, id)` whether an owner still has private rows.
pub(crate) async fn has_owner_private_rows(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    context_owner: Uuid,
) -> Result<bool, DbErr> {
    let doc_filter = Condition::all()
        .add(doc::Column::TenantId.eq(tenant_id))
        .add(doc::Column::ContextOwner.eq(context_owner));
    if exists_in::<doc::Entity>(tx, doc::Column::Id, doc_filter).await? {
        return Ok(true);
    }
    let prop_filter = Condition::all()
        .add(prop::Column::TenantId.eq(tenant_id))
        .add(prop::Column::ContextOwner.eq(context_owner));
    exists_in::<prop::Entity>(tx, prop::Column::Id, prop_filter).await
}

/// Checks whether the departing membership revision has any personal context document or proposals.
pub(crate) async fn has_revision_private_rows(
    tx: &DatabaseTransaction,
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    revision: Uuid,
) -> Result<bool, DbErr> {
    let doc_filter = revision_doc_filter((tenant_id, space_id, person_id), revision);
    if exists_in::<doc::Entity>(tx, doc::Column::Id, doc_filter).await? {
        return Ok(true);
    }
    let prop_filter = revision_prop_filter((tenant_id, space_id, person_id), revision);
    exists_in::<prop::Entity>(tx, prop::Column::Id, prop_filter).await
}

/// Deletes the single-space document and proposals belonging to `revision`, returning removed row count.
pub(crate) async fn delete_revision_private_rows(
    tx: &DatabaseTransaction,
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    revision: Uuid,
) -> Result<u64, DbErr> {
    let docs = doc::Entity::delete_many()
        .filter(revision_doc_filter(
            (tenant_id, space_id, person_id),
            revision,
        ))
        .exec(tx)
        .await?;
    let props = prop::Entity::delete_many()
        .filter(revision_prop_filter(
            (tenant_id, space_id, person_id),
            revision,
        ))
        .exec(tx)
        .await?;
    Ok(docs.rows_affected + props.rows_affected)
}

/// Deletes one declined or approved private proposal row by `(tenant_id, id)`.
pub(crate) async fn delete_proposal_row(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<u64, DbErr> {
    let result = prop::Entity::delete_many()
        .filter(prop::Column::TenantId.eq(tenant_id))
        .filter(prop::Column::Id.eq(id))
        .exec(tx)
        .await?;
    Ok(result.rows_affected)
}

fn revision_doc_filter(
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    revision: Uuid,
) -> Condition {
    Condition::all()
        .add(doc::Column::TenantId.eq(tenant_id))
        .add(doc::Column::SpaceId.eq(space_id))
        .add(doc::Column::PersonId.eq(person_id))
        .add(doc::Column::Revision.eq(revision))
}

fn revision_prop_filter(
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    revision: Uuid,
) -> Condition {
    Condition::all()
        .add(prop::Column::TenantId.eq(tenant_id))
        .add(prop::Column::SpaceId.eq(space_id))
        .add(prop::Column::PersonId.eq(person_id))
        .add(prop::Column::Revision.eq(revision))
}

fn database_error(error: DbErr) -> StorageError {
    StorageError::Other(error.into())
}
