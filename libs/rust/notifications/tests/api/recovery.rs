use std::collections::BTreeSet;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use futures_util::{FutureExt, StreamExt, poll};
use lorebay_core::{
    Applied, ChangeConsumer, Event, EventWake, HandlerFailure, HandlerVersion, Hint, LiveBus,
    LiveBusCapabilities, LiveMessage, LogConsumerJob, LogHandler, Position, Presence, Scope, Start,
    parked_events, read_events,
};
use lorebay_database::Database;
use lorebay_jobs::{Job, JobContext, JobRunner, LeaseKey, ProcessRole, RunMode, RunningJobs};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    INBOX_KIND, InboxUpdate, NOTIFICATIONS_CONSUMER, NotificationConsumer, core_types, find_update,
    list_inbox,
};
use lorebay_types::{Parts, SystemClock};
use sea_orm::DatabaseTransaction;
use tokio::sync::Notify;
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{TestDatabase, WAIT, append, until, with_database};
use super::inbox::inbox_query;
use super::pipeline::{Directory, account_event, consumer, fan_out, hints_for};

#[tokio::test]
async fn pipeline_job_advances_mixed_batch_through_fan_out() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let history = account_event(9000)?;
        let head_id = history.id;
        append(database, &[history]).await?;
        until(async || {
            let head = read_events(database.connection(), Position::START, 1).await?;
            Ok(head.first().filter(|event| event.id == head_id).map(|_| ()))
        }).await?;

        let (fan_out, directory) = fan_out(501)?;
        let tenant = fan_out.tenant_id.context("missing fan-out org")?;
        let interrupted = Arc::new(InterruptedDrain::default());
        let original = consumer(core_types(), directory.clone(), interrupted.clone(), 0)?;
        db.register(original.clone()).await?;
        let mut events = (1000..1099).rev().map(account_event).collect::<Result<Vec<_>>>()?;
        events.extend([fan_out, account_event(2000)?]);
        append(database, &events).await?;
        let jobs = run(db, observed(original)).await?;
        let drained = drain_as_peer(db, &interrupted, 500).await;
        interrupted.stop(jobs).await?;
        let first_write: BTreeSet<_> = (1..=401).chain(1000..1099).map(Uuid::from_u128).collect();
        assert_eq!(
            drained?, first_write,
            "earlier events consume part of the recipient allowance in the same commit"
        );
        for id in [402, 501, 2000, 9000] {
            let query = inbox_query(Uuid::from_u128(id), tenant, 10);
            assert!(list_inbox(database.connection(), &query).await?.is_empty(),
                "the first durable write excludes the fan-out tail, later work, and pre-head history");
        }

        let bus = Arc::new(InProcessLiveBus::default());
        let successor = consumer(core_types(), directory, bus.clone(), 1)?;
        let mut inbox = bus.subscribe().await?;
        let jobs = run(db, observed(successor)).await?;
        let resynced = hints_for(&mut inbox, "resync", 500).await;
        assert_eq!(resynced?, first_write,
            "takeover rebuilds every committed account scope before resuming the partial write");
        let tail = hints_for(&mut inbox, "inbox", 100).await;
        let later_event = hints_for(&mut inbox, "inbox", 1).await;
        jobs.stop().await;
        assert_eq!(tail?, (402..=501).map(Uuid::from_u128).collect());
        assert_eq!(later_event?, BTreeSet::from([Uuid::from_u128(2000)]),
            "the successor finishes the fan-out before advancing beyond the event");
        Ok(())
    }).await
}

