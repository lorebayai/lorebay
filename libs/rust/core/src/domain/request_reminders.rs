use std::collections::BTreeMap;
use std::time::{Instant, SystemTime};

use anyhow::Context;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::Database;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_storage::{ReleaseError, Scope, ScopeKind, require_open_hold};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde_json::json;
use uuid::Uuid;

use super::person_request_list::{effective_requests, request_wire_kind};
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

/// Marks reminders due at `now` in bounded writes using effective hold outcomes and returns near-due IDs.
pub async fn mark_due_request_reminders(
    database: &Database,
    hold_id: Uuid,
    settings: &RequestSettings,
    (now, near_until): (SystemTime, SystemTime),
) -> anyhow::Result<Vec<(Uuid, SystemTime)>> {
    let now_ms = DateTime::<Utc>::from(now).timestamp_millis();
    let now = stored_time(now_ms)?.with_timezone(&Utc);
    let near_until = stored_time(DateTime::<Utc>::from(near_until).timestamp_millis())?
        .with_timezone(&Utc)
        .max(now);
    let cutoff = near_until - chrono::Duration::from_std(settings.remind_after)?;
    let mut after = None;
    let mut near_due = Vec::new();
    loop {
        let step = database
            .write(async |tx| -> Result<_, ReleaseError> {
                require_open_hold(tx, hold_id).await?;
                Ok(
                    mark_next_due_reminder(tx, settings, after, (now_ms, now, near_until, cutoff))
                        .await?,
                )
            })
            .await?;
        let Some((next, pending_due)) = step else {
            break;
        };
        if let Some(item) = pending_due {
            near_due.push(item);
        }
        after = next;
        if after.is_none() {
            break;
        }
    }
    Ok(near_due)
}

/// Sets `reminded_at` for already-computed reminder IDs inside the release commit transaction.
pub async fn mark_reminder_ids_in_tx(
    tx: &DatabaseTransaction,
    ids: &[Uuid],
    now: SystemTime,
) -> Result<u64, DbErr> {
    if ids.is_empty() {
        return Ok(0);
    }
    let now = stored_time(DateTime::<Utc>::from(now).timestamp_millis())?.with_timezone(&Utc);
    PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .mark_reminded_ids(ids, now)
        .await
}

async fn mark_next_due_reminder(
    tx: &DatabaseTransaction,
    settings: &RequestSettings,
    after: Option<Uuid>,
    (now_ms, now, near_until, cutoff): (i64, DateTime<Utc>, DateTime<Utc>, DateTime<Utc>),
) -> Result<Option<(Option<Uuid>, Option<(Uuid, SystemTime)>)>, DbErr> {
    let repo = PersonRequestRepository::builder().connection(tx).build();
    let mut candidates = repo
        .release_reminder_candidates(after, cutoff, now)
        .await?
        .into_iter();
    let Some(candidate) = candidates.next() else {
        return Ok(None);
    };
    let id = candidate.id;
    let next = candidates.next().map(|_| id);
    let Some(row) = effective_requests(tx, &[candidate], now)
        .await?
        .into_iter()
        .next()
    else {
        return Ok(Some((next, None)));
    };
    let eligible = row.status == "pending"
        && row.reminded_at.is_none()
        && row.waits_on.is_some()
        && row.opened_by != row.waits_on;
    if !eligible {
        return Ok(Some((next, None)));
    }
    let outcome = release_reminder_deadline(tx, &repo, &row, settings, (now_ms, now)).await?;
    match outcome {
        Some(due_at) if due_at <= now => {
            repo.mark_reminded_ids(&[id], now).await?;
            Ok(Some((next, None)))
        }
        Some(due_at) if due_at <= near_until => Ok(Some((next, Some((id, due_at.into()))))),
        _ => Ok(Some((next, None))),
    }
}

async fn release_reminder_deadline(
    tx: &DatabaseTransaction,
    repo: &PersonRequestRepository<'_, DatabaseTransaction>,
    row: &space_person_request::Model,
    settings: &RequestSettings,
    (now_ms, now): (i64, DateTime<Utc>),
) -> Result<Option<DateTime<Utc>>, DbErr> {
    let since = now - settings.typical_wait_history;
    let typical_wait_ms = repo
        .typical_wait_ms_at(row, (since, now), i64::from(settings.typical_wait_samples))
        .await?
        .unwrap_or(settings.typical_wait_until_known.as_millis() as f64);
    let floor_ms = settings.remind_after.as_millis() as f64;
    let threshold_ms = (f64::from(settings.reminder_factor) * typical_wait_ms).max(floor_ms);
    let episodes = request_hold_episodes(tx, row).await?;
    let elapsed_ms = episodes.active_elapsed(wire_time(row.created_at), now_ms) as f64;
    if elapsed_ms > threshold_ms {
        return Ok(Some(now));
    }
    let threshold = chrono::Duration::milliseconds(threshold_ms.ceil() as i64);
    Ok(episodes.add_active(row.created_at.to_utc(), threshold))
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
        (now_ms, now),
    )
    .await
}

async fn reminder_due_for(
    tx: &DatabaseTransaction,
    repo: &PersonRequestRepository<'_, DatabaseTransaction>,
    row: &space_person_request::Model,
    settings: &RequestSettings,
    (now_ms, now): (i64, DateTime<Utc>),
) -> Result<bool, DbErr> {
    let since = now - settings.typical_wait_history;
    let typical_wait_ms = repo
        .typical_wait_ms(row, since, i64::from(settings.typical_wait_samples))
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
