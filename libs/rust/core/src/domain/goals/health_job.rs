use std::time::Instant;

use anyhow::Context;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use sea_orm::{IntoActiveModel, Set};
use serde_json::json;
use uuid::Uuid;

use super::confirmation::waiting_goals;
use super::health;
use super::pursuit::latest_row;
use crate::domain::space_state::open_job_space;
use crate::domain::tenants::lock_live_job_tenant;
use crate::entity::space_goal;
use crate::operation::object_refs;
use crate::repository::{GoalFindingRepository, GoalRepository, GoalTermsRepository};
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
    refresh_health(write, row, now).await?;
    Ok(next)
}

async fn refresh_health(
    write: &mut Write<'_>,
    row: space_goal::Model,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let terms = GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .at_version(row.id, row.terms_version)
        .await?
        .context("Missing goal terms")?;
    let latest = latest_row(write, row.id).await?;
    let standings = GoalFindingRepository::builder()
        .connection(write.transaction())
        .build()
        .states_at(&[(row.id, row.terms_version)])
        .await?;
    let waiting = waiting_goals(write, &[row.id]).await?.contains(&row.id);
    let pursuit = (latest.as_ref(), waiting);
    let at = (now, write.task_settings().stalled_after);
    let derived = health::for_goal(&row, &terms, pursuit, &standings, at);
    let visible = row.health != derived.health() || row.health_rules != derived.rules_json();
    if !visible && row.health_due_at == derived.due_at.map(|at| at.fixed_offset()) {
        write.finish_without_record();
        return Ok(());
    }
    let mut active = row.clone().into_active_model();
    if visible {
        derived.set(&mut active);
        active.revision = Set(row.revision + 1);
        active.updated_at = Set(now.fixed_offset());
    } else {
        active.health_due_at = Set(derived.due_at.map(|at| at.fixed_offset()));
    }
    GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    if row.health != derived.health() {
        write.record_metadata(
            WriteOperation::ChangeGoalHealth,
            &row.tenant_id.to_string(),
            vec![object_refs("goal", row.id, Some(row.space_id))],
            [
                ("from".into(), json!(row.health)),
                ("to".into(), json!(derived.health())),
            ]
            .into(),
        );
    } else {
        write.finish_without_record();
    }
    Ok(())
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
