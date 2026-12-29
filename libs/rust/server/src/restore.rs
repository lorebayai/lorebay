use std::future::{Future, ready};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, anyhow};
use lorebay_auth::{count_live_sign_ins, release_credentials};
use lorebay_core::{RequestSettings, mark_due_request_reminders, mark_reminder_ids_in_tx};
use lorebay_database::Database;
use lorebay_http::{ProblemResponse, ProblemSettings, apply_problems};
use lorebay_messages::{Value, message};
use lorebay_notifications::{EmailSettings, close_waiting_deliveries, count_waiting_sends};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_storage::{
    BlobStore, BlobStoreKind, Config, ReleaseError, ReleasePlan, RestoreMarks, Root, Settings,
    begin_release, check_restore, commit_release_in_tx, current_restore, default_blob_store,
    delay_queued_bytes, require_open_hold,
};
use lorebay_types::{Clock, Parts};
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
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
        return Box::pin(release(&config.storage, parts, database, hold_id)).await;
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

async fn release(
    storage_config: &Config,
    parts: &Parts,
    database: &Database,
    hold_id: Uuid,
) -> Result<String> {
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let keep = parts
        .get::<KeepAfterRestore>()
        .context("missing KeepAfterRestore")?;
    let marks = open_marks(storage_config, parts).await?;
    let (latest, store_keep) = read_store_state(&marks).await?;
    let plan = begin_release(database, hold_id, latest, (clock.now(), keep.0), store_keep).await?;
    let (keep_until, observed_seq) = match plan {
        ReleasePlan::AlreadyReleased { seq, keep_until } => {
            publish_release(&marks, keep_until, seq).await?;
            return Ok(hold_id.to_string());
        }
        ReleasePlan::Proceed {
            keep_until,
            observed_seq,
        } => (keep_until, observed_seq),
    };
    drain_and_finish(
        parts,
        database,
        hold_id,
        (&marks, keep_until),
        (observed_seq, store_keep),
    )
    .await?;
    Ok(hold_id.to_string())
}

async fn read_store_state(
    marks: &Option<RestoreMarks>,
) -> Result<(Option<(i64, SystemTime)>, Option<DateTimeWithTimeZone>)> {
    let Some(marks) = marks else {
        return Ok((None, None));
    };
    let latest = marks.latest().await?;
    let keep = marks
        .latest_keep_until()
        .await?
        .map(|at| DateTimeUtc::from(at).fixed_offset());
    Ok((latest, keep))
}

async fn drain_and_finish(
    parts: &Parts,
    database: &Database,
    hold_id: Uuid,
    (marks, keep_until): (&Option<RestoreMarks>, DateTimeWithTimeZone),
    (observed_seq, store_keep): (i64, Option<DateTimeWithTimeZone>),
) -> Result<()> {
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
    release_credentials(database, hold_id, clock.now(), auth.accounts_batch).await?;
    close_waiting_deliveries(database, hold_id, clock.now(), emails.emails_batch).await?;
    let pre_keep = keep_until.max(DateTimeUtc::from(clock.now() + keep.0).fixed_offset());
    if let Some(marks) = marks {
        marks.publish_keep_until(pre_keep.into()).await?;
    }
    delay_queued_bytes(database, hold_id, pre_keep, storage.purge_step).await?;
    let (next_seq, committed_keep) = commit_with_reminders(
        database,
        hold_id,
        (clock.as_ref(), &core.requests, keep.0),
        (observed_seq, store_keep),
    )
    .await?;
    let extra_keep = (committed_keep > pre_keep).then_some(committed_keep);
    publish_release(marks, extra_keep, next_seq).await
}

async fn commit_with_reminders(
    database: &Database,
    hold_id: Uuid,
    (clock, requests, keep_after): (&dyn Clock, &RequestSettings, Duration),
    (observed_seq, store_keep): (i64, Option<DateTimeWithTimeZone>),
) -> Result<(i64, DateTimeWithTimeZone)> {
    let durable = database.durable().await?;
    loop {
        let sweep_now = clock.now();
        let near_until = sweep_now + Duration::from_secs(60);
        let near_due =
            mark_due_request_reminders(database, hold_id, requests, (sweep_now, near_until))
                .await?;
        let committed = durable
            .write(
                async |tx| -> Result<Option<(i64, DateTimeWithTimeZone)>, ReleaseError> {
                    require_open_hold(tx, hold_id).await?;
                    let now = clock.now();
                    if now > near_until {
                        return Ok(None);
                    }
                    let due_ids: Vec<Uuid> = near_due
                        .iter()
                        .filter(|(_, due_at)| *due_at <= now)
                        .map(|(id, _)| *id)
                        .collect();
                    mark_reminder_ids_in_tx(tx, &due_ids, now).await?;
                    let result = commit_release_in_tx(
                        tx,
                        hold_id,
                        (now, keep_after),
                        (observed_seq, store_keep),
                    )
                    .await?;
                    Ok(Some(result))
                },
            )
            .await?;
        if let Some(result) = committed {
            return Ok(result);
        }
    }
}

async fn publish_release(
    marks: &Option<RestoreMarks>,
    keep_until: Option<DateTimeWithTimeZone>,
    seq: i64,
) -> Result<()> {
    if let Some(marks) = marks {
        if let Some(until) = keep_until {
            marks.publish_keep_until(until.into()).await?;
        }
        marks.publish_mark(seq).await?;
    }
    Ok(())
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
