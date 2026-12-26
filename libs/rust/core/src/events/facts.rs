use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, StorageError, covering_tombstones};
use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect, Set, TryInsertResult,
};
use serde_json::{from_value, to_value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::Event;
use crate::entity::moment_fact::{ActiveModel, Column, Entity, Model};
use crate::entity::moment_fact_scope as fact_scope;

/// The fact key of a Host's words on the `member.removed` it caused; no object has this ID.
pub const HOST_WORDS_FACT: Uuid = Uuid::nil();
/// A hold's `until` is the moment it counts from plus this: retention releases the facts
/// `Settings::audit_kept` after that moment.
// Held facts store it, so changing it moves every existing hold.
pub const MOMENT_HOLD: Duration = Duration::from_secs(400 * 86_400);

/// Maps an audit/event target kind string to its owning storage scope kind.
pub(crate) fn target_scope_kind(kind: &str) -> ScopeKind {
    match kind {
        "account" => ScopeKind::Account,
        "export" => ScopeKind::Export,
        "file" => ScopeKind::File,
        "space" => ScopeKind::Space,
        "tenant" => ScopeKind::Tenant,
        _ => ScopeKind::Record,
    }
}

/// A tombstone read's `DbErr`, kept whole so a database timeout stays one.
pub(crate) fn tombstone_read_error(error: StorageError) -> DbErr {
    match error {
        StorageError::Other(source) => source
            .downcast::<DbErr>()
            .unwrap_or_else(|source| DbErr::Custom(format!("{source:#}"))),
        other => DbErr::Custom(other.to_string()),
    }
}

/// Who may read a moment's facts without current access to its objects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FactsReader {
    /// An audit reader of this tenant, authorized by the caller.
    /// Pass only authorized event IDs; owning scopes do not grant current object access.
    Audit { tenant_id: Uuid },
    /// A recipient: the account and the person IDs it holds or has held in any tenant,
    /// removed ones included.
    Recipient {
        account_id: Uuid,
        person_ids: Vec<Uuid>,
    },
}

/// A kept name and every space, record and file scope covering it, including its own.
/// Tenant and account roots are recorded on the fact and use an empty scope list.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FactName {
    pub name: String,
    pub scopes: Vec<Scope>,
}

/// The names a moment may show, kept beside its event until retention releases them.
/// A moment's facts are its only text; the event itself holds none.
/// Call before `EventLog::append` in the same write, so an in-write consumer's hold finds the row.
pub async fn keep_moment_facts(
    transaction: &DatabaseTransaction,
    event: &Event,
    names: &BTreeMap<Uuid, FactName>,
) -> Result<(), DbErr> {
    keep_moment_facts_batch(transaction, &[(event, names)]).await
}

/// Keeps non-erased names for all supplied moments before their events are appended.
pub(crate) async fn keep_moment_facts_batch(
    transaction: &DatabaseTransaction,
    facts: &[(&Event, &BTreeMap<Uuid, FactName>)],
) -> Result<(), DbErr> {
    let scopes = facts
        .iter()
        .filter(|(_, names)| !names.is_empty())
        .flat_map(|(event, names)| {
            root_scopes(event.tenant_id, event.account_id)
                .into_iter()
                .chain(names.values().flat_map(|name| name.scopes.iter().copied()))
        })
        .collect::<Vec<_>>();
    let covered = covered_tombstone_scopes(transaction, &scopes).await?;
    let mut kept = Vec::new();
    let mut rows = Vec::new();
    for (event, names) in facts {
        if root_scopes(event.tenant_id, event.account_id)
            .iter()
            .any(|scope| covered.contains(scope))
        {
            continue;
        }
        let names = names
            .iter()
            .filter(|(_, name)| !name.scopes.iter().any(|scope| covered.contains(scope)))
            .map(|(id, name)| (*id, name))
            .collect::<BTreeMap<_, _>>();
        if names.is_empty() {
            continue;
        }
        rows.push(fact_row(event, &names)?);
        kept.push((event.id, names));
    }
    let inserted = insert_fact_rows(transaction, &rows).await?;
    let mut scopes = Vec::new();
    for (id, names) in kept {
        if inserted.contains(&id) {
            scopes.extend(fact_scope_rows(id, &names)?);
        }
    }
    // Five bound columns per scope.
    for chunk in scopes.chunks(insert_parameters(transaction) / 5) {
        fact_scope::Entity::insert_many(chunk.iter().cloned())
            .exec(transaction)
            .await?;
    }
    Ok(())
}

