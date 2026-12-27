use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_auth::live_sessions_in;
use lorebay_database::Database;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, batch_error, every};
use lorebay_types::Clock;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::{ColumnTrait, ExprTrait};
use uuid::Uuid;

use crate::entity::preview_grant::Column;
use crate::repository::PreviewGrantRepository;

const PREVIEW_GRANT_RETENTION_LEASE: LeaseKey = LeaseKey::new(24);
const SESSION_PAGE_SIZE: u64 = 500;

pub(crate) struct PreviewGrantRetentionJob {
    clock: Arc<dyn Clock>,
    /// `sign_in.browser_idle`, after which a session's tab grants are dropped.
    browser_idle: Duration,
    /// How long an expired link's row is kept.
    kept: Duration,
}

impl PreviewGrantRetentionJob {
    pub(crate) fn new(clock: Arc<dyn Clock>, browser_idle: Duration, kept: Duration) -> Self {
        Self {
            clock,
            browser_idle,
            kept,
        }
    }
}

impl Job for PreviewGrantRetentionJob {
    fn key(&self) -> &str {
        "server.retain_preview_grants"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(PREVIEW_GRANT_RETENTION_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let tick = context.clone();
        let clock = self.clock.clone();
        let ends = (self.browser_idle, self.kept);
        Box::pin(every(context, context.clean_up_every(), async move || {
            sweep(&tick, clock.as_ref(), ends).await
        }))
    }
}

async fn sweep(
    context: &JobContext,
    clock: &dyn Clock,
    (browser_idle, kept): (Duration, Duration),
) -> Result<()> {
    let now = clock.now();
    let batch = context.clean_up_batch();
    let cutoff = DateTimeUtc::from(
        now.checked_sub(kept)
            .context("preview grant retention cutoff is outside the timestamp range")?,
    )
    .fixed_offset();
    let database = context.database();
    while !context.is_stopping()
        && context
            .step(delete_expired_other_grants(database, cutoff, batch))
            .await?
            >= batch
    {}
    let mut after = None;
    while !context.is_stopping() {
        let page = context
            .step(
                PreviewGrantRepository::builder()
                    .connection(database.connection())
                    .build()
                    .tab_session_ids(after, SESSION_PAGE_SIZE),
            )
            .await?;
        if page.is_empty() {
            break;
        }
        let last = page.last().copied();
        let full = page.len() as u64 == SESSION_PAGE_SIZE;
        let live = context
            .step(live_sessions_in(
                database.connection(),
                now,
                &page,
                browser_idle,
            ))
            .await?;
        let dead: Vec<Uuid> = page.into_iter().filter(|id| !live.contains(id)).collect();
        if !dead.is_empty() {
            while !context.is_stopping()
                && context
                    .step(delete_dead_tab_grants(database, &dead, batch))
                    .await?
                    >= batch
            {}
        }
        if !full {
            break;
        }
        after = last;
    }
    if !context.is_stopping() {
        tracing::info!("preview grant retention sweep finished");
    }
    Ok(())
}

async fn delete_expired_other_grants(
    database: &Database,
    cutoff: DateTimeWithTimeZone,
    limit: u64,
) -> Result<u64> {
    database
        .write(async move |tx| {
            let filter = Column::Purpose
                .is_in(["rendition", "media", "frame"])
                .and(Column::ExpiresAt.lt(cutoff));
            PreviewGrantRepository::builder()
                .connection(tx)
                .build()
                .delete_limited(filter, limit)
                .await
        })
        .await
        .map_err(batch_error)
}

async fn delete_dead_tab_grants(
    database: &Database,
    session_ids: &[Uuid],
    limit: u64,
) -> Result<u64> {
    database
        .write(async move |tx| {
            let filter = Column::Purpose
                .eq("tab")
                .and(Column::PersonSignInId.is_in(session_ids.iter().copied()));
            PreviewGrantRepository::builder()
                .connection(tx)
                .build()
                .delete_limited(filter, limit)
                .await
        })
        .await
        .map_err(batch_error)
}
