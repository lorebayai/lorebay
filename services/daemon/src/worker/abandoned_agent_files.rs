use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_core::{self as library, LibraryState};
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every_after};
use typed_builder::TypedBuilder;

use super::LEASE_CLASS;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AbandonedAgentFiles {
    pub interval: Duration,
}

impl Job for AbandonedAgentFiles {
    fn key(&self) -> &str {
        "lorebayd.abandoned_agent_files"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::Leased(LeaseKey::in_class(LEASE_CLASS, 1))
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let state = context
                .parts()
                .get::<LibraryState>()
                .context("missing LibraryState")?;
            let tick_context = context.clone();
            every_after(context, self.interval, async move || {
                let context = tick_context.clone();
                let state = state.clone();
                remove_round(&context, &state).await;
                Ok(())
            })
            .await
        })
    }
}

async fn remove_round(context: &JobContext, state: &LibraryState) {
    tracing::debug!("abandoned file cleanup started");
    let mut removed = 0;
    while !context.is_stopping() {
        match context
            .step(library::remove_abandoned_agent_files(state))
            .await
        {
            Ok(result) => {
                removed += result.removed;
                if !result.work_left {
                    tracing::info!(removed, "abandoned file cleanup finished");
                    break;
                }
            }
            Err(error) => {
                tracing::error!(%error, "abandoned file cleanup failed");
                break;
            }
        }
    }
}
