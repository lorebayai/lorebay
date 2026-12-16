use crate::Caller;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::space_request_hold as hold;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};

use super::request_decide::{HoldAction, database_now, lock_request, settle_or_take_back};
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
    write.begin_server_operation()?;
    let now = database_now(write.transaction()).await?;
    let Some(hold) = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .due(now)
        .await?
    else {
        write.finish_without_record();
        return Ok(false);
    };
    if PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&hold.request_id.to_string())
        .await?
        .is_some_and(|row| row.host_kind.is_some())
    {
        lock_tenant_for_write(write.transaction(), &hold.tenant_id.to_string()).await?;
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .share_space(&hold.space_id.to_string())
            .await?;
    }
    let mut row = lock_request(
        write,
        &hold.space_id.to_string(),
        &hold.request_id.to_string(),
    )
    .await?;
    if row.status != "pending" {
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

pub(super) async fn settle_task_holds(state: &LibraryState, caller: &Caller) -> anyhow::Result<()> {
    while state
        .run_write(async |write| {
            write.begin_server_operation()?;
            let now = stored_time(write.now_millis()?)?;
            let due = hold::Entity::find()
                .filter(hold::Column::TenantId.eq(require_stored_id(&caller.tenant_id)?))
                .filter(hold::Column::State.eq("held"))
                .filter(hold::Column::DeadlineAt.lte(now))
                .order_by_asc(hold::Column::DeadlineAt)
                .order_by_asc(hold::Column::Id)
                .one(write.transaction())
                .await?;
            let Some(hold) = due else {
                write.finish_without_record();
                return Ok::<_, anyhow::Error>(false);
            };
            let mut row = lock_request(
                write,
                &hold.space_id.to_string(),
                &hold.request_id.to_string(),
            )
            .await?;
            settle_or_take_back(
                write,
                &mut row,
                now.with_timezone(&chrono::Utc),
                HoldAction::Keep,
            )
            .await?;
            super::task_leases::reconcile_request(write, &row).await?;
            write.finish_without_record();
            Ok(true)
        })
        .await?
    {}
    Ok(())
}
