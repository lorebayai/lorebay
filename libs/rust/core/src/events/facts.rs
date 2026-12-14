use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter,
    QuerySelect, Set,
};
use serde_json::{Value, from_value, to_value};
use uuid::Uuid;

use super::entity::event::{Column as EventColumn, Entity as EventEntity};
use super::entity::moment_fact::{ActiveModel, Column, Entity, Model};
use super::{Actor, Event, Refs};
use crate::entity::space_agent_file;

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

/// Who may read a moment's facts without current access to its objects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FactsReader {
    /// An audit reader of this tenant, authorized by the caller.
    /// Facts record no space, so pass only event IDs of entries the audit log shows the reader.
    Audit { tenant_id: Uuid },
    /// A recipient: the account and the person IDs it holds or has held in any tenant,
    /// removed ones included.
    Recipient {
        account_id: Uuid,
        person_ids: Vec<Uuid>,
    },
}

/// The names a moment may show, kept beside its event until retention releases them.
/// A moment's facts are its only text; the event itself holds none.
/// Call before `EventLog::append` in the same write, so an in-write consumer's hold finds the row.
pub async fn keep_moment_facts(
    transaction: &DatabaseTransaction,
    event: &Event,
    names: &BTreeMap<Uuid, String>,
) -> Result<(), DbErr> {
    if names.is_empty() {
        return Ok(());
    }
    let mut recipients = event.recipients.clone();
    recipients.sort_unstable();
    recipients.dedup();
    let now = Utc::now().fixed_offset();
    let row = ActiveModel {
        event_id: Set(event.id),
        tenant_id: Set(event.tenant_id),
        account_id: Set(event.account_id),
        recipients: Set(to_value(recipients).map_err(json_error)?),
        names: Set(to_value(names).map_err(json_error)?),
        held_until: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    };
    Entity::insert(row)
        .on_conflict(OnConflict::column(Column::EventId).do_nothing().to_owned())
        .exec_without_returning(transaction)
        .await?;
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
            .all(db)
            .await?;
        let mut permitted = Vec::new();
        for row in rows {
            if permits(reader, &row)? {
                let names: BTreeMap<Uuid, String> =
                    from_value(row.names.clone()).map_err(json_error)?;
                permitted.push((row, names));
            }
        }
        filter_chunk_facts(db, permitted, &mut facts).await?;
    }
    Ok(facts)
}

/// Holds a moment's facts until `until`, as long as the longest hold asked.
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

pub(crate) fn push_fact_key_scopes(id: Uuid, scopes: &mut Vec<Scope>) {
    for kind in [
        ScopeKind::Record,
        ScopeKind::File,
        ScopeKind::Space,
        ScopeKind::Tenant,
        ScopeKind::Account,
    ] {
        scopes.push(Scope { kind, id });
    }
}

const READ_CHUNK: usize = 500;

struct EventMeta {
    account_id: Option<Uuid>,
    space_id: Option<Uuid>,
    refs: Refs,
    actor_person_id: Option<Uuid>,
    actor_agent_id: Option<Uuid>,
}

async fn filter_chunk_facts<C: ConnectionTrait>(
    db: &C,
    permitted: Vec<(Model, BTreeMap<Uuid, String>)>,
    out: &mut HashMap<Uuid, BTreeMap<Uuid, String>>,
) -> Result<(), DbErr> {
    if permitted.is_empty() {
        return Ok(());
    }
    let ev_ids: Vec<Uuid> = permitted.iter().map(|(row, _)| row.event_id).collect();
    let event_meta = load_event_meta(db, &ev_ids).await?;
    let file_parents = load_file_parents(db, &permitted, &event_meta).await?;
    let erased = load_erased_ids(db, &permitted, &event_meta, &file_parents).await?;
    for (row, mut names) in permitted {
        let meta = event_meta.get(&row.event_id);
        scrub_row_names(&row, meta, &file_parents, &erased, &mut names);
        if !names.is_empty() {
            out.insert(row.event_id, names);
        }
    }
    Ok(())
}

async fn load_event_meta<C: ConnectionTrait>(
    db: &C,
    event_ids: &[Uuid],
) -> Result<HashMap<Uuid, EventMeta>, DbErr> {
    type Row = (Uuid, Option<Uuid>, Option<Uuid>, Value, Option<Value>);
    let rows: Vec<Row> = EventEntity::find()
        .select_only()
        .columns([
            EventColumn::Id,
            EventColumn::AccountId,
            EventColumn::SpaceId,
            EventColumn::Refs,
            EventColumn::Actor,
        ])
        .filter(EventColumn::Id.is_in(event_ids.iter().copied()))
        .into_tuple()
        .all(db)
        .await?;
    let mut map = HashMap::with_capacity(rows.len());
    for (id, account_id, space_id, refs_json, actor_json) in rows {
        let refs: Refs = from_value(refs_json).map_err(json_error)?;
        let actor: Option<Actor> = actor_json.map(from_value).transpose().map_err(json_error)?;
        map.insert(
            id,
            EventMeta {
                account_id,
                space_id: space_id.or(refs.space_id),
                refs,
                actor_person_id: actor.as_ref().map(|a| a.person_id),
                actor_agent_id: actor.as_ref().and_then(|a| a.agent_id),
            },
        );
    }
    Ok(map)
}

