use std::collections::BTreeMap;
use std::time::{Instant, SystemTime};

use anyhow::Context;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::Database;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_storage::{ReleaseError, Scope, ScopeKind, require_open_hold, restore_released_at};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde_json::json;
use uuid::Uuid;

use super::person_request_list::request_wire_kind;
use super::request_decide::{event_parts, open_request_spaces};
use super::stored::{stored_time, wire_time};
use super::tenants::lock_live_job_tenant;
use crate::entity::space_person_request;
use crate::repository::request_hold_episodes;
use crate::repository::{MemberRepository, PersonRepository, PersonRequestRepository};
use crate::{FactName, LibraryState, RequestSettings, SpaceEntry, Write};

/// Advisory lock key for the periodic request-reminder job.
pub const REQUEST_REMINDERS_LEASE: LeaseKey = LeaseKey::new(16);

/// Periodic Core job that records at most one `request.reminder_due` event per waiting request.
pub struct RequestRemindersJob;

impl Job for RequestRemindersJob {
    fn key(&self) -> &str {
        "core.add_request_reminders"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(REQUEST_REMINDERS_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, anyhow::Result<()>> {
        let tick = context.clone();
        let mut after = None;
        Box::pin(async move {
            let library = context
                .parts()
                .get::<LibraryState>()
                .ok_or_else(|| anyhow::anyhow!("Core state is missing"))?;
            every(
                context,
                library.settings().core.paces.request_reminders,
                async move || run_reminders_tick(&tick, &mut after).await,
            )
            .await
        })
    }
}

/// Scans the next candidate open request after `after` and records its one reminder if due.
pub async fn add_request_reminders(
    write: &mut Write<'_>,
    after: Option<Uuid>,
) -> anyhow::Result<Option<Uuid>> {
    write.begin_server_operation_as(crate::WriteOperation::AddRequestReminders)?;
    let now_ms = write.now_millis()?;
    let now = stored_time(now_ms)?.with_timezone(&Utc);
    let cutoff = now - chrono::Duration::from_std(write.request_settings().remind_after)?;
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let candidates = repo.reminder_candidates(after, cutoff).await?;
    let mut candidates = candidates.into_iter();
    let Some(candidate) = candidates.next() else {
        write.finish_without_record();
        return Ok(None);
    };
    let id = candidate.id;
    let next = candidates.next().map(|_| id);
    let row = if lock_live_job_tenant(write.transaction(), candidate.tenant_id).await? {
        repo.try_lock_reminder(id)
            .await?
            .filter(|row| row.space_id == candidate.space_id)
    } else {
        None
    };
    let Some(row) = row else {
        write.finish_without_record();
        return Ok(next);
    };
    if !open_reminder_spaces(write, &row).await? {
        return Ok(Some(id));
    }
    try_emit_reminder(write, row, (now_ms, now)).await?;
    Ok(Some(id))
}

async fn open_reminder_spaces(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
) -> anyhow::Result<bool> {
    match open_request_spaces(write, row, SpaceEntry::Job, None).await {
        Ok(()) => Ok(true),
        Err(crate::PersonRequestError::Access(
            crate::SpaceAccessError::Archived { .. }
            | crate::SpaceAccessError::Held { .. }
            | crate::SpaceAccessError::NotFound,
        )) => {
            write.finish_without_record();
            Ok(false)
        }
        Err(error) => Err(error.into()),
    }
}

async fn try_emit_reminder(
    write: &mut Write<'_>,
    row: space_person_request::Model,
    (now_ms, now): (i64, DateTime<Utc>),
) -> anyhow::Result<()> {
    let eligible = row.status == "pending"
        && row.reminded_at.is_none()
        && row.waits_on.is_some()
        && row.opened_by != row.waits_on;
    let db_now = write.pick_now().await?;
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let pending = repo.pending_ids_at(&[row.id], db_now).await?;
    if !eligible
        || pending.is_empty()
        || !is_reminder_due(write, &repo, &row, (now_ms, now)).await?
    {
        write.finish_without_record();
        return Ok(());
    }
    if due_at_release(write, &repo, &row).await? {
        let mut active = row.into_active_model();
        active.reminded_at = Set(Some(now.fixed_offset()));
        repo.update(active).await?;
        write.finish_without_record();
        return Ok(());
    }
    emit_reminder(write, row, now).await
}

async fn run_reminders_tick(tick: &JobContext, after: &mut Option<Uuid>) -> anyhow::Result<()> {
    let state = tick
        .parts()
        .get::<LibraryState>()
        .context("Core state is missing")?;
    let started = Instant::now();
    while !tick.is_stopping() && started.elapsed() < state.settings().core.paces.run_budget {
        *after = tick
            .step(state.run_write(async |w| add_request_reminders(w, *after).await))
            .await?;
        if after.is_none() {
            break;
        }
    }
    Ok(())
}

/// Marks every request reminder already due at `now` as made, emitting no event.
pub async fn mark_due_request_reminders(
    database: &Database,
    hold_id: Uuid,
    settings: &RequestSettings,
    now: SystemTime,
) -> anyhow::Result<u64> {
    let now_dt = DateTime::<Utc>::from(now);
    let now_ms = now_dt.timestamp_millis();
    let now = stored_time(now_ms)?.with_timezone(&Utc);
    let cutoff = now - chrono::Duration::from_std(settings.remind_after)?;
    let mut after = None;
    let mut marked = 0_u64;
    loop {
        let step = database
            .write(async |tx| -> Result<_, ReleaseError> {
                require_open_hold(tx, hold_id).await?;
                Ok(mark_next_due_reminder(tx, settings, after, (now_ms, now, cutoff)).await?)
            })
            .await?;
        let Some((next, did_mark)) = step else {
            break;
        };
        marked = marked.saturating_add(u64::from(did_mark));
        after = next;
        if after.is_none() {
            break;
        }
    }
    Ok(marked)
}

async fn mark_next_due_reminder(
    tx: &DatabaseTransaction,
    settings: &RequestSettings,
    after: Option<Uuid>,
    (now_ms, now, cutoff): (i64, DateTime<Utc>, DateTime<Utc>),
) -> Result<Option<(Option<Uuid>, bool)>, DbErr> {
    let repo = PersonRequestRepository::builder().connection(tx).build();
    let mut candidates = repo.reminder_candidates(after, cutoff).await?.into_iter();
    let Some(candidate) = candidates.next() else {
        return Ok(None);
    };
    let id = candidate.id;
    let next = candidates.next().map(|_| id);
    let eligible = candidate.status == "pending"
        && candidate.reminded_at.is_none()
        && candidate.waits_on.is_some()
        && candidate.opened_by != candidate.waits_on;
    let pending = repo.pending_ids_at(&[id], now).await?;
    let due = eligible
        && !pending.is_empty()
        && reminder_due_for(tx, &repo, &candidate, settings, (now_ms, now, None)).await?;
    if due {
        let mut active = candidate.into_active_model();
        active.reminded_at = Set(Some(now.fixed_offset()));
        repo.update(active).await?;
    }
    Ok(Some((next, due)))
}

async fn is_reminder_due(
    write: &Write<'_>,
    repo: &PersonRequestRepository<'_, DatabaseTransaction>,
    row: &space_person_request::Model,
    (now_ms, now): (i64, DateTime<Utc>),
) -> Result<bool, DbErr> {
    reminder_due_for(
        write.transaction(),
        repo,
        row,
        write.request_settings(),
        (now_ms, now, None),
    )
    .await
}

async fn due_at_release(
    write: &Write<'_>,
    repo: &PersonRequestRepository<'_, DatabaseTransaction>,
    row: &space_person_request::Model,
) -> Result<bool, DbErr> {
    let Some(released_at) = restore_released_at(write.transaction()).await? else {
        return Ok(false);
    };
    if row.created_at > released_at {
        return Ok(false);
    }
    let released_utc = released_at.to_utc();
    let released_ms = released_utc.timestamp_millis();
    reminder_due_for(
        write.transaction(),
        repo,
        row,
        write.request_settings(),
        (released_ms, released_utc, Some(released_utc)),
    )
    .await
}

async fn reminder_due_for(
    tx: &DatabaseTransaction,
    repo: &PersonRequestRepository<'_, DatabaseTransaction>,
    row: &space_person_request::Model,
    settings: &RequestSettings,
    (now_ms, now, through): (i64, DateTime<Utc>, Option<DateTime<Utc>>),
) -> Result<bool, DbErr> {
    let since = now - settings.typical_wait_history;
    let typical_wait_ms = repo
        .typical_wait_ms(
            row,
            (since, through),
            i64::from(settings.typical_wait_samples),
        )
        .await?
        .unwrap_or(settings.typical_wait_until_known.as_millis() as f64);
    let floor_ms = settings.remind_after.as_millis() as f64;
    let threshold_ms = (f64::from(settings.reminder_factor) * typical_wait_ms).max(floor_ms);
    let episodes = request_hold_episodes(tx, row).await?;
    let elapsed_ms = episodes.active_elapsed(wire_time(row.created_at), now_ms) as f64;
    Ok(elapsed_ms > threshold_ms)
}

async fn emit_reminder(
    write: &mut Write<'_>,
    row: space_person_request::Model,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let mut active = row.clone().into_active_model();
    active.reminded_at = Set(Some(now.fixed_offset()));
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;

    let (refs, mut metadata) = event_parts(&row, "pending");
    metadata.insert("kind".into(), json!(request_wire_kind(&row)));
    metadata.remove("before");
    metadata.remove("after");
    let fact_names = reminder_fact_names(write.transaction(), &row).await?;
    write.record_reminder_due(
        &row.tenant_id.to_string(),
        now,
        (refs, metadata),
        fact_names,
    );
    Ok(())
}

async fn reminder_fact_names(
    transaction: &DatabaseTransaction,
    row: &space_person_request::Model,
) -> Result<BTreeMap<Uuid, FactName>, DbErr> {
    let mut names = BTreeMap::new();
    let tenant_id = row.tenant_id.to_string();
    let person_id = row.requested_by.to_string();
    if let Some(person) = PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&tenant_id, &[person_id])
        .await?
        .into_iter()
        .next()
    {
        names.insert(
            row.requested_by,
            FactName {
                name: person.name,
                scopes: vec![Scope {
                    kind: ScopeKind::Record,
                    id: row.requested_by,
                }],
            },
        );
    }
    if let (Some(space_id), Some(agent_id)) = (row.space_id, row.requester_agent_id)
        && let Some(member) = MemberRepository::builder()
            .connection(transaction)
            .build()
            .by_agent(space_id, agent_id)
            .await?
        && let Some(name) = member.agent_name
    {
        names.insert(
            agent_id,
            FactName {
                name,
                scopes: vec![
                    Scope {
                        kind: ScopeKind::Space,
                        id: space_id,
                    },
                    Scope {
                        kind: ScopeKind::Record,
                        id: agent_id,
                    },
                ],
            },
        );
    }
    Ok(names)
}
