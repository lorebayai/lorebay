use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_core::{LibraryState, claim_file_trim, step_file_trim};
use lorebay_jobs::{Job, JobContext, ProcessRole, RunMode, every};

pub(crate) struct TrimJob;

impl Job for TrimJob {
    fn key(&self) -> &str {
        "core.trim_files"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::ClaimsRows
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let tick = context.clone();
        Box::pin(async move {
            let state = context
                .parts()
                .get::<LibraryState>()
                .context("trim job needs Core state")?;
            every(context, state.settings().core.paces.trim, async move || {
                trim_tick(&tick).await
            })
            .await
        })
    }
}

async fn trim_tick(context: &JobContext) -> Result<()> {
    let state = context
        .parts()
        .get::<LibraryState>()
        .context("trim job needs Core state")?;
    while !context.is_stopping() {
        let Some(mut claim) = context.step(claim_file_trim(&state)).await? else {
            break;
        };
        while !context.is_stopping() && context.step(step_file_trim(&state, &mut claim)).await? {}
    }
    Ok(())
}