/// Each requested moment's names the reader may read; others or erased scopes are omitted.
pub async fn moment_facts<C: ConnectionTrait>(
    db: &C,
    reader: &FactsReader,
    event_ids: &[Uuid],
) -> Result<HashMap<Uuid, BTreeMap<Uuid, String>>, DbErr> {
    let event_ids: Vec<Uuid> = event_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut facts = HashMap::new();
    for chunk in event_ids.chunks(READ_CHUNK) {
        let rows = Entity::find()
            .filter(Column::EventId.is_in(chunk.iter().copied()))
            .find_with_related(fact_scope::Entity)
            .all(db)
            .await?;
        let mut permitted = Vec::new();
        for (row, scopes) in rows {
            if permits(reader, &row)? {
                let names: BTreeMap<Uuid, String> =
                    from_value(row.names.clone()).map_err(json_error)?;
                permitted.push((row, names, scopes));
            }
        }
        filter_chunk_facts(db, permitted, &mut facts).await?;
    }
    Ok(facts)
}

/// Holds a moment's facts, as long as the longest `until` asked; see [`MOMENT_HOLD`].
pub async fn hold_moment_facts(
    transaction: &DatabaseTransaction,
    event_id: Uuid,
    until: DateTime<Utc>,
) -> Result<(), DbErr> {
    Entity::update_many()
        .col_expr(Column::HeldUntil, Expr::value(until.fixed_offset()))
        .col_expr(Column::UpdatedAt, Expr::value(Utc::now().fixed_offset()))
        .filter(Column::EventId.eq(event_id))
        .filter(
            Condition::any()
                .add(Column::HeldUntil.is_null())
                .add(Column::HeldUntil.lt(until.fixed_offset())),
        )
        .exec(transaction)
        .await?;
    Ok(())
}

pub(crate) async fn delete_moment_facts(
    transaction: &DatabaseTransaction,
    event_ids: &[Uuid],
) -> Result<u64, DbErr> {
    let event_ids: Vec<_> = event_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut deleted = 0;
    for chunk in event_ids.chunks(READ_CHUNK) {
        if transaction.get_database_backend() == DbBackend::Postgres {
            Entity::find()
                .select_only()
                .column(Column::EventId)
                .filter(Column::EventId.is_in(chunk.iter().copied()))
                .order_by_asc(Column::EventId)
                .lock_exclusive()
                .into_tuple::<Uuid>()
                .all(transaction)
                .await?;
        }
        fact_scope::Entity::delete_many()
            .filter(fact_scope::Column::EventId.is_in(chunk.iter().copied()))
            .exec(transaction)
            .await?;
        deleted += Entity::delete_many()
            .filter(Column::EventId.is_in(chunk.iter().copied()))
            .exec(transaction)
            .await?
            .rows_affected;
    }
    Ok(deleted)
}

pub(super) const READ_CHUNK: usize = 500;
// Postgres binds 65,535 parameters a statement, so a write's facts fit in fewer round trips.
const POSTGRES_INSERT_PARAMETERS: usize = 4_000;

/// SQLite may bind as few as 999 parameters a statement.
fn insert_parameters(transaction: &DatabaseTransaction) -> usize {
    match transaction.get_database_backend() {
        DbBackend::Postgres => POSTGRES_INSERT_PARAMETERS,
        _ => READ_CHUNK,
    }
}

fn fact_row(event: &Event, names: &BTreeMap<Uuid, &FactName>) -> Result<ActiveModel, DbErr> {
    let text = names
        .iter()
        .map(|(id, name)| (*id, &name.name))
        .collect::<BTreeMap<_, _>>();
    let mut recipients = event.recipients.clone();
    recipients.sort_unstable();
    recipients.dedup();
    let now = Utc::now().fixed_offset();
    Ok(ActiveModel {
        event_id: Set(event.id),
        tenant_id: Set(event.tenant_id),
        account_id: Set(event.account_id),
        recipients: Set(to_value(recipients).map_err(json_error)?),
        names: Set(to_value(text).map_err(json_error)?),
        held_until: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    })
}

async fn insert_fact_rows(
    transaction: &DatabaseTransaction,
    rows: &[ActiveModel],
) -> Result<BTreeSet<Uuid>, DbErr> {
    let mut inserted = BTreeSet::new();
    // Eight bound columns per fact.
    for chunk in rows.chunks(insert_parameters(transaction) / 8) {
        if let TryInsertResult::Inserted(rows) = Entity::insert_many(chunk.iter().cloned())
            .on_conflict(OnConflict::column(Column::EventId).do_nothing().to_owned())
            .try_insert()
            .exec_with_returning_many(transaction)
            .await?
        {
            inserted.extend(rows.into_iter().map(|row| row.event_id));
        }
    }
    Ok(inserted)
}

