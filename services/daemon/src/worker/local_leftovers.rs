use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every_after};
use lorebay_server::LocalDirectory;
use typed_builder::TypedBuilder;

use super::LEASE_CLASS;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LocalLeftovers {
    pub interval: Duration,
    pub lifetime: Duration,
}

impl Job for LocalLeftovers {
    fn key(&self) -> &str {
        "lorebayd.local_leftovers"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::Leased(LeaseKey::in_class(LEASE_CLASS, 3))
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let storage = context
                .parts()
                .get::<Arc<LocalDirectory>>()
                .context("missing LocalDirectory")?;
            let tick_context = context.clone();
            let lifetime = self.lifetime;
            every_after(context, self.interval, async move || {
                let context = tick_context.clone();
                let storage = storage.clone();
                match context.step(storage.remove_local_leftovers(lifetime)).await {
                    Ok(removed) => tracing::info!(removed, "local file cleanup finished"),
                    Err(error) => tracing::error!(%error, "local file cleanup failed"),
                }
                Ok(())
            })
            .await
        })
    }
}
