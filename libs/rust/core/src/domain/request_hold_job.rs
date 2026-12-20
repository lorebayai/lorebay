use super::stored::stored_time;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};

use super::request_decide::{
    HoldAction, lock_request, lock_request_in_tenant, settle_or_take_back,
};
use crate::repository::{MemberRepository, PersonRequestRepository, RequestHoldRepository};
use crate::{LibraryState, Write, lock_tenant_for_write};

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
            while !tick.is_stopping() && started.elapsed() < HOLD_SETTLE_STEP_BUDGET {
                if !tick
                    .step(state.run_write(async |write| settle_next(write).await))
                    .await?
                {
                    break;
                }
            }
            Ok(())
        }))
    }
}

async fn settle_next(write: &mut Write<'_>) -> anyhow::Result<bool> {
    write.begin_server_operation_as(crate::WriteOperation::AnswerRequest)?;
    let due_at = stored_time(write.clock_millis()?)?.with_timezone(&chrono::Utc);
    let Some(hold) = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .due(due_at)
        .await?
    else {
        write.finish_without_record();
        return Ok(false);
    };
    lock_tenant_for_write(write.transaction(), &hold.tenant_id.to_string()).await?;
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
    let mut row = match hold.space_id {
        Some(space_id) => {
            lock_request(write, &space_id.to_string(), &hold.request_id.to_string()).await?
        }
        None => {
            lock_request_in_tenant(
                write,
                &hold.tenant_id.to_string(),
                &hold.request_id.to_string(),
            )
            .await?
        }
    };
    if row.status != "pending" {
        write.finish_without_record();
        return Ok(false);
    }
    let now = stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc);
    if let Some(space) = hold.space_id
        && !super::space_state::open_job_space(write, space).await?
    {
        write.finish_without_record();
        return Ok(false);
    }
    let settled = settle_or_take_back(write, &mut row, now, HoldAction::Keep).await?;
    super::task_leases::reconcile_request(write, &row).await?;
    if settled.is_none_or(|hold| hold.state != "settled") {
        write.finish_without_record();
    }
    Ok(true)
}
