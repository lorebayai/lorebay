use std::collections::BTreeMap;
use std::slice::from_ref;
use std::time::Instant;

use anyhow::Context;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_storage::{Scope, ScopeKind, restore_released_at};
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
use crate::{FactName, LibraryState, SpaceEntry, Write};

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
    let candidates = repo.reminder_candidates(after, (cutoff, now)).await?;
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
    try_emit_reminder(write, row, now).await?;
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
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let eligible = row.status == "pending"
        && row.reminded_at.is_none()
        && row.waits_on.is_some()
        && (row.acknowledged_for.is_some() || row.opened_by != row.waits_on);
    let db_now = write.pick_now().await?;
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let reopened =
        super::goals::reopened_gates_for_rows(write.transaction(), from_ref(&row), db_now).await?;
    let pending = repo.pending_ids_at(&[row.id], db_now, &reopened).await?;
    if !eligible || pending.is_empty() {
        write.finish_without_record();
        return Ok(());
    }
    let (due, due_before_release) = reminder_status(write, &repo, &row, now).await?;
    if !due {
        write.finish_without_record();
        return Ok(());
    }
    if due_before_release {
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

async fn reminder_status(
    write: &Write<'_>,
    repo: &PersonRequestRepository<'_, DatabaseTransaction>,
    row: &space_person_request::Model,
    now: DateTime<Utc>,
) -> Result<(bool, bool), DbErr> {
    if let Some(by) = row.acknowledged_for {
        let by = by.with_timezone(&Utc);
        if by > now {
            return Ok((false, false));
        }
        let due_before_release =
            restore_released_at(write.transaction())
                .await?
                .is_some_and(|released_at| {
                    let released_at = released_at.to_utc();
                    released_at >= row.created_at.with_timezone(&Utc) && by <= released_at
                });
        return Ok((true, due_before_release));
    }
    let settings = write.request_settings();
    let since = now - settings.typical_wait_history;
    let typical_wait_ms = repo
        .typical_wait_ms(row, since, i64::from(settings.typical_wait_samples))
        .await?
        .unwrap_or(settings.typical_wait_until_known.as_millis() as f64);
    let floor_ms = settings.remind_after.as_millis() as f64;
    let threshold_ms = (f64::from(settings.reminder_factor) * typical_wait_ms).max(floor_ms);
    let tx = write.transaction();
    let episodes = request_hold_episodes(tx, row).await?;
    let created_ms = wire_time(row.created_at);
    let elapsed_ms = question_wait_ms(row.created_at, now, &episodes);
    if elapsed_ms <= threshold_ms {
        return Ok((false, false));
    }
    let due_before_release = restore_released_at(tx).await?.is_some_and(|released_at| {
        let released_at = released_at.to_utc();
        released_at.timestamp_millis() >= created_ms
            && question_wait_ms(row.created_at, released_at, &episodes) > threshold_ms
    });
    Ok((true, due_before_release))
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

pub(super) fn question_wait_ms(
    created_at: chrono::DateTime<chrono::FixedOffset>,
    now: DateTime<Utc>,
    episodes: &super::space_hold::HoldEpisodes,
) -> f64 {
    episodes.active_elapsed(wire_time(created_at), now.timestamp_millis()) as f64
}
