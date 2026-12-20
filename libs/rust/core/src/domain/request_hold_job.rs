use super::stored::stored_time;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};

use super::request_decide::{
    HoldAction, live_database_now, lock_request, lock_request_in_tenant, settle_or_take_back_hold,
};
use super::tenants::lock_live_job_tenant;
use crate::entity::space_request_hold;
use crate::repository::{MemberRepository, PersonRequestRepository, RequestHoldRepository};
use crate::{LibraryState, PersonRequestError, Write};

pub const SETTLE_HELD_DECISIONS_LEASE: LeaseKey = LeaseKey::new(13);
const HOLD_SETTLE_STEP_BUDGET: Duration = Duration::from_secs(20);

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
        Box::pin(every(context, Duration::from_secs(1), async move || {
            let state = tick
                .parts()
                .get::<LibraryState>()
                .ok_or_else(|| anyhow::anyhow!("Core state is missing"))?;
            let started = Instant::now();
            let mut after = None;
            while !tick.is_stopping() && started.elapsed() < HOLD_SETTLE_STEP_BUDGET {
                let candidate = tick
                    .step(state.run_server_read(async |handle| {
                        let tx = handle.transaction();
                        let now = live_database_now(tx).await?;
                        Ok::<_, anyhow::Error>(
                            RequestHoldRepository::builder()
                                .connection(tx)
                                .build()
                                .due(now, after)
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
        }))
    }
}

async fn settle_next(
    write: &mut Write<'_>,
    hold: space_request_hold::Model,
) -> anyhow::Result<bool> {
    write.begin_server_operation_as(crate::WriteOperation::AnswerRequest)?;
    if lock_live_job_tenant(write.transaction(), hold.tenant_id).await? {
        return settle_hold(write, hold).await;
    }
    write.finish_without_record();
    Ok(false)
}

async fn settle_hold(
    write: &mut Write<'_>,
    hold: space_request_hold::Model,
) -> anyhow::Result<bool> {
    if PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&hold.request_id.to_string())
        .await?
        .is_some_and(|row| row.host_kind.is_some())
        && let Some(space_id) = hold.space_id
    {
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .share_space(&space_id.to_string())
            .await?;
    }
    let locked = match hold.space_id {
        Some(space_id) => {
            lock_request(write, &space_id.to_string(), &hold.request_id.to_string()).await
        }
        None => {
            lock_request_in_tenant(
                write,
                &hold.tenant_id.to_string(),
                &hold.request_id.to_string(),
            )
            .await
        }
    };
    let mut row = match locked {
        Ok(row) if row.status == "pending" => row,
        Ok(_) | Err(PersonRequestError::NotFound) => {
            write.finish_without_record();
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    };
    let now = stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc);
    if let Some(space) = hold.space_id
        && !super::space_state::open_job_space(write, space).await?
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
    let settled = settle_or_take_back_hold(write, &mut row, now, HoldAction::Keep, current).await?;
    super::task_leases::reconcile_request(write, &row).await?;
    if settled.state != "settled" {
        write.finish_without_record();
    }
    Ok(settled.state != "held")
}
