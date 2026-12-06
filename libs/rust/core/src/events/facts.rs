use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter,
    Set,
};
use serde_json::{from_value, to_value};
use uuid::Uuid;

use super::Event;
use super::entity::moment_fact::{ActiveModel, Column, Entity, Model};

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
// TODO(#354): call from the write entry with each moment's names.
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

/// Each requested moment's names the reader may read; others are omitted.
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
        for row in rows {
            if permits(reader, &row)? {
                let names = from_value(row.names).map_err(json_error)?;
                facts.insert(row.event_id, names);
            }
        }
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

const READ_CHUNK: usize = 500;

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
