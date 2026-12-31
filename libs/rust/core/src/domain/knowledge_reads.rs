use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{Duration, NaiveDate};
use sea_orm::{DatabaseTransaction, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::KnowledgeError;
use super::key::{KeyKind, format_key};
use super::knowledge::readable_entries;
use super::request_decide::live_database_now;
use super::space_access::{READ_ROLES, check_space};
use super::stored::{require_stored_id, stored_time};
use crate::entity::{space_knowledge as entry, space_knowledge_read as read};
use crate::repository::{KnowledgeReadRepository, KnowledgeRepository, ReadKey, TaskRepository};
use crate::{CallTarget, Caller, LibraryState, OperationAccess, Write, WriteOperation};

/// Agent reads summary for one Knowledge entry over the configured reads window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentReadsSummary {
    pub reads: u64,
    pub tasks: u64,
    pub days: u32,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeDayReads {
    pub day: NaiveDate,
    pub reads: u64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeEntryReads {
    pub id: String,
    pub key: String,
    pub path: String,
    pub daily: Vec<KnowledgeDayReads>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeReads {
    pub days: u32,
    pub first_day: NaiveDate,
    pub last_day: NaiveDate,
    pub entries: Vec<KnowledgeEntryReads>,
}

/// Returns live, readable entries' agent reads per UTC day; agents are refused.
pub async fn read_knowledge_reads(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<KnowledgeReads, KnowledgeError> {
    state
        .run_read(
            caller,
            "get_knowledge_reads",
            CallTarget::Space(space),
            async |handle| {
                let access =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                caller.person()?;
                let tx = handle.transaction();
                let today = live_database_now(tx).await?.date_naive();
                let days = state.settings().core.knowledge_agent_reads_days.get();
                let cutoff = window_start_day(today, days);
                let rows = KnowledgeReadRepository::builder()
                    .connection(tx)
                    .build()
                    .agent_daily_reads_in_space(access.space.tenant_id, access.space.id, cutoff)
                    .await?;
                let mut result = KnowledgeReads {
                    days,
                    first_day: cutoff,
                    last_day: today,
                    entries: Vec::new(),
                };
                if rows.is_empty() {
                    return Ok(result);
                }
                let ids: HashSet<_> = rows.iter().map(|(id, _, _)| *id).collect();
                let mut live = KnowledgeRepository::builder()
                    .connection(tx)
                    .build()
                    .live_in_space(access.space.tenant_id, access.space.id)
                    .await?;
                live.retain(|entry| ids.contains(&entry.id));
                let readable = readable_entries(state, tx, Some(caller), live).await?;
                result.entries = daily_entry_reads(readable, rows);
                Ok(result)
            },
        )
        .await
}

/// Returns the inclusive first UTC day of an `N`-day window ending on `today_utc`.
pub(super) fn window_start_day(today_utc: NaiveDate, days: u32) -> NaiveDate {
    today_utc - Duration::days(i64::from(days.saturating_sub(1)))
}

/// Returns whether an entry created at `created_day` is old enough to be flagged Unused.
pub(super) fn is_unused_eligible(created_day: NaiveDate, today_utc: NaiveDate, days: u32) -> bool {
    created_day <= today_utc - Duration::days(i64::from(days))
}

/// Loads aggregated agent read counts for `entry_ids` inside the configured window.
pub(super) async fn load_agent_reads(
    tx: &DatabaseTransaction,
    (tenant_id, days): (Uuid, u32),
    entry_ids: &[Uuid],
    today_utc: NaiveDate,
) -> anyhow::Result<HashMap<Uuid, AgentReadsSummary>> {
    if entry_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let cutoff = window_start_day(today_utc, days);
    let rows = KnowledgeReadRepository::builder()
        .connection(tx)
        .build()
        .agent_reads_since(tenant_id, entry_ids, cutoff)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, counts)| {
            (
                id,
                AgentReadsSummary {
                    reads: counts.reads,
                    tasks: counts.tasks,
                    days,
                },
            )
        })
        .collect())
}

/// Best-effort side write recording that `caller` read live `entry_ids` today.
/// Failures (including archived or held spaces) are logged and never fail the read.
pub async fn record_knowledge_reads(
    state: &LibraryState,
    caller: &Caller,
    space_id: Uuid,
    entry_ids: &[Uuid],
) {
    let unique: Vec<Uuid> = entry_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if unique.is_empty() {
        return;
    }
    if let Err(error) = try_record_reads(state, caller, space_id, &unique).await {
        tracing::warn!(%error, %space_id, "failed to record Knowledge reads");
    }
}

fn daily_entry_reads(
    readable: Vec<entry::Model>,
    rows: Vec<(Uuid, NaiveDate, u64)>,
) -> Vec<KnowledgeEntryReads> {
    let mut daily = HashMap::<_, Vec<_>>::new();
    for (id, day, reads) in rows {
        daily
            .entry(id)
            .or_default()
            .push(KnowledgeDayReads { day, reads });
    }
    let mut entries: Vec<_> = readable
        .into_iter()
        .filter_map(|entry| {
            Some(KnowledgeEntryReads {
                id: entry.id.to_string(),
                key: format_key(KeyKind::Knowledge, entry.number),
                path: entry.path,
                daily: daily.remove(&entry.id)?,
            })
        })
        .collect();
    entries.sort_by_cached_key(|entry| {
        (
            Reverse(entry.daily.iter().map(|day| day.reads).sum::<u64>()),
            entry.path.clone(),
        )
    });
    entries
}

async fn try_record_reads(
    state: &LibraryState,
    caller: &Caller,
    space_id: Uuid,
    entry_ids: &[Uuid],
) -> Result<(), KnowledgeError> {
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let (reader_id, by_agent) = read_actor(caller)?;
    let missing = find_missing_today(
        state,
        caller,
        (tenant_id, space_id),
        (reader_id, by_agent),
        entry_ids,
    )
    .await?;
    let Some((day, task_key, to_insert)) = missing else {
        return Ok(());
    };
    state
        .run_retrying_write(async move |write| {
            insert_reads(
                write,
                caller,
                (tenant_id, space_id),
                (day, reader_id, task_key, by_agent),
                &to_insert,
            )
            .await
        })
        .await
}

fn read_actor(caller: &Caller) -> Result<(Uuid, bool), KnowledgeError> {
    if let Some(agent_id) = caller.agent_id() {
        Ok((agent_id, true))
    } else {
        Ok((require_stored_id(&caller.person_id)?, false))
    }
}

async fn find_missing_today(
    state: &LibraryState,
    caller: &Caller,
    (tenant_id, space_id): (Uuid, Uuid),
    (reader_id, by_agent): (Uuid, bool),
    entry_ids: &[Uuid],
) -> Result<Option<(NaiveDate, Uuid, Vec<Uuid>)>, KnowledgeError> {
    let space = space_id.to_string();
    state
        .run_read(
            caller,
            "get_knowledge",
            CallTarget::Space(&space),
            async |handle| {
                let tx = handle.transaction();
                let now = live_database_now(tx).await?;
                let day = now.date_naive();
                let task_key = if by_agent {
                    resolve_session_task_key(tx, caller, (space_id, reader_id)).await?
                } else {
                    Uuid::nil()
                };
                let existing = KnowledgeReadRepository::builder()
                    .connection(tx)
                    .build()
                    .existing_today(
                        tenant_id,
                        entry_ids,
                        ReadKey {
                            day,
                            reader_id,
                            task_key,
                        },
                    )
                    .await?;
                let missing: Vec<Uuid> = entry_ids
                    .iter()
                    .copied()
                    .filter(|id| !existing.contains(id))
                    .collect();
                if missing.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some((day, task_key, missing)))
                }
            },
        )
        .await
}