#[tokio::test]
async fn pipeline_job_advances_full_backlog_for_one_account() -> Result<()> {
    with_database(async |db| {
        let account = Uuid::from_u128(1);
        let interrupted = Arc::new(InterruptedDrain::default());
        let handler = consumer(core_types(), Directory::default(), interrupted.clone(), 0)?;
        db.register(handler.clone()).await?;
        let mut events = (0..100)
            .map(|_| account_event(1))
            .collect::<Result<Vec<_>>>()?;
        let first = events.iter().map(|event| event.id).collect::<BTreeSet<_>>();
        events.push(account_event(2)?);
        append(&db.database, &events).await?;

        let running = run(db, observed(handler)).await?;
        let drained = drain_as_peer(db, &interrupted, 1).await;
        interrupted.stop(running).await?;
        assert_eq!(drained?, BTreeSet::from([account]));
        let connection = db.database.connection();
        let tenant = Uuid::from_u128(42);
        let updates = list_inbox(connection, &inbox_query(account, tenant, 101)).await?;
        assert_eq!(
            updates
                .iter()
                .map(|update| update.event_id)
                .collect::<BTreeSet<_>>(),
            first,
            "one commit projects the full batch even when its events share an account"
        );
        assert_eq!(
            updates
                .iter()
                .map(|update| &update.code)
                .collect::<BTreeSet<_>>()
                .len(),
            100,
            "each update has its own code within the account"
        );
        let tail = inbox_query(Uuid::from_u128(2), tenant, 1);
        assert!(
            list_inbox(connection, &tail).await?.is_empty(),
            "the first commit leaves the event beyond the batch for the next write"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn pipeline_job_commits_multi_recipient_backlog_in_one_write() -> Result<()> {
    with_database(async |db| {
        let (event, directory) = fan_out(2)?;
        let tenant = event.tenant_id.context("missing fan-out org")?;
        let bus = Arc::new(InterruptedDrain::default());
        let handler = consumer(core_types(), directory, bus.clone(), 0)?;
        db.register(handler.clone()).await?;
        let mut events = (0..100)
            .map(|_| Event {
                id: Uuid::now_v7(),
                ..event.clone()
            })
            .collect::<Vec<_>>();
        let batch = events.iter().map(|event| event.id).collect::<BTreeSet<_>>();
        events.push(account_event(3)?);
        append(&db.database, &events).await?;

        let jobs = run(db, observed(handler)).await?;
        let drained = drain_as_peer(db, &bus, 1).await;
        bus.stop(jobs).await?;
        let accounts = BTreeSet::from([Uuid::from_u128(1), Uuid::from_u128(2)]);
        assert_eq!(drained?, accounts);
        let connection = db.database.connection();
        for account in accounts {
            let updates = list_inbox(connection, &inbox_query(account, tenant, 101)).await?;
            assert_eq!(
                updates
                    .iter()
                    .map(|update| update.event_id)
                    .collect::<BTreeSet<_>>(),
                batch,
                "small fan-outs complete inside the same batch write for every recipient"
            );
        }
        assert!(
            list_inbox(connection, &inbox_query(Uuid::from_u128(3), tenant, 1))
                .await?
                .is_empty(),
            "the next event stays outside the full batch's transaction"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn pipeline_job_advances_when_recipient_target_is_full() -> Result<()> {
    with_database(async |db| {
        let (event, directory) = fan_out(500)?;
        let tenant = event.tenant_id.context("missing fan-out org")?;
        let next = Event { id: Uuid::now_v7(), ..event.clone() };
        let account_event = account_event(1001)?;
        let bus = Arc::new(InterruptedDrain::default());
        let handler = consumer(core_types(), directory, bus.clone(), 0)?;
        db.register(handler.clone()).await?;
        append(&db.database, &[event.clone(), account_event.clone(), next.clone()]).await?;

        let jobs = run(db, observed(handler)).await?;
        let committed = timeout(WAIT, bus.reached.notified()).await;
        bus.stop(jobs).await?;
        committed.context("the first write did not commit")?;
        let connection = db.database.connection();
        for (account, expected) in [(1, vec![event.id, next.id]), (2, vec![event.id]), (500, vec![event.id]), (1001, vec![account_event.id])] {
            let updates = list_inbox(connection, &inbox_query(Uuid::from_u128(account), tenant, 10)).await?;
            assert_eq!(
                updates.iter().map(|update| update.event_id).collect::<BTreeSet<_>>(),
                expected.into_iter().collect(),
                "a full recipient allowance still completes a singleton and saves an advancing fan-out cursor"
            );
        }
        Ok(())
    }).await
}

#[tokio::test]
async fn pipeline_recovers_lost_account_and_personal_hints_under_current_lease() -> Result<()> {
    with_database(async |db| {
        let (removal, directory) = removal(1)?;
        let account = Uuid::from_u128(2);
        let recipients = BTreeSet::from([Uuid::from_u128(1), account]);
        let interrupted = Arc::new(InterruptedDrain::default());
        let handler = consumer(core_types(), directory, interrupted.clone(), 0)?;
        db.register(handler.clone()).await?;
        append(&db.database, &[account_event(2)?, removal]).await?;
        let mut subscriber = interrupted.subscribe().await?;
        let job = LogConsumerJob::new(handler, EventWake::default(), Arc::new(SystemClock))?;
        let observed = Arc::new(ObservedJob {
            job,
            finished: Notify::new(),
            run_entries: AtomicUsize::new(0),
        });
        let running = JobRunner::start(db.runner_settings(), vec![observed.clone()]).await?;

        let drained = drain_as_peer(db, &interrupted, 2).await;
        interrupted.release.notify_one();
        assert_eq!(drained?, recipients);
        assert_eq!(
            hints_for(&mut subscriber, "resync", 2).await?,
            recipients,
            "the current holder rebuilds both Personal and account hints after the outbox is empty"
        );
        append(&db.database, &[account_event(3)?]).await?;
        let later = hints_for(&mut subscriber, "inbox", 1).await;
        let ended = observed.finished.notified().now_or_never().is_some();
        running.stop().await;
        assert_eq!(later?, BTreeSet::from([Uuid::from_u128(3)]));
        assert!(!ended, "recovery and later work use the original job run");
        assert_eq!(
            observed.run_entries.load(Ordering::Relaxed),
            1,
            "cancellation can restart the job without signaling completion"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn pipeline_job_preserves_directory_failure_and_replays_parked_event() -> Result<()> {
    with_database(async |db| {
        let (event, directory) = removal(501)?;
        park_removal(db, &event, &directory).await?;
        let first = Uuid::from_u128(1);
        let last = Uuid::from_u128(501);
        let projected = interrupt_partial_replay(db, &event, &directory, first).await?;
        let connection = db.database.connection();
        let last_personal = directory.personal[&last].0;
        assert!(
            list_inbox(connection, &inbox_query(last, last_personal, 10))
                .await?
                .is_empty(),
            "the stopped lease leaves the fan-out tail for replay"
        );
        recover_without_removal_registration(db).await?;

        let bus = Arc::new(InProcessLiveBus::default());
        let handler = consumer(core_types(), directory, bus.clone(), 3)?;
        let resumed = Arc::new(ObservedHandler {
            handler,
            event_id: Some(event.id),
            cursors: Mutex::default(),
        });
        // The retiring holder can stop before acknowledging its last delivered account hint.
        let mut inbox = bus
            .subscribe()
            .await?
            .filter(|message| ready(!recovered_marker(message)))
            .boxed();
        let jobs = run(db, resumed.clone()).await?;
        let last_hint = hints_for(&mut inbox, "inbox", 1).await;
        jobs.stop().await;
        assert_eq!(last_hint?, BTreeSet::from([last]));
        assert_eq!(
            *resumed.cursors.lock().unwrap(),
            [Some(Uuid::from_u128(500))],
            "parked replay resumes strictly after the saved account cursor"
        );
        let later = list_inbox(connection, &inbox_query(last, last_personal, 10)).await?;
        assert!(matches!(later.as_slice(), [update] if update.event_id == event.id));
        assert_eq!(
            find_update(connection, first, &projected.code)
                .await?
                .map(|row| row.id),
            Some(projected.id),
            "restarting leaves the existing recipient's logical code intact"
        );
        let parked = parked_events(connection, NOTIFICATIONS_CONSUMER).await?;
        assert!(
            parked[0].applied_at.is_some(),
            "replay commits durable completion"
        );
        Ok(())
    })
    .await
}

async fn interrupt_partial_replay(
    db: &TestDatabase,
    event: &Event,
    directory: &Directory,
    account: Uuid,
) -> Result<InboxUpdate> {
    let interrupted = Arc::new(InterruptedDrain::default());
    let predecessor = consumer(core_types(), directory.clone(), interrupted.clone(), 1)?;
    let jobs = run(db, observed(predecessor)).await?;
    let drained = drain_as_peer(db, &interrupted, 500).await;
    interrupted.stop(jobs).await?;
    assert_eq!(drained?, (1..=500).map(Uuid::from_u128).collect());
    let connection = db.database.connection();
    let personal = directory.personal[&account];
    let updates = list_inbox(connection, &inbox_query(account, personal.0, 10)).await?;
    assert!(
        matches!(updates.as_slice(), [update] if update.event_id == event.id
            && update.tenant_id == Some(personal.0) && update.person_id == Some(personal.1)),
        "the first recipient's Personal update commits before its handoff"
    );
    let parked = parked_events(connection, NOTIFICATIONS_CONSUMER).await?;
    assert!(
        matches!(parked.as_slice(), [row] if row.event_id == event.id && row.applied_at.is_none()),
        "a partial replay stays pending"
    );
    updates.into_iter().next().context("missing partial replay")
}

fn recovered_marker(message: &LiveMessage) -> bool {
    matches!(message, LiveMessage::Hints(hints) if hints.len() == 1
        && hints[0].scope == Scope::Account { account_id: Uuid::from_u128(902) }
        && hints[0].kinds == BTreeSet::from(["resync".to_owned()]))
}

async fn park_removal(db: &TestDatabase, event: &Event, directory: &Directory) -> Result<()> {
    let bus = Arc::new(InProcessLiveBus::default());
    let mut unavailable = directory.clone();
    unavailable.personal_failure = Some(HandlerFailure {
        code: "example_directory_unready",
        step: Some("personal"),
    });
    let handler = consumer(core_types(), unavailable, bus.clone(), 0)?;
    db.register(handler.clone()).await?;
    let later = Uuid::from_u128(901);
    append(&db.database, &[event.clone(), account_event(901)?]).await?;
    let mut inbox = bus.subscribe().await?;
    let jobs = run(db, observed(handler)).await?;
    let progressed = hints_for(&mut inbox, "inbox", 1).await;
    jobs.stop().await;
    assert_eq!(
        progressed?,
        BTreeSet::from([later]),
        "a failing Personal lookup cannot block later accounts"
    );
    let parked = parked_events(db.database.connection(), NOTIFICATIONS_CONSUMER).await?;
    assert!(
        matches!(parked.as_slice(), [row] if row.event_id == event.id
            && row.error == "example_directory_unready:personal"),
        "parking preserves the directory's failure code and step"
    );
    Ok(())
}

async fn recover_without_removal_registration(db: &TestDatabase) -> Result<()> {
    let bus = Arc::new(InProcessLiveBus::default());
    let remaining = core_types()
        .into_iter()
        .filter(|notice| notice.key != "tenancy.removed_from_org")
        .collect();
    let handler = consumer(remaining, Directory::default(), bus.clone(), 2)?;
    let mut inbox = bus.subscribe().await?;
    let jobs = run(db, observed(handler)).await?;
    let recovered = hints_for(&mut inbox, "resync", 500).await;
    assert_eq!(
        recovered?,
        (1..=500).map(Uuid::from_u128).collect(),
        "takeover rebuilds the committed Personal account scopes without a declaration or outbox row"
    );
    append(&db.database, &[account_event(902)?]).await?;
    let progressed = hints_for(&mut inbox, "inbox", 1).await;
    jobs.stop().await;
    assert_eq!(progressed?, BTreeSet::from([Uuid::from_u128(902)]));
    Ok(())
}

fn removal(count: u128) -> Result<(Event, Directory)> {
    let (mut event, mut directory) = fan_out(count)?;
    event.kind = "person.removed".into();
    event.operation = "RemovePerson".into();
    directory.personal = (1..=count)
        .map(|id| {
            (
                Uuid::from_u128(id),
                (Uuid::from_u128(1_000 + id), Uuid::from_u128(2_000 + id)),
            )
        })
        .collect();
    Ok((event, directory))
}

async fn drain_as_peer(
    db: &TestDatabase,
    interrupted: &InterruptedDrain,
    count: usize,
) -> Result<BTreeSet<Uuid>> {
    interrupted.reached().await?;
    let peer = InProcessLiveBus::default();
    let mut peer_stream = peer.subscribe().await?;
    peer.drain(&db.database, Duration::ZERO).await?;
    let scopes = hints_for(&mut peer_stream, "inbox", count).await?;
    assert!(
        peer_stream.next().now_or_never().is_none(),
        "the peer drains only committed recipient hints"
    );
    peer.drain(&db.database, Duration::ZERO).await?;
    assert!(
        peer_stream.next().now_or_never().is_none(),
        "a peer already emptied the outbox"
    );
    Ok(scopes)
}

/// Holds the job in its drain after its first commit that publishes an Inbox hint.
#[derive(Default)]
pub(super) struct InterruptedDrain {
    bus: InProcessLiveBus,
    inbox_published: AtomicBool,
    interrupted: AtomicBool,
    reached: Notify,
    release: Notify,
}

impl InterruptedDrain {
    pub async fn reached(&self) -> Result<()> {
        timeout(WAIT, self.reached.notified())
            .await
            .context("the notification job did not reach its postcommit drain")
    }

    pub async fn stop(&self, running: RunningJobs) -> Result<()> {
        let mut stop = pin!(running.stop());
        let pending = poll!(stop.as_mut()).is_pending();
        self.release.notify_one();
        if pending {
            timeout(WAIT, stop)
                .await
                .context("the stopped runner must release its lease")?;
        }
        Ok(())
    }
}

impl LiveBus for InterruptedDrain {
    fn capabilities(&self) -> LiveBusCapabilities {
        self.bus.capabilities()
    }

    fn publish<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        hints: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.bus.publish(transaction, hints).await?;
            if hints.iter().any(|hint| hint.kinds.contains(INBOX_KIND)) {
                self.inbox_published.store(true, Ordering::Relaxed);
            }
            Ok(())
        })
    }

    fn drain<'a>(&'a self, database: &'a Database, age: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if self.inbox_published.load(Ordering::Relaxed)
                && !self.interrupted.swap(true, Ordering::Relaxed)
            {
                self.reached.notify_one();
                self.release.notified().await;
                return Err(HandlerFailure {
                    code: "example_bus_unready",
                    step: Some("drain"),
                }
                .into());
            }
            self.bus.drain(database, age).await
        })
    }

    fn announce(&self, presence: Presence) -> BoxFuture<'_, Result<()>> {
        self.bus.announce(presence)
    }

    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        self.bus.wake()
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        self.bus.subscribe()
    }
}

async fn run(db: &TestDatabase, consumer: Arc<dyn ChangeConsumer>) -> Result<RunningJobs> {
    let job = LogConsumerJob::new(consumer, EventWake::default(), Arc::new(SystemClock))?;
    let observed = ObservedJob {
        job,
        finished: Notify::new(),
        run_entries: AtomicUsize::new(0),
    };
    Ok(JobRunner::start(db.runner_settings(), vec![Arc::new(observed)]).await?)
}

fn observed(handler: Arc<NotificationConsumer>) -> Arc<ObservedHandler> {
    Arc::new(ObservedHandler {
        handler,
        event_id: None,
        cursors: Mutex::default(),
    })
}

#[expect(
    clippy::print_stderr,
    reason = "Test timing records are captured and shown when a recovery scenario fails."
)]
fn timed<'a, T: Send + 'a>(
    step: String,
    future: BoxFuture<'a, Result<T>>,
) -> BoxFuture<'a, Result<T>> {
    Box::pin(async move {
        let started = Instant::now();
        eprintln!("notification timing: {step} started");
        let result = future.await;
        eprintln!(
            "notification timing: {step} elapsed={:?} error={:?}",
            started.elapsed(),
            result.as_ref().err()
        );
        result
    })
}

struct ObservedJob {
    job: LogConsumerJob,
    finished: Notify,
    run_entries: AtomicUsize,
}

impl Job for ObservedJob {
    fn key(&self) -> &str {
        self.job.key()
    }

    fn role(&self) -> ProcessRole {
        self.job.role()
    }

    fn mode(&self) -> RunMode {
        self.job.mode()
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let run = self.run_entries.fetch_add(1, Ordering::Relaxed) + 1;
            let result = timed(
                format!("job {} run={run}", self.key()),
                self.job.run(context),
            )
            .await;
            self.finished.notify_one();
            result
        })
    }
}

