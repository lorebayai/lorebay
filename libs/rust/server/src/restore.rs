use std::future::{Future, ready};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use lorebay_auth::{count_live_sign_ins, release_credentials};
use lorebay_core::mark_due_request_reminders;
use lorebay_database::Database;
use lorebay_http::{ProblemResponse, ProblemSettings, apply_problems};
use lorebay_messages::{Value, message};
use lorebay_notifications::{EmailSettings, close_waiting_deliveries, count_waiting_sends};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_storage::{
    BlobStore, BlobStoreKind, Config, RestoreMarks, Root, Settings, begin_release, check_restore,
    current_restore, default_blob_store, delay_queued_bytes, finish_release,
};
use lorebay_types::{Clock, Parts};
use sea_orm::prelude::DateTimeWithTimeZone;
use tokio::time::sleep;
use uuid::Uuid;

use crate::files::KeepAfterRestore;
use crate::router::Routers;
use crate::{RestoreAction, ServerConfig, fallback, health, messages};

#[derive(Clone, Copy)]
pub(crate) enum RestoreBlock {
    Held,
    Waiting(Duration),
}

fn configured(config: &Config) -> bool {
    matches!(config.blob_store, BlobStoreKind::Local) || config.s3.bucket.is_some()
}

pub(crate) fn marks(
    config: &Config,
    store: Arc<dyn BlobStore>,
    root: Root,
    settings: &Settings,
) -> Option<RestoreMarks> {
    configured(config).then(|| RestoreMarks::new(store, root, settings.storage_timeout))
}

pub(crate) fn retry_error() -> anyhow::Error {
    anyhow!("startup could not list restore marks; restart to retry")
}

pub(crate) async fn shutdown(
    shutdown: impl Future<Output = ()>,
    blocked: Option<RestoreBlock>,
) -> Result<()> {
    if let Some(RestoreBlock::Waiting(delay)) = blocked {
        tokio::select! {
            biased;
            () = shutdown => Ok(()),
            () = sleep(delay) => Err(retry_error()),
        }
    } else {
        shutdown.await;
        Ok(())
    }
}

pub(crate) async fn command(
    config: &ServerConfig,
    parts: &Parts,
    database: &Database,
    action: RestoreAction,
) -> Result<String> {
    if let RestoreAction::Release { hold_id } = action {
        return Box::pin(release(parts, database, hold_id)).await;
    }
    let hold = current_restore(database).await?;
    match (&action, &hold) {
        (RestoreAction::Hold, Some(hold)) => return Ok(hold.id.to_string()),
        (RestoreAction::Status, None) => return Ok("No open restore hold.".into()),
        _ => {}
    }
    let marks = open_marks(&config.storage, parts).await;
    if matches!(action, RestoreAction::Hold) {
        let latest = match marks {
            Ok(Some(marks)) => marks.latest().await,
            Ok(None) => Ok(None),
            Err(error) => Err(error),
        };
        let latest = latest.unwrap_or_else(|error| {
            tracing::warn!(%error, "opening restore hold without a store mark; the hold ID may change when startup can list the marks");
            None
        });
        let id = check_restore(database, latest, Some(Uuid::now_v7()))
            .await?
            .context("missing restore hold")?;
        return Ok(id.to_string());
    }
    let hold = hold.context("missing restore hold")?;
    let (journal, newer) = match marks? {
        Some(marks) => (
            marks.has_journal(),
            marks.newer_objects(hold.point.map(Into::into)).await?,
        ),
        None => (false, 0),
    };
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let auth = parts
        .get::<lorebay_auth::Settings>()
        .context("missing auth Settings")?;
    let sign_ins = count_live_sign_ins(database.connection(), clock.now(), &auth).await?;
    let sends = count_waiting_sends(database.connection()).await?;
    let time = |at: Option<DateTimeWithTimeZone>| {
        at.map_or_else(|| "unknown".into(), |at| at.to_rfc3339())
    };
    Ok(format!(
        "Hold {}\nEstimated restore point: {}\nNewest mark: {}\nErasure journal: {}\nNewer objects: {newer}\nLive sign-ins: {sign_ins}\nWaiting sends: {sends}",
        hold.id,
        time(hold.point),
        time(hold.newest_mark),
        if journal { "present" } else { "absent" }
    ))
}

async fn release(parts: &Parts, database: &Database, hold_id: Uuid) -> Result<String> {
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let keep = parts
        .get::<KeepAfterRestore>()
        .context("missing KeepAfterRestore")?;
    let auth = parts
        .get::<lorebay_auth::Settings>()
        .context("missing auth Settings")?;
    let core = parts
        .get::<lorebay_core::Settings>()
        .context("missing core Settings")?;
    let emails = parts
        .get::<EmailSettings>()
        .context("missing EmailSettings")?;
    let storage = parts
        .get::<Settings>()
        .context("missing storage Settings")?;
    let Some(keep_until) = begin_release(database, hold_id, clock.now(), keep.0).await? else {
        return Ok(hold_id.to_string());
    };
    release_credentials(database, clock.now(), auth.accounts_batch).await?;
    close_waiting_deliveries(database, clock.now(), emails.emails_batch).await?;
    mark_due_request_reminders(database, &core.requests, clock.now()).await?;
    delay_queued_bytes(database, keep_until, storage.purge_step).await?;
    finish_release(database, hold_id, clock.now()).await?;
    Ok(hold_id.to_string())
}

async fn open_marks(config: &Config, parts: &Parts) -> Result<Option<RestoreMarks>> {
    if !configured(config) {
        return Ok(None);
    }
    let settings = parts
        .get::<Settings>()
        .context("missing storage Settings")?;
    let store = default_blob_store(config, &settings).await?;
    Ok(marks(config, store, Root::new(&config.root)?, &settings))
}

pub(crate) fn routers(
    readiness: Arc<AtomicBool>,
    blocked: RestoreBlock,
    retry: Duration,
    problems: ProblemSettings,
) -> Routers {
    let problem = match blocked {
        RestoreBlock::Waiting(_) => fallback::unavailable().into_problem(),
        RestoreBlock::Held => {
            let host = Value::Text(problems.host.clone());
            Problem::builder()
                .code(SERVER_RESTORED)
                .detail(message!(messages, "server-restored", host = host))
                .retry_after(Some(retry))
                .build()
        }
    };
    let refuse = move || ready(ProblemResponse::from(problem.clone()));
    let router = apply_problems(
        health::routes(readiness)
            .fallback(refuse.clone())
            .method_not_allowed_fallback(refuse),
        problems,
    );
    Routers {
        public: router.clone(),
        internal: router.clone(),
        render: router,
    }
}

const SERVER_RESTORED: ErrorCode = ErrorCode {
    code: "server.restored",
    status: 503,
    title: "Service Unavailable",
    exit_code: 8,
};
