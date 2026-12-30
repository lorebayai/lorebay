use std::slice::from_ref;
use std::time::Instant;

use anyhow::Context;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use sea_orm::{IntoActiveModel, Set};
use uuid::Uuid;

use super::health;
use super::pursuit::latest_row;
use crate::domain::space_state::open_job_space;
use crate::domain::tenants::lock_live_job_tenant;
use crate::entity::space_goal;
use crate::repository::GoalRepository;
use crate::{LibraryState, Write, WriteOperation};

/// Lease for the periodic goal-health job.
pub const CHANGE_GOAL_HEALTH_LEASE: LeaseKey = LeaseKey::new(21);

/// Re-derives time-dependent health for goals in open spaces.
pub struct ChangeGoalHealthJob;

impl Job for ChangeGoalHealthJob {
    fn key(&self) -> &str {
        "core.change_goal_health"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::Leased(CHANGE_GOAL_HEALTH_LEASE)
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
                library.settings().core.paces.goal_health,
                async move || run_tick(&tick, &mut after).await,
            )
            .await
        })
    }
}

/// Processes one due goal, returning its scanned position when another remains.
pub async fn change_goal_health(
    write: &mut Write<'_>,
    after: Option<(DateTime<Utc>, Uuid)>,
) -> anyhow::Result<Option<(DateTime<Utc>, Uuid)>> {
    write.begin_server_operation_as(WriteOperation::ChangeGoalHealth)?;
    let now = health::now(write)?;
    let candidates = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .health_candidates(
            now.fixed_offset(),
            after.map(|(at, id)| (at.fixed_offset(), id)),
        )
        .await?;
    let mut candidates = candidates.into_iter();
    let Some(candidate) = candidates.next() else {
        write.finish_without_record();
        return Ok(None);
    };
    let next = candidates.next().map(|_| {
        (
            candidate
                .health_due_at
                .map(|at| at.with_timezone(&Utc))
                .unwrap_or(now),
            candidate.id,
        )
    });
    if !lock_live_job_tenant(write.transaction(), candidate.tenant_id).await? {
        write.finish_without_record();
        return Ok(next);
    }
    let row = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .try_lock(candidate.id)
        .await?
        .filter(|row| row.space_id == candidate.space_id);
    let Some(row) = row else {
        write.finish_without_record();
        return Ok(next);
    };
    if !open_job_space(write, row.space_id).await? {
        write.finish_without_record();
        return Ok(next);
    }
    if refresh_health(write, row, now).await? {
        let before = candidate
            .health_due_at
            .map(|at| at.with_timezone(&Utc))
            .unwrap_or(now)
            - chrono::Duration::milliseconds(1);
        return Ok(Some((before, Uuid::nil())));
    }
    Ok(next)
}

async fn refresh_health(
    write: &mut Write<'_>,
    row: space_goal::Model,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let rest = super::requests::rest_until(write.transaction(), &[row.id], now)
        .await?
        .remove(&row.id);
    let period_changed = super::periods::advance(write, &row, now, rest).await?;
    let latest = latest_row(write, row.id).await?;
    let loaded = health::load_facts(write, from_ref(&row)).await?;
    let at = (now, write.task_settings().stalled_after);
    let derived = loaded.derive(&row, latest.as_ref(), at)?;
    let visible = row.health != derived.health() || row.health_rules != derived.rules_json();
    if !period_changed
        && !loaded.snapshot_due(row.id, now)
        && !visible
        && row.health_due_at == derived.due_at.map(|at| at.fixed_offset())
    {
        write.finish_without_record();
        return Ok(false);
    }
    let mut active = row.clone().into_active_model();
    if visible {
        derived.set(&mut active);
        active.revision = Set(row.revision + 1);
        active.updated_at = Set(now.fixed_offset());
    } else {
        active.health_due_at = Set(derived.due_at.map(|at| at.fixed_offset()));
    }
    let updated = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    super::update_reads::capture(write, &updated, now).await?;
    if row.health != derived.health() {
        health::record_change(
            write,
            WriteOperation::ChangeGoalHealth,
            &row,
            &updated.state,
            &derived,
        );
    } else {
        write.finish_without_record();
    }
    Ok(updated.health_due_at.is_some_and(|at| at <= now))
}

async fn run_tick(
    tick: &JobContext,
    after: &mut Option<(DateTime<Utc>, Uuid)>,
) -> anyhow::Result<()> {
    let state = tick
        .parts()
        .get::<LibraryState>()
        .context("Core state is missing")?;
    let started = Instant::now();
    while !tick.is_stopping() && started.elapsed() < state.settings().core.paces.run_budget {
        *after = tick
            .step(state.run_write(async |write| change_goal_health(write, *after).await))
            .await?;
        if after.is_none() {
            break;
        }
    }
    Ok(())
}