/// Attributes reads to the lowest held task ID in the caller's session, or nil if none is held.
async fn resolve_session_task_key(
    tx: &DatabaseTransaction,
    caller: &Caller,
    (space_id, agent_id): (Uuid, Uuid),
) -> Result<Uuid, KnowledgeError> {
    let Some(person_id) = Uuid::parse_str(&caller.person_id).ok() else {
        return Ok(Uuid::nil());
    };
    let Some((sign_in_id, session_key)) = caller.holding_session() else {
        return Ok(Uuid::nil());
    };
    let held = TaskRepository::builder()
        .connection(tx)
        .build()
        .held_by_session((space_id, person_id), agent_id, (sign_in_id, session_key))
        .await?;
    Ok(held
        .iter()
        .map(|row| row.id)
        .min()
        .unwrap_or_else(Uuid::nil))
}

async fn insert_reads(
    write: &mut Write<'_>,
    caller: &Caller,
    (tenant_id, space_id): (Uuid, Uuid),
    (day, reader_id, task_key, by_agent): (NaiveDate, Uuid, Uuid, bool),
    entry_ids: &[Uuid],
) -> Result<(), KnowledgeError> {
    write.begin_side_write(caller, WriteOperation::RecordKnowledgeReads)?;
    check_space(
        OperationAccess::Write(write),
        caller,
        &space_id.to_string(),
        READ_ROLES,
    )
    .await?;
    let created_at = stored_time(
        live_database_now(write.transaction())
            .await?
            .timestamp_millis(),
    )?;
    let models = entry_ids
        .iter()
        .copied()
        .map(|knowledge_id| read::ActiveModel {
            tenant_id: Set(tenant_id),
            space_id: Set(space_id),
            knowledge_id: Set(knowledge_id),
            day: Set(day),
            reader_id: Set(reader_id),
            task_key: Set(task_key),
            by_agent: Set(by_agent),
            created_at: Set(created_at),
        })
        .collect();
    KnowledgeReadRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_ignore_many(models)
        .await?;
    write.finish_without_record();
    Ok(())
}
