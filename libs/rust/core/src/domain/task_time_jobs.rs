use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::task_leases::{change_lapsed_claims, change_quiet_flags};
use crate::LibraryState;

#[derive(Clone, Copy, Debug)]
enum TaskTimeKind {
    Lapse,
    Quiet,
}
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskTimeJob {
    kind: TaskTimeKind,
}

pub(crate) fn task_time_jobs() -> Vec<Arc<dyn Job>> {
    [TaskTimeKind::Lapse, TaskTimeKind::Quiet]
        .into_iter()
        .map(|kind| Arc::new(TaskTimeJob { kind }) as Arc<dyn Job>)
        .collect()
}
impl Job for TaskTimeJob {
    fn key(&self) -> &str {
        match self.kind {
            TaskTimeKind::Lapse => "core.change_lapsed_claims",
            TaskTimeKind::Quiet => "core.change_quiet_flags",
        }
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::Leased(LeaseKey::new(match self.kind {
            TaskTimeKind::Lapse => 14,
            TaskTimeKind::Quiet => 15,
        }))
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, anyhow::Result<()>> {
        let tick = context.clone();
        let kind = self.kind;
        let mut after = None;
        Box::pin(every(context, Duration::from_secs(15), async move || {
            let state = tick
                .parts()
                .get::<LibraryState>()
                .ok_or_else(|| anyhow::anyhow!("Core state is missing"))?;
            let started = Instant::now();
            while !tick.is_stopping() && started.elapsed() < Duration::from_secs(20) {
                if !tick.step(task_time_step(&state, kind, &mut after)).await? {
                    break;
                }
            }
            Ok(())
        }))
    }
}

async fn task_time_step(
    state: &LibraryState,
    kind: TaskTimeKind,
    after: &mut Option<Uuid>,
) -> anyhow::Result<bool> {
    match kind {
        TaskTimeKind::Lapse => state.run_write(change_lapsed_claims).await,
        TaskTimeKind::Quiet => {
            *after = state
                .run_write(async |w| change_quiet_flags(w, *after).await)
                .await?;
            Ok(after.is_some())
        }
    }
}