async fn load_file_parents<C: ConnectionTrait>(
    db: &C,
    permitted: &[(Model, BTreeMap<Uuid, String>)],
    event_meta: &HashMap<Uuid, EventMeta>,
) -> Result<HashMap<Uuid, (Uuid, Uuid)>, DbErr> {
    let mut file_ids = BTreeSet::new();
    for (_, names) in permitted {
        file_ids.extend(names.keys().copied());
    }
    for meta in event_meta.values() {
        if let Some(record) = meta.refs.record.as_ref().filter(|r| r.kind == "file") {
            file_ids.insert(record.id);
        }
    }
    if file_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, Uuid, Uuid)> = space_agent_file::Entity::find()
        .select_only()
        .columns([
            space_agent_file::Column::Id,
            space_agent_file::Column::SpaceId,
            space_agent_file::Column::TaskId,
        ])
        .filter(space_agent_file::Column::Id.is_in(file_ids))
        .into_tuple()
        .all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, space_id, task_id)| (id, (space_id, task_id)))
        .collect())
}

async fn load_erased_ids<C: ConnectionTrait>(
    db: &C,
    permitted: &[(Model, BTreeMap<Uuid, String>)],
    event_meta: &HashMap<Uuid, EventMeta>,
    file_parents: &HashMap<Uuid, (Uuid, Uuid)>,
) -> Result<HashSet<Uuid>, DbErr> {
    let mut scopes = Vec::new();
    for (row, names) in permitted {
        scopes.extend(row.tenant_id.map(|id| Scope {
            kind: ScopeKind::Tenant,
            id,
        }));
        scopes.extend(row.account_id.map(|id| Scope {
            kind: ScopeKind::Account,
            id,
        }));
        for &id in names.keys() {
            push_fact_key_scopes(id, &mut scopes);
        }
        if let Some(meta) = event_meta.get(&row.event_id) {
            push_meta_scopes(meta, &mut scopes);
        }
    }
    for &(space_id, task_id) in file_parents.values() {
        scopes.push(Scope {
            kind: ScopeKind::Space,
            id: space_id,
        });
        scopes.push(Scope {
            kind: ScopeKind::Record,
            id: task_id,
        });
    }
    let tombstones = covering_tombstones(db, &scopes)
        .await
        .map_err(|error| DbErr::Custom(format!("{error:#}")))?;
    Ok(tombstones
        .into_iter()
        .filter(|tombstone| {
            matches!(
                tombstone.cause,
                ErasureCause::Erasure | ErasureCause::Removal
            )
        })
        .map(|tombstone| tombstone.scope.id)
        .collect())
}

fn push_meta_scopes(meta: &EventMeta, scopes: &mut Vec<Scope>) {
    if let Some(id) = meta.account_id {
        scopes.push(Scope {
            kind: ScopeKind::Account,
            id,
        });
    }
    if let Some(id) = meta.space_id {
        scopes.push(Scope {
            kind: ScopeKind::Space,
            id,
        });
    }
    if let Some(id) = meta.actor_person_id {
        scopes.push(Scope {
            kind: ScopeKind::Record,
            id,
        });
    }
    if let Some(id) = meta.actor_agent_id {
        scopes.push(Scope {
            kind: ScopeKind::Record,
            id,
        });
    }
    for reference in [&meta.refs.record, &meta.refs.outermost]
        .into_iter()
        .flatten()
    {
        scopes.push(Scope {
            kind: target_scope_kind(&reference.kind),
            id: reference.id,
        });
    }
}

fn scrub_row_names(
    row: &Model,
    meta: Option<&EventMeta>,
    file_parents: &HashMap<Uuid, (Uuid, Uuid)>,
    erased: &HashSet<Uuid>,
    names: &mut BTreeMap<Uuid, String>,
) {
    let root_erased = row.tenant_id.is_some_and(|id| erased.contains(&id))
        || row.account_id.is_some_and(|id| erased.contains(&id))
        || meta
            .and_then(|m| m.account_id)
            .is_some_and(|id| erased.contains(&id));
    if root_erased {
        names.clear();
        return;
    }
    let space_erased = meta
        .and_then(|m| m.space_id)
        .is_some_and(|id| erased.contains(&id));
    let outermost_erased = meta
        .and_then(|m| m.refs.outermost.as_ref())
        .is_some_and(|r| erased.contains(&r.id));
    let actor_person = meta.and_then(|m| m.actor_person_id);
    names.retain(|id, _| {
        if erased.contains(id) {
            return false;
        }
        if space_erased {
            return Some(*id) == row.tenant_id || Some(*id) == actor_person;
        }
        if outermost_erased && Some(*id) != row.tenant_id && Some(*id) != actor_person {
            let is_outermost_or_record = meta
                .and_then(|m| m.refs.record.as_ref())
                .is_some_and(|r| r.id == *id);
            if is_outermost_or_record {
                return false;
            }
        }
        !file_parents.get(id).is_some_and(|(space_id, task_id)| {
            erased.contains(space_id) || erased.contains(task_id)
        })
    });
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

fn json_error(error: serde_json::Error) -> DbErr {
    DbErr::Json(error.to_string())
}