fn fact_scope_rows(
    event_id: Uuid,
    names: &BTreeMap<Uuid, &FactName>,
) -> Result<Vec<fact_scope::ActiveModel>, DbErr> {
    let mut scopes: BTreeMap<(&str, Uuid), BTreeSet<Uuid>> = BTreeMap::new();
    for (id, name) in names {
        for scope in &name.scopes {
            scopes
                .entry((scope.kind.as_str(), scope.id))
                .or_default()
                .insert(*id);
        }
    }
    let now = Utc::now().fixed_offset();
    scopes
        .into_iter()
        .map(|((kind, id), name_ids)| {
            Ok(fact_scope::ActiveModel {
                event_id: Set(event_id),
                scope_kind: Set(kind.to_owned()),
                scope_id: Set(id),
                name_ids: Set(to_value(name_ids).map_err(json_error)?),
                created_at: Set(now),
            })
        })
        .collect()
}

async fn filter_chunk_facts<C: ConnectionTrait>(
    db: &C,
    permitted: Vec<(Model, BTreeMap<Uuid, String>, Vec<fact_scope::Model>)>,
    out: &mut HashMap<Uuid, BTreeMap<Uuid, String>>,
) -> Result<(), DbErr> {
    if permitted.is_empty() {
        return Ok(());
    }
    let rows = permitted.iter().flat_map(|(_, _, scopes)| scopes);
    let mut scopes: Vec<_> = permitted
        .iter()
        .flat_map(|(row, _, _)| root_scopes(row.tenant_id, row.account_id))
        .collect();
    let mut by_event: HashMap<Uuid, Vec<(Scope, Vec<Uuid>)>> = HashMap::new();
    for row in rows {
        let kind = [ScopeKind::File, ScopeKind::Record, ScopeKind::Space]
            .into_iter()
            .find(|kind| kind.as_str() == row.scope_kind)
            .ok_or_else(|| DbErr::Custom("invalid moment fact scope kind".into()))?;
        let scope = Scope {
            kind,
            id: row.scope_id,
        };
        scopes.push(scope);
        by_event
            .entry(row.event_id)
            .or_default()
            .push((scope, from_value(row.name_ids.clone()).map_err(json_error)?));
    }
    let covered = covered_tombstone_scopes(db, &scopes).await?;
    for (row, mut names, _) in permitted {
        if root_scopes(row.tenant_id, row.account_id)
            .iter()
            .any(|s| covered.contains(s))
        {
            continue;
        }
        for (scope, ids) in by_event.remove(&row.event_id).unwrap_or_default() {
            if covered.contains(&scope) {
                for id in ids {
                    names.remove(&id);
                }
            }
        }
        if !names.is_empty() {
            out.insert(row.event_id, names);
        }
    }
    Ok(())
}

fn root_scopes(tenant_id: Option<Uuid>, account_id: Option<Uuid>) -> Vec<Scope> {
    tenant_id
        .map(|id| Scope {
            kind: ScopeKind::Tenant,
            id,
        })
        .into_iter()
        .chain(account_id.map(|id| Scope {
            kind: ScopeKind::Account,
            id,
        }))
        .collect()
}

async fn covered_tombstone_scopes<C: ConnectionTrait>(
    db: &C,
    scopes: &[Scope],
) -> Result<HashSet<Scope>, DbErr> {
    let mut scopes = scopes.to_vec();
    scopes.sort_unstable_by_key(|scope| (scope.kind.as_str(), scope.id));
    scopes.dedup();
    let mut covered = HashSet::new();
    for chunk in scopes.chunks(READ_CHUNK) {
        let tombstones = covering_tombstones(db, chunk)
            .await
            .map_err(tombstone_read_error)?;
        covered.extend(
            tombstones
                .into_iter()
                .filter(|t| matches!(t.cause, ErasureCause::Erasure | ErasureCause::Removal))
                .map(|t| t.scope),
        );
    }
    Ok(covered)
}

fn permits(reader: &FactsReader, row: &Model) -> Result<bool, DbErr> {
    match reader {
        FactsReader::Audit { tenant_id } => Ok(row.tenant_id == Some(*tenant_id)),
        FactsReader::Recipient {
            account_id,
            person_ids,
        } => {
            if row.account_id == Some(*account_id) {
                return Ok(true);
            }
            let recipients: Vec<Uuid> = from_value(row.recipients.clone()).map_err(json_error)?;
            Ok(recipients.iter().any(|id| person_ids.contains(id)))
        }
    }
}

pub(super) fn json_error(error: serde_json::Error) -> DbErr {
    DbErr::Json(error.to_string())
}