struct ObservedHandler {
    handler: Arc<NotificationConsumer>,
    event_id: Option<Uuid>,
    cursors: Mutex<Vec<Option<Uuid>>>,
}

impl ChangeConsumer for ObservedHandler {
    fn name(&self) -> &str {
        self.handler.name()
    }

    fn after_commit(&self) -> Option<&dyn LogHandler> {
        Some(self)
    }
}

impl LogHandler for ObservedHandler {
    fn job_key(&self) -> Option<&str> {
        self.handler.job_key()
    }

    fn handler_version(&self) -> HandlerVersion {
        self.handler.handler_version()
    }

    fn lease_key(&self) -> LeaseKey {
        self.handler.lease_key()
    }

    fn start(&self) -> Start {
        self.handler.start()
    }

    fn versions(&self, kind: &str) -> Option<&[i16]> {
        self.handler.versions(kind)
    }

    fn read<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<Parts>> {
        timed(
            format!("read events={}", events.len()),
            self.handler.read(database, events),
        )
    }

    fn apply<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        event: &'a Event,
        read: &'a Parts,
        after: Option<Uuid>,
    ) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async move {
            if Some(event.id) == self.event_id {
                self.cursors
                    .lock()
                    .map_err(|error| anyhow::anyhow!("{error}"))?
                    .push(after);
            }
            timed(
                format!("apply event={} after={after:?}", event.id),
                self.handler.apply(transaction, event, read, after),
            )
            .await
        })
    }

    fn committed<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        timed(
            format!("committed events={}", events.len()),
            self.handler.committed(database, events),
        )
    }

    fn resync<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        timed(
            format!("resync events={}", events.len()),
            self.handler.resync(database, events),
        )
    }
}
