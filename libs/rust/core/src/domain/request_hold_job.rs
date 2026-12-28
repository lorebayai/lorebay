use super::stored::stored_time;
use std::collections::BTreeSet;
use std::time::Instant;

use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};

use super::request_decide::{
    HoldAction, live_database_now, lock_request_in_tenant, lock_request_with,
    settle_or_take_back_hold,
};
use super::space_state::{carry_request, open_job_space};
use super::tenants::lock_live_job_tenant;
use crate::entity::{space_person_request, space_request_hold};
use crate::repository::{MemberRepository, PersonRequestRepository, RequestHoldRepository};
use crate::{LibraryState, PersonRequestError, Write, WriteOperation};

pub const SETTLE_HELD_DECISIONS_LEASE: LeaseKey = LeaseKey::new(13);

pub struct SettleHeldDecisionsJob;

impl Job for SettleHeldDecisionsJob {
    fn key(&self) -> &str {
        "core.settle_held_decisions"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::Leased(SETTLE_HELD_DECISIONS_LEASE)
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, anyhow::Result<()>> {
        let tick = context.clone();
        Box::pin(async move {
            let library = context
                .parts()
                .get::<LibraryState>()
                .ok_or_else(|| anyhow::anyhow!("Core state is missing"))?;
            every(
                context,
                library.settings().core.paces.held_answers,
                async move || run_held_decisions_tick(&tick).await,
            )
            .await
        })
    }
}

async fn run_held_decisions_tick(tick: &JobContext) -> anyhow::Result<()> {
    let state = tick
        .parts()
        .get::<LibraryState>()
        .ok_or_else(|| anyhow::anyhow!("Core state is missing"))?;
    let started = Instant::now();
    let mut after = None;
    while !tick.is_stopping() && started.elapsed() < state.settings().core.paces.run_budget {
        let candidate = tick
            .step(state.run_server_read(async |handle| {
                let tx = handle.transaction();
                let now = live_database_now(tx).await?;
                Ok::<_, anyhow::Error>(
                    RequestHoldRepository::builder()
                        .connection(tx)
                        .build()
                        .due(now, after, state.settings().core.lapse_batch)
                        .await?,
                )
            }))
            .await?;
        let Some((deadline, hold)) = candidate else {
            break;
        };
        let position = (deadline, hold.id);
        if !tick
            .step(state.run_write(async |write| settle_next(write, hold).await))
            .await?
        {
            after = Some(position);
        }
    }
    Ok(())
}

async fn settle_next(
    write: &mut Write<'_>,
    hold: space_request_hold::Model,
) -> anyhow::Result<bool> {
    write.begin_server_operation_as(if hold.kind == "not_me" {
        WriteOperation::NotMeRequest
    } else {
        WriteOperation::AnswerRequest
    })?;
    if lock_live_job_tenant(write.transaction(), hold.tenant_id).await? {
        return settle_hold(write, hold).await;
    }
    write.finish_without_record();
    Ok(false)
}

/// Locks a held decision's request, after its space and entry when settling writes them.
async fn lock_held_request(
    write: &mut Write<'_>,
    hold: &space_request_hold::Model,
) -> anyhow::Result<Option<space_person_request::Model>> {
    let request = hold.request_id.to_string();
    let observed = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&request)
        .await?;
    let voids_knowledge =
        hold.kind == "not_me" && observed.as_ref().is_some_and(|row| row.kind == "knowledge");
    // A pick that may lift a hold names no space of its own, so the request's is locked.
    let space_id = observed.as_ref().and_then(|row| row.space_id);
    if (voids_knowledge || observed.is_some_and(|row| row.host_kind.is_some()))
        && let Some(space_id) = space_id
    {
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .share_space(&space_id.to_string())
            .await?;
    }
    let entries = if voids_knowledge {
        RequestHoldRepository::builder()
            .connection(write.transaction())
            .build()
            .held_void_entries(&[hold.request_id])
            .await?
    } else {
        BTreeSet::new()
    };
    let locked = match space_id {
        Some(space) => lock_request_with(write, &space.to_string(), &request, &entries).await,
        None => lock_request_in_tenant(write, &hold.tenant_id.to_string(), &request).await,
    };
    match locked {
        Ok(row) => Ok(Some(row)),
        Err(PersonRequestError::NotFound) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

async fn settle_hold(
    write: &mut Write<'_>,
    hold: space_request_hold::Model,
) -> anyhow::Result<bool> {
    let Some(mut row) = lock_held_request(write, &hold).await?.filter(|row| {
        row.status == "pending" || (hold.kind == "not_me" && row.status == "resolved")
    }) else {
        write.finish_without_record();
        return Ok(false);
    };
    let now = stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc);
    carry_request(write, &row);
    if let Some(space) = row.space_id
        && !open_job_space(write, space).await?
    {
        write.finish_without_record();
        return Ok(false);
    }
    let current = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .active(row.id)
        .await?;
    let Some(current) = current.filter(|current| current.id == hold.id) else {
        write.finish_without_record();
        return Ok(false);
    };
    let before_status = row.status.clone();
    let settled = settle_or_take_back_hold(write, &mut row, now, HoldAction::Keep, current).await?;
    // A settled Not me has already put the task back to waiting at its deadline.
    if hold.kind == "pick" {
        if settled.state == "settled" {
            super::task_leases::reconcile_request(write, &row).await?;
        }
    } else {
        super::goals::refresh_if_reopened(write, &before_status, &row).await?;
    }
    if settled.state != "settled" {
        write.finish_without_record();
    }
    Ok(settled.state != "held")
}
