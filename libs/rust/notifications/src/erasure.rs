use std::collections::HashSet;

use lorebay_storage::{ErasureCause, Scope, ScopeKind, StorageError, covering_tombstones};
use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// The scopes one row sits in; a Personal-namespace row names the Personal namespace as its tenant.
#[derive(Clone, Copy, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = None, setter(into)))]
pub(crate) struct RowScopes {
    pub(crate) account_id: Option<Uuid>,
    pub(crate) outermost_id: Option<Uuid>,
    pub(crate) record_id: Option<Uuid>,
    pub(crate) space_id: Option<Uuid>,
    pub(crate) tenant_id: Option<Uuid>,
}

impl RowScopes {
    fn scopes(self) -> impl Iterator<Item = Scope> {
        let records = [self.record_id, self.outermost_id].into_iter().flatten();
        [
            self.tenant_id.map(|id| (ScopeKind::Tenant, id)),
            self.account_id.map(|id| (ScopeKind::Account, id)),
            self.space_id.map(|id| (ScopeKind::Space, id)),
        ]
        .into_iter()
        .flatten()
        // A record ref names a file or another record, and no ID repeats across kinds.
        .chain(records.flat_map(|id| [(ScopeKind::Record, id), (ScopeKind::File, id)]))
        .map(|(kind, id)| Scope { kind, id })
    }
}

/// The deleted scopes among the rows' scopes, read in the caller's write.
pub(crate) async fn deleted_scopes<C: ConnectionTrait>(
    db: &C,
    rows: &[RowScopes],
) -> Result<HashSet<Scope>, DbErr> {
    let scopes: HashSet<_> = rows.iter().flat_map(|row| row.scopes()).collect();
    let scopes: Vec<_> = scopes.into_iter().collect();
    let mut deleted = HashSet::new();
    // Each lookup binds one kind's IDs; 400 scopes stay below SQLite's 999 parameters.
    for chunk in scopes.chunks(400) {
        let tombstones = covering_tombstones(db, chunk).await.map_err(read_failure)?;
        // Removed and erased content keeps its rows; only a deletion's purge removes them.
        deleted.extend(
            tombstones
                .into_iter()
                .filter(|tombstone| tombstone.cause == ErasureCause::Deletion)
                .map(|tombstone| tombstone.scope),
        );
    }
    Ok(deleted)
}

pub(crate) fn is_deleted(row: RowScopes, deleted: &HashSet<Scope>) -> bool {
    row.scopes().any(|scope| deleted.contains(&scope))
}

pub(crate) fn read_failure(error: StorageError) -> DbErr {
    match error {
        // The write's retry loop classifies the database error, so keep it intact.
        StorageError::Other(source) => source
            .downcast::<DbErr>()
            .unwrap_or_else(|source| DbErr::Custom(format!("{source:#}"))),
        other => DbErr::Custom(other.to_string()),
    }
}
