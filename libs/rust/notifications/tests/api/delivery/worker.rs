use std::collections::BTreeMap;
use std::convert::Infallible;
use std::slice::from_ref;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_config::Checks;
use lorebay_core::{Actor, ActorChannel, ActorKind, Event, RecordRef};
use lorebay_live::InProcessLiveBus;
use lorebay_messages::{AccountLanguage, Locale, Message};
use lorebay_notifications::{
    AccountStop, Action, AddressRead, AddressedSend, Category, Channel, CurrentNotification,
    Delivery, DeliveryIntent, DeliverySettings, DeliveryState, EmailClass, EmailPace, EmailRule,
    EmailSettings, EmailsConfig, EventPolicy, Fields, Link, NotificationClass,
    NotificationConsumer, NotificationFacts, NotificationType, Notifier, NotifierCapabilities,
    RenderContext, RenderedEmail, RenderedText, TypeHandler, TypeRegistry, UpdateKind, core_types,
    list_deliveries, retry_at,
};
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tokio::task::{spawn_blocking, yield_now};
use tokio::time::{self, timeout};
use uuid::Uuid;

use super::{
    CONFIRM, CONFIRM_ADDRESS, PREVIOUS, TEST_ADDRESS, account_mail, addressed_event, declaration,
    delivery_when, email_pipeline, queue_mail, queue_through,
};
use crate::batching::{asked, batch_declaration};
use crate::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, WAIT, moment, named, run_worker,
    seed_directory, seed_tenant, until, with_database, worker_settings,
};
use crate::pipeline::{Directory, fan_out, set_unavailable_kept_reader};
use crate::unsubscribe::keys;

const RECOVERING_READER: u128 = 5;
const KEPT_UNREADABLE_READER: u128 = 6;
const CONFIRM_REASON: &str = "You received this email to confirm access.";
const QUEUED_ROLE: &str = "invited";
const WAITING_EMAILS: u128 = 200;

/// One account email due for each of `count` people.
fn waiting_mail(count: u128, at: DateTime<Utc>) -> Result<(Vec<Event>, Directory)> {
    let mut events = Vec::new();
    let mut directory = Directory::default();
    for number in 1..=count {
        let (event, one) = account_mail(number, at)?;
        let account = event.account_id.context("missing account")?;
        let address = format!("reader{number}@example.test");
        directory.addresses.insert(account, address);
        directory
            .zones
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(account, "UTC".into());
        directory.current.extend(one.current);
        events.push(event);
    }
    Ok((events, directory))
}

/// Waits on real time for `done` while tokio's clock is paused, moving that clock by `nudge` at most.
async fn paused_until(mut nudge: Duration, missing: &str, done: impl Fn() -> bool) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let step = Duration::from_millis(1);
    while !done() {
        ensure!(Instant::now() < deadline, "{missing}");
        if !nudge.is_zero() {
            // A timer set for now is rounded up to the next millisecond.
            time::advance(step).await;
            nudge = nudge.saturating_sub(step);
        }
        yield_now().await;
    }
    Ok(())
}

/// Runs `scenario` with tokio's clock paused; a held blocking task stops it moving by itself.
async fn with_paused_time(scenario: impl AsyncFnOnce() -> Result<()>) -> Result<()> {
    time::pause();
    let (release, held) = mpsc::channel::<()>();
    let hold = spawn_blocking(move || held.recv());
    let outcome = scenario().await;
    drop(release);
    let _released = hold.await;
    time::resume();
    outcome
}

#[tokio::test]
async fn worker_sends_200_waiting_emails_without_waiting_for_next_round() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let (events, directory) = waiting_mail(WAITING_EMAILS, start)?;
        queue_mail(db, core_types(), &directory, &clock, &events).await?;
        let provider = Arc::new(ParkedNotifier::new(Delivery::Sent { message: None }));
        let settings = worker_settings(directory, clock.clone(), provider.clone(), None)?;
        with_paused_time(async || {
            let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
            paused_until(
                EmailSettings::default().email_claim / 2,
                "first email was not claimed",
                || provider.in_send.available_permits() > 0,
            )
            .await?;
            provider.finish.add_permits(WAITING_EMAILS as usize);
            let count = || provider.in_send.available_permits() as u128;
            // Less than a round in all, so only the first round ever comes.
            let sent = paused_until(
                Duration::ZERO,
                "remaining waiting emails were not sent in one round",
                || count() == WAITING_EMAILS,
            )
            .await
            .with_context(|| format!("only {} sent in one round", count()));
            jobs.stop().await;
            sent
        })
        .await
    })
    .await
}

#[tokio::test]
async fn worker_waits_for_configured_email_claim_between_rounds() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let (events, directory) = waiting_mail(2, start)?;
        queue_mail(db, core_types(), &directory, &clock, from_ref(&events[0])).await?;
        let provider = Arc::new(ParkedNotifier::new(Delivery::Sent { message: None }));
        let mut settings =
            worker_settings(directory.clone(), clock.clone(), provider.clone(), None)?;
        settings.emails.email_claim = Duration::from_secs(5);
        with_paused_time(async || {
            let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
            let result =
                drive_email_claim_cadence(db, &directory, &clock, &provider, &events).await;
            provider.finish.add_permits(2);
            jobs.stop().await;
            result
        })
        .await
    })
    .await
}

async fn drive_email_claim_cadence(
    db: &TestDatabase,
    directory: &Directory,
    clock: &Arc<TestClock>,
    provider: &ParkedNotifier,
    events: &[Event],
) -> Result<()> {
    let first = events[0].account_id.context("missing account")?;
    let started = || provider.in_send.available_permits();
    paused_until(
        Duration::from_millis(5),
        "first email was not claimed",
        || started() == 1,
    )
    .await?;
    provider.finish.add_permits(1);
    let deadline = Instant::now() + Duration::from_secs(60);
    while list_deliveries(db.database.connection(), first)
        .await?
        .iter()
        .all(|row| row.state != DeliveryState::Sent)
    {
        ensure!(
            Instant::now() < deadline,
            "first email did not reach DeliveryState::Sent"
        );
        yield_now().await;
    }
    queue_mail(db, core_types(), directory, clock, from_ref(&events[1])).await?;
    time::advance(Duration::from_secs(4)).await;
    for _ in 0..10 {
        db.database.write(async |_| Ok::<_, Infallible>(())).await?;
        yield_now().await;
    }
    assert_eq!(started(), 1);
    time::advance(Duration::from_millis(1_100)).await;
    paused_until(
        Duration::from_millis(5),
        "second email was not claimed after email_claim elapsed",
        || started() == 2,
    )
    .await
}

/// A worker with one place, whose provider parks each send until it is let through.
struct OnePlace {
    clock: Arc<TestClock>,
    provider: Arc<ParkedNotifier>,
    settings: DeliverySettings,
    /// The reader of the last email, which is given up at `given_up_at`.
    last: Uuid,
    given_up_at: DateTime<Utc>,
}

/// Queues `waiting` emails, then one more that is claimed after them and tried for only a minute.
async fn one_place(db: &TestDatabase, waiting: u128) -> Result<OnePlace> {
    let start = AT.parse::<DateTime<Utc>>()?;
    let clock = Arc::new(TestClock::new(start));
    let (events, directory) = waiting_mail(waiting, start)?;
    queue_mail(db, core_types(), &directory, &clock, &events).await?;
    let due = start + TimeDelta::seconds(1);
    clock.set(due);
    let (event, one) = account_mail(waiting + 1, due)?;
    let mut pipeline = email_pipeline(
        one,
        Arc::new(InProcessLiveBus::new(100)),
        clock.clone(),
        vec![EmailClass::Security],
    );
    pipeline.emails.keep_trying_for = Duration::from_secs(60);
    let types = Arc::new(TypeRegistry::new(core_types())?);
    let producer = NotificationConsumer::new(types, pipeline);
    queue_through(db, &producer, from_ref(&event)).await?;
    let provider = Arc::new(ParkedNotifier::new(Delivery::Sent { message: None }));
    let mut settings = worker_settings(directory, clock.clone(), provider.clone(), None)?;
    settings.emails.send_at_once = 1;
    Ok(OnePlace {
        clock,
        provider,
        settings,
        last: event.account_id.context("missing account")?,
        given_up_at: due + TimeDelta::seconds(60),
    })
}

#[tokio::test]
async fn refill_leaves_expired_mail_to_next_round() -> Result<()> {
    with_database(async |db| {
        let place = one_place(db, 2).await?;
        with_paused_time(async || {
            let types = TypeRegistry::new(core_types())?;
            let jobs = run_worker(db, types, place.settings.clone()).await?;
            let started = || place.provider.in_send.available_permits();
            let result = async {
                paused_until(
                    EmailSettings::default().email_claim / 2,
                    "first email was not claimed",
                    || started() == 1,
                )
                .await?;
                place.clock.set(place.given_up_at);
                place.provider.finish.add_permits(1);
                // No round comes while the clock stands, so a refill claims the second email.
                paused_until(
                    Duration::ZERO,
                    "refill did not claim the second email",
                    || started() == 2,
                )
                .await?;
                let rows = list_deliveries(db.database.connection(), place.last).await?;
                assert_eq!(rows[0].state, DeliveryState::Pending);
                Ok(())
            }
            .await;
            place.provider.finish.add_permits(1);
            jobs.stop().await;
            result
        })
        .await
    })
    .await
}

#[tokio::test]
async fn round_expires_mail_when_no_place_is_free() -> Result<()> {
    with_database(async |db| {
        let place = one_place(db, 1).await?;
        let types = TypeRegistry::new(core_types())?;
        let jobs = run_worker(db, types, place.settings.clone()).await?;
        let result = async {
            timeout(WAIT, place.provider.in_send.acquire())
                .await??
                .forget();
            place.clock.set(place.given_up_at);
            let failed = delivery_when(db, place.last, |row| row.state == DeliveryState::Failed);
            let failed = failed.await?;
            assert_eq!(
                (failed.attempts, failed.reason.as_deref()),
                (0, Some("expired"))
            );
            Ok(())
        }
        .await;
        place.provider.finish.add_permits(1);
        jobs.stop().await;
        result
    })
    .await
}

/// The next try after the provider put off try `attempts` with status `500 + attempts`.
async fn put_off(db: &TestDatabase, account: Uuid, attempts: i16) -> Result<DateTime<Utc>> {
    let row = delivery_when(db, account, |row| {
        row.provider_status == Some(500 + attempts)
    })
    .await?;
    Ok(row.next_attempt_at)
}

/// Checks each of five waits against 2.5 minutes, then moves the clock an hour past `start`.
async fn put_off_five_times(
    db: &TestDatabase,
    clock: &TestClock,
    account: Uuid,
    start: DateTime<Utc>,
) -> Result<()> {
    let mut tried_at = start;
    for attempts in 1..=5 {
        let next = put_off(db, account, attempts).await?;
        assert!(next - tried_at <= TimeDelta::seconds(150));
        tried_at = next;
        clock.set(if attempts < 5 {
            next
        } else {
            start + TimeDelta::hours(1)
        });
    }
    Ok(())
}

/// The settings of a server that sets `keep_trying_for` to an hour and nothing else.
fn hour_of_trying() -> Result<EmailSettings> {
    let mut checks = Checks::new(Vec::new());
    let config = EmailsConfig::builder().keep_trying_for(Some("1h".into()));
    let emails = config.build().check(&mut checks.root().group("emails"));
    checks.finish()?;
    Ok(emails)
}

#[test]
fn retry_wait_varies_at_longest_without_passing_it() -> Result<()> {
    let now = AT.parse::<DateTime<Utc>>()?;
    let emails = hour_of_trying()?;
    let longest = TimeDelta::seconds(150);
    // The fourth wait doubles past the longest; the fortieth overflows the doubling.
    for attempts in [4, 40] {
        let waits: Vec<_> = (0..32)
            .map(|_| retry_at(now, now + TimeDelta::hours(1), attempts, None, &emails) - now)
            .collect();
        assert!(waits.iter().all(|wait| *wait <= longest));
        assert!(waits.iter().any(|wait| *wait < longest));
    }
    Ok(())
}

#[test]
fn retry_at_takes_jitter_over_100_percent_as_100() -> Result<()> {
    let now = AT.parse::<DateTime<Utc>>()?;
    let emails = EmailSettings::builder().retry_jitter(250_u32).build();
    for _ in 0..32 {
        let next = retry_at(now, now + TimeDelta::hours(24), 1, None, &emails);
        assert!((now..=now + TimeDelta::seconds(60)).contains(&next));
    }
    Ok(())
}

#[tokio::test]
async fn retry_waits_and_gives_up_by_keep_trying_for() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let (event, directory) = account_mail(1, start)?;
        let account = event.account_id.context("missing account")?;
        let emails = hour_of_trying()?;
        let mut pipeline = email_pipeline(
            directory.clone(),
            Arc::new(InProcessLiveBus::new(100)),
            clock.clone(),
            vec![EmailClass::Security],
        );
        pipeline.emails = emails;
        let types = Arc::new(TypeRegistry::new(core_types())?);
        let producer = NotificationConsumer::new(types, pipeline);
        queue_through(db, &producer, from_ref(&event)).await?;
        let answers = (501..=505).map(|status| Delivery::Retry {
            wait: None,
            status: Some(status),
        });
        let notifier = Arc::new(CapturingNotifier::answering(answers));
        let mut settings = worker_settings(directory, clock.clone(), notifier.clone(), None)?;
        settings.emails = emails;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let result = async {
            put_off_five_times(db, &clock, account, start).await?;
            let failed =
                delivery_when(db, account, |row| row.state == DeliveryState::Failed).await?;
            assert_eq!(failed.reason.as_deref(), Some("expired"));
            assert_eq!(notifier.emails().len(), 5);
            Ok(())
        }
        .await;
        jobs.stop().await;
        result
    })
    .await
}

#[tokio::test]
async fn retry_expires_at_deadline_with_unbounded_provider_wait() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let (mut event, mut directory) = account_mail(1, start)?;
        event.kind = "account.email_changed".into();
        event.metadata.insert("via".into(), json!("password"));
        let account = event.account_id.context("missing account")?;
        directory.previous.insert(event.id, PREVIOUS.into());
        queue_mail(db, core_types(), &directory, &clock, from_ref(&event)).await?;
        let notifier = Arc::new(CapturingNotifier::answering([Delivery::Retry {
            wait: Some(Duration::from_secs(u64::MAX)),
            status: Some(u16::MAX),
        }]));
        let settings = worker_settings(directory, clock.clone(), notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let result = async {
            let retry = delivery_when(db, account, |row| {
                row.reason.as_deref() == Some("provider_retry")
            })
            .await?;
            let deadline = start + TimeDelta::hours(24);
            assert_eq!(retry.next_attempt_at, deadline);
            assert_eq!(retry.address.as_deref(), Some(PREVIOUS));
            assert_eq!(retry.provider_status, None);

            clock.set(deadline);
            let expired =
                delivery_when(db, account, |row| row.state == DeliveryState::Failed).await?;
            assert_eq!(
                (expired.attempts, expired.reason.as_deref()),
                (1, Some("expired"))
            );
            assert!(expired.address.is_none());
            assert_eq!(notifier.emails().len(), 1);
            assert_eq!(notifier.emails()[0].to, PREVIOUS);
            Ok(())
        }
        .await;
        jobs.stop().await;
        result
    })
    .await
}

#[tokio::test]
async fn stale_outcome_leaves_new_claim_settlement_intact() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let (event, directory) = account_mail(1, start)?;
        let account = event.account_id.context("missing account")?;
        queue_mail(db, core_types(), &directory, &clock, from_ref(&event)).await?;
        let parked = Arc::new(ParkedNotifier::new(Delivery::Failed {
            reason: "provider_rejected".into(),
            status: Some(550),
        }));
        let settings = worker_settings(directory.clone(), clock.clone(), parked.clone(), None)?;
        let older = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        timeout(WAIT, parked.in_send.acquire()).await??.forget();

        let fresh = Arc::new(ParkedNotifier::new(Delivery::Sent {
            message: Some("fresh-claim".into()),
        }));
        let settings = worker_settings(directory, clock.clone(), fresh.clone(), None)?;
        clock.set(start + TimeDelta::seconds(120));
        let newer = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let started = timeout(WAIT, fresh.in_send.acquire()).await;
        parked.finish.add_permits(1);
        older.stop().await;
        let pending = list_deliveries(db.database.connection(), account).await;
        fresh.finish.add_permits(1);
        newer.stop().await;

        started??.forget();
        assert_eq!(parked.completed.load(Ordering::SeqCst), 1);
        let pending = pending?;
        assert_eq!(
            (
                pending[0].state,
                pending[0].attempts,
                pending[0].reason.as_deref()
            ),
            (DeliveryState::Pending, 2, None),
            "An outcome from the earlier attempt must leave the still-pending new claim alone"
        );
        let settled = list_deliveries(db.database.connection(), account).await?;
        assert_eq!(
            (settled[0].state, settled[0].provider_message.as_deref()),
            (DeliveryState::Sent, Some("fresh-claim"))
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn mail_from_before_restart_is_skipped_and_newer_mail_is_sent() -> Result<()> {
    with_database(async |db| {
        let restarted = AT.parse::<DateTime<Utc>>()?;
        let (events, directory) = asks_around(restarted)?;
        let account = Uuid::from_u128(1);
        seed_directory(db, events[0].tenant_id, &directory).await?;
        let clock = Arc::new(TestClock::new(restarted + TimeDelta::minutes(5)));
        queue_mail(db, vec![batch_declaration()], &directory, &clock, &events).await?;

        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier, Some(keys()?))?;
        let registry = TypeRegistry::new(vec![batch_declaration()])?;
        let jobs = run_worker(db, registry, settings).await?;
        let rows = settled(db, account).await;
        jobs.stop().await;

        let mut outcomes: Vec<_> = rows?
            .into_iter()
            .map(|row| (row.purpose, row.state, row.reason))
            .collect();
        outcomes.sort_by(|left, right| (&left.0, &left.2).cmp(&(&right.0, &right.2)));
        let sent = |purpose: &str| (purpose.to_owned(), DeliveryState::Sent, None);
        let stale = (
            "request".to_owned(),
            DeliveryState::Skipped,
            Some("account_stopped".to_owned()),
        );
        assert_eq!(
            outcomes,
            [
                sent("batched"),
                sent("request"),
                stale.clone(),
                stale.clone(),
                stale.clone(),
                stale,
            ],
            "the summary's hour began before the restart, and its cause came after"
        );
        Ok(())
    })
    .await
}

/// Six asks in one hour, four before the restart and two after, for one restarted account.
fn asks_around(restarted: DateTime<Utc>) -> Result<(Vec<Event>, Directory)> {
    let (template, mut directory) = fan_out(1)?;
    let account = Uuid::from_u128(1);
    let agent = Uuid::now_v7();
    let events = [-10, -10, -10, -10, 1, 2]
        .into_iter()
        .map(|minutes| asked(&template, agent, restarted + TimeDelta::minutes(minutes)))
        .collect::<Result<Vec<_>>>()?;
    let ready = CurrentNotification::Ready(NotificationFacts::default());
    for event in &events {
        directory.current.insert((account, event.id), ready.clone());
    }
    let tenant = template.tenant_id.context("missing org")?;
    let names = BTreeMap::from([(agent, named("Harbor")), (tenant, named("Acme"))]);
    let summary = NotificationFacts::builder().names(names).build();
    directory
        .summaries
        .insert((account, agent), CurrentNotification::Ready(summary));
    directory.addresses.insert(account, TEST_ADDRESS.into());
    directory
        .zones
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(account, "UTC".into());
    directory
        .stops
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(account, AccountStop::Restarted { at: restarted });
    Ok((events, directory))
}

#[tokio::test]
async fn stopped_account_gets_account_security_notice_but_not_agent_sign_in_notice() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let (password, mut directory) = account_mail(1, start)?;
        let account = password.account_id.context("missing account")?;
        let sign_in = agent_sign_in(&mut directory, account)?;
        directory
            .stops
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(account, AccountStop::Stopped);
        seed_directory(db, sign_in.tenant_id, &directory).await?;
        let clock = Arc::new(TestClock::new(start));
        queue_mail(db, core_types(), &directory, &clock, &[password, sign_in]).await?;

        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier, None)?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let rows = settled(db, account).await;
        jobs.stop().await;

        let mut outcomes: Vec<_> = rows?
            .into_iter()
            .map(|row| (row.type_key, row.state, row.reason))
            .collect();
        outcomes.sort_by(|left, right| left.0.cmp(&right.0));
        assert_eq!(
            outcomes,
            [
                (
                    "account.password_changed".to_owned(),
                    DeliveryState::Sent,
                    None
                ),
                (
                    "agents.new_sign_in".to_owned(),
                    DeliveryState::Skipped,
                    Some("account_stopped".to_owned())
                ),
            ]
        );
        Ok(())
    })
    .await
}

fn agent_sign_in(directory: &mut Directory, account: Uuid) -> Result<Event> {
    let (person, tenant) = (Uuid::now_v7(), Uuid::now_v7());
    let mut event = moment(
        "agent_sign_in.created",
        "CreateAgentSignIn",
        serde_json::Map::new(),
    )?;
    event.tenant_id = Some(tenant);
    event.recipients = vec![person];
    let connection = RecordRef::builder()
        .id(Uuid::now_v7())
        .kind("agent_sign_in");
    event.refs.record = Some(connection.build());
    let agent = RecordRef::builder().id(Uuid::now_v7()).kind("agent");
    event.refs.outermost = Some(agent.build());
    directory.accounts.insert(person, account);
    let ready = CurrentNotification::Ready(NotificationFacts::default());
    directory.current.insert((account, event.id), ready);
    Ok(event)
}

async fn settled(db: &TestDatabase, account: Uuid) -> Result<Vec<DeliveryIntent>> {
    until(async || {
        let rows = list_deliveries(db.database.connection(), account).await?;
        let done = rows.iter().all(|row| row.state != DeliveryState::Pending);
        Ok(done.then_some(rows))
    })
    .await
}

struct ParkedNotifier {
    in_send: Semaphore,
    finish: Semaphore,
    outcome: Delivery,
    completed: AtomicUsize,
}

impl ParkedNotifier {
    fn new(outcome: Delivery) -> Self {
        Self {
            in_send: Semaphore::new(0),
            finish: Semaphore::new(0),
            outcome,
            completed: AtomicUsize::new(0),
        }
    }
}

impl Notifier for ParkedNotifier {
    fn capabilities(&self) -> NotifierCapabilities {
        NotifierCapabilities {
            channels: self.channels(),
            classes: vec![EmailClass::Security],
        }
    }

    fn channels(&self) -> Vec<Channel> {
        vec![Channel::Email]
    }

    fn from(&self, _class: EmailClass) -> Option<&str> {
        Some("Lorebay <parked@example.test>")
    }

    fn deliver<'a>(&'a self, _mail: &'a RenderedEmail) -> BoxFuture<'a, Delivery> {
        Box::pin(async move {
            self.in_send.add_permits(1);
            let _guard = self.finish.acquire().await;
            self.completed.fetch_add(1, Ordering::SeqCst);
            self.outcome.clone()
        })
    }
}

#[tokio::test]
async fn recheck_isolates_unavailable_denied_missing_and_resolved_recipient_facts() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let (mut event, mut directory) = fan_out(KEPT_UNREADABLE_READER)?;
        event.kind = "test.request_recheck".into();
        event.occurred_at = start;
        let released = declaration(
            &event.kind,
            NotificationClass::Activity {
                category: Some(Category::WaitingOnYou),
            },
            EmailRule::ByCategory {
                pace: EmailPace::Batched,
            },
        );
        set_recheck_facts(&mut directory, event.id);
        set_unavailable_reader(&directory, Some(Uuid::from_u128(RECOVERING_READER)));
        set_unavailable_kept_reader(&directory, Some(Uuid::from_u128(KEPT_UNREADABLE_READER)));
        seed_directory(db, event.tenant_id, &directory).await?;
        queue_mail(
            db,
            vec![released.clone()],
            &directory,
            &clock,
            from_ref(&event),
        )
        .await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(
            directory.clone(),
            clock.clone(),
            notifier.clone(),
            Some(keys()?),
        )?;
        let jobs = run_worker(db, TypeRegistry::new(vec![released])?, settings).await?;
        let result: Result<()> = async {
            assert_recipient_outcomes(db).await?;
            let retries = observe_read_retries(db, start).await?;
            assert_eq!(
                notifier.emails().len(),
                1,
                "Readers with unreadable current or kept facts get no email before recovery"
            );
            set_unavailable_reader(&directory, None);
            set_unavailable_kept_reader(&directory, None);
            let latest = retries.iter().map(|retry| retry.next_attempt_at).max();
            clock.set(latest.context("both readers retry")?);

            assert_settles_after_recovery(db, &retries).await
        }
        .await;
        jobs.stop().await;
        result?;
        assert_recheck_emails(&notifier.emails())
    })
    .await
}

fn set_recheck_facts(directory: &mut Directory, event_id: Uuid) {
    for (number, state) in [
        (
            1,
            Some(CurrentNotification::Ready(NotificationFacts {
                comment: None,
                identical_open_requests: 3,
                ..NotificationFacts::default()
            })),
        ),
        (2, Some(CurrentNotification::Denied)),
        (3, None),
        (4, Some(CurrentNotification::Resolved)),
        (
            RECOVERING_READER,
            Some(CurrentNotification::Ready(NotificationFacts {
                comment: None,
                identical_open_requests: 2,
                ..NotificationFacts::default()
            })),
        ),
        (
            KEPT_UNREADABLE_READER,
            Some(CurrentNotification::Ready(NotificationFacts {
                comment: None,
                identical_open_requests: 4,
                ..NotificationFacts::default()
            })),
        ),
    ] {
        let account = Uuid::from_u128(number);
        directory
            .addresses
            .insert(account, format!("reader-{number}@example.test"));
        directory
            .zones
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(account, "UTC".into());
        if let Some(state) = state {
            directory.current.insert((account, event_id), state);
        }
    }
}

fn set_unavailable_reader(directory: &Directory, account: Option<Uuid>) {
    *directory
        .unavailable_reader
        .write()
        .unwrap_or_else(PoisonError::into_inner) = account;
}

async fn assert_settles_after_recovery(
    db: &TestDatabase,
    retries: &[DeliveryIntent],
) -> Result<()> {
    for retry in retries {
        let sent = delivery_when(db, retry.recipient_id, |row| {
            row.state == DeliveryState::Sent
        })
        .await?;
        assert_eq!(
            (sent.id, sent.attempts, sent.reason),
            (retry.id, 2, None),
            "A fresh scoped read lets the original intent settle after recovery"
        );
    }
    Ok(())
}

fn assert_recheck_emails(emails: &[RenderedEmail]) -> Result<()> {
    assert_eq!(
        emails.len(),
        3,
        "Only the three ready readers receive a message"
    );
    assert_eq!(
        emails[0].to, "reader-1@example.test",
        "The ready reader's message leaves before any recovery"
    );
    for (number, identical) in [(1, 3), (RECOVERING_READER, 2), (KEPT_UNREADABLE_READER, 4)] {
        let to = format!("reader-{number}@example.test");
        let email = emails
            .iter()
            .find(|email| email.to == to)
            .with_context(|| format!("reader {number} receives a message"))?;
        assert!(
            email.text.contains(&format!(
                "{identical} identical requests are waiting on you."
            )),
            "Each reader's message counts its own identical requests"
        );
    }
    Ok(())
}

async fn assert_recipient_outcomes(db: &TestDatabase) -> Result<()> {
    for (number, state, reason) in [
        (1, DeliveryState::Sent, None),
        (2, DeliveryState::Skipped, Some("no_access")),
        (3, DeliveryState::Pending, Some("core_unavailable")),
        (4, DeliveryState::Skipped, Some("resolved")),
    ] {
        let row = delivery_when(db, Uuid::from_u128(number), |row| {
            row.state == state && row.reason.as_deref() == reason
        })
        .await
        .with_context(|| format!("recipient {number} reaches {state:?}/{reason:?}"))?;
        assert_eq!(row.attempts, 1);
    }
    Ok(())
}

async fn observe_read_retries(
    db: &TestDatabase,
    start: DateTime<Utc>,
) -> Result<Vec<DeliveryIntent>> {
    let mut retries = Vec::new();
    for number in [RECOVERING_READER, KEPT_UNREADABLE_READER] {
        let retry = delivery_when(db, Uuid::from_u128(number), |row| {
            row.state == DeliveryState::Pending && row.reason.as_deref() == Some("core_unavailable")
        })
        .await
        .with_context(|| format!("reader {number}'s failed read retries instead of sending"))?;
        assert_eq!(retry.attempts, 1);
        let delay = retry.next_attempt_at - start;
        assert!(
            (TimeDelta::seconds(24)..=TimeDelta::seconds(36)).contains(&delay),
            "The first read failure schedules the jittered backoff before the claim expires"
        );
        retries.push(retry);
    }
    Ok(retries)
}

#[tokio::test]
async fn worker_fails_without_sending_when_captured_address_is_invalid() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let (mut changed, mut directory) = account_mail(1, start)?;
        changed.kind = "account.email_changed".into();
        changed.metadata.insert("via".into(), json!("password"));
        let account = changed.account_id.context("missing account")?;
        directory.previous.insert(changed.id, "  ".into());

        let (addressed, record) = addressed_event()?;
        let authority = Arc::new(RecordAuthority {
            attempt: AtomicUsize::new(0),
            policy_saw_queued_role: AtomicBool::new(false),
            owed: record,
            address: "bad\raddress@example.test",
            sender: Uuid::nil(),
            read_ends_at: None,
        });
        let mut notice = declaration(
            CONFIRM,
            NotificationClass::Activity { category: None },
            EmailRule::Always {
                footer: "Lorebay always sends confirmation emails.".into(),
                listed: None,
                pace: EmailPace::AtOnce,
            },
        );
        notice.address = Some(authority.clone());
        let mut types = core_types();
        types.push(notice);
        seed_tenant(db, addressed.tenant_id.context("missing tenant")?).await?;
        queue_mail(db, types.clone(), &directory, &clock, &[changed, addressed]).await?;

        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(types)?, settings).await?;
        let outcome = async {
            for recipient in [account, record] {
                let row =
                    delivery_when(db, recipient, |row| row.state != DeliveryState::Pending).await?;
                assert_eq!(
                    (row.state, row.attempts, row.reason.as_deref()),
                    (DeliveryState::Failed, 1, Some("no_verified_email"))
                );
                assert!(row.address.is_none());
            }
            Ok::<_, anyhow::Error>(())
        }
        .await;
        jobs.stop().await;
        outcome?;
        assert!(notifier.emails().is_empty());
        assert_eq!(authority.attempt.load(Ordering::SeqCst), 0);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn addressed_retry_rereads_action_and_ended_record_skips() -> Result<()> {
    with_database(async |db| {
        let (event, record_id) = addressed_event()?;
        let start = event.occurred_at;
        let clock = Arc::new(TestClock::new(start));
        let directory = Directory::default();
        let authority = Arc::new(RecordAuthority {
            attempt: AtomicUsize::new(0),
            policy_saw_queued_role: AtomicBool::new(false),
            owed: record_id,
            address: CONFIRM_ADDRESS,
            sender: event.actor.as_ref().context("missing sender")?.person_id,
            read_ends_at: None,
        });
        let notice = confirm_record_notice(authority.clone());
        let (mut ended, ended_id) = addressed_event()?;
        ended.occurred_at = start;
        seed_tenant(db, event.tenant_id.context("missing tenant")?).await?;
        seed_tenant(db, ended.tenant_id.context("missing tenant")?).await?;
        let events = [event, ended];
        queue_mail(db, vec![notice.clone()], &directory, &clock, &events).await?;
        let notifier = Arc::new(CapturingNotifier::answering([Delivery::Retry {
            wait: None,
            status: None,
        }]));
        let settings = worker_settings(directory, clock.clone(), notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(vec![notice])?, settings).await?;
        let result = async {
            let skipped =
                delivery_when(db, ended_id, |row| row.state == DeliveryState::Skipped).await?;
            assert_eq!(skipped.reason.as_deref(), Some("ended"));
            assert!(skipped.address.is_none());
            let retry = delivery_when(db, record_id, |row| {
                row.reason.as_deref() == Some("provider_retry")
            })
            .await?;
            assert!(
                (start + TimeDelta::seconds(24)..=start + TimeDelta::seconds(36))
                    .contains(&retry.next_attempt_at)
            );
            authority
                .policy_saw_queued_role
                .store(false, Ordering::SeqCst);
            clock.set(retry.next_attempt_at);
            delivery_when(db, record_id, |row| row.state == DeliveryState::Sent).await
        }
        .await;
        jobs.stop().await;
        assert!(result?.address.is_none());
        assert!(
            authority.policy_saw_queued_role.load(Ordering::SeqCst),
            "the retry policy sees the original queued role"
        );
        assert_record_mail(&notifier.emails());
        assert_eq!(authority.attempt.load(Ordering::SeqCst), 2);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn send_does_not_start_when_claim_ends_within_provider_timeout() -> Result<()> {
    with_database(async |db| {
        let (event, record_id) = addressed_event()?;
        let start = event.occurred_at;
        let clock = Arc::new(TestClock::new(start));
        // 5 seconds of the 120-second claim are left, and a send may take 10.
        let authority = Arc::new(RecordAuthority {
            attempt: AtomicUsize::new(0),
            policy_saw_queued_role: AtomicBool::new(false),
            owed: record_id,
            address: CONFIRM_ADDRESS,
            sender: event.actor.as_ref().context("missing sender")?.person_id,
            read_ends_at: Some((clock.clone(), start + TimeDelta::seconds(115))),
        });
        let notice = confirm_record_notice(authority.clone());
        seed_tenant(db, event.tenant_id.context("missing tenant")?).await?;
        let directory = Directory::default();
        queue_mail(db, vec![notice.clone()], &directory, &clock, &[event]).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(vec![notice])?, settings).await?;
        let read =
            until(async || Ok((authority.attempt.load(Ordering::SeqCst) == 1).then_some(()))).await;
        // Stopping waits for the attempt in flight.
        jobs.stop().await;
        read?;
        assert!(notifier.emails().is_empty());
        Ok(())
    })
    .await
}

fn confirm_record_notice(authority: Arc<RecordAuthority>) -> NotificationType {
    let mut notice = declaration(
        CONFIRM,
        NotificationClass::Activity { category: None },
        EmailRule::Always {
            footer: "Lorebay always sends confirmation emails.".into(),
            listed: None,
            pace: EmailPace::AtOnce,
        },
    );
    notice.handler = authority.clone();
    notice.address = Some(authority);
    notice
}

fn assert_record_mail(emails: &[RenderedEmail]) {
    assert_eq!(emails.len(), 2);
    for (index, mail) in emails.iter().enumerate() {
        let token = format!("authority-{}", index + 1);
        let role = if index == 0 { "viewer" } else { "contributor" };
        assert_eq!(mail.to, CONFIRM_ADDRESS);
        assert_eq!(mail.subject, format!("Your access: {role}"));
        assert!(mail.text.contains(&token) && mail.html.contains(&token));
        assert!(mail.text.contains("Sam Ortiz requested access for you."));
        assert!(mail.text.contains(&format!("Your role is {role}.")));
        let (_, footer) = mail.text.split_once(&token).unwrap_or_default();
        assert_eq!(footer.trim(), CONFIRM_REASON);
        assert!(!mail.text.contains("UTC") && !mail.text.contains("Berlin time"));
        assert!(!format!("{mail:?}").contains(&token));
        assert!(mail.unsubscribe.is_none());
    }
}

struct RecordAuthority {
    attempt: AtomicUsize,
    policy_saw_queued_role: AtomicBool,
    owed: Uuid,
    address: &'static str,
    sender: Uuid,
    /// Moves the clock there while the message is read, as a slow read would.
    read_ends_at: Option<(Arc<TestClock>, DateTime<Utc>)>,
}

impl TypeHandler for RecordAuthority {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let sender = event.actor.as_ref()?.person_id;
        Some(Fields(BTreeMap::from([
            ("sender".into(), json!(sender)),
            ("role".into(), json!(QUEUED_ROLE)),
        ])))
    }

    fn policy(&self, fields: &Fields) -> Option<EventPolicy> {
        self.policy_saw_queued_role.store(
            fields.0.get("role").and_then(Value::as_str) == Some(QUEUED_ROLE),
            Ordering::SeqCst,
        );
        None
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let sender = fields.0.get("sender")?.as_str()?.parse().ok()?;
        let name = context.names.get(&sender)?.render(&Locale::ENGLISH)?;
        let role = fields.0.get("role")?.as_str()?;
        Some(
            RenderedText::builder()
                .subject(format!("Your access: {role}"))
                .lines(vec![
                    format!("{name} requested access for you.").into(),
                    format!("Your role is {role}.").into(),
                ])
                .build(),
        )
    }
}

impl AddressRead for RecordAuthority {
    fn address<'a>(&'a self, _event: &'a Event) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async { Ok(Some(self.address.into())) })
    }

    fn reason(&self) -> Option<Message> {
        Some(CONFIRM_REASON.into())
    }

    fn send<'a>(
        &'a self,
        record: Uuid,
        context: &'a RenderContext,
    ) -> BoxFuture<'a, Result<AddressedSend>> {
        Box::pin(async move {
            anyhow::ensure!(
                context.names.is_empty(),
                "addressed records have no person scope"
            );
            if record != self.owed {
                return Ok(AddressedSend::Ended);
            }
            if let Some((clock, end)) = &self.read_ends_at {
                clock.set(*end);
            }
            let attempt = self.attempt.fetch_add(1, Ordering::SeqCst) + 1;
            let mut url = context
                .web_base
                .clone()
                .context("missing web base")?
                .join("confirm")?;
            url.set_query(Some(&format!("authority-{attempt}")));
            let role = if attempt == 1 {
                "viewer"
            } else {
                "contributor"
            };
            Ok(AddressedSend::Owed {
                fields: Fields(BTreeMap::from([("role".into(), json!(role))])),
                names: BTreeMap::from([(self.sender, named("Sam Ortiz"))]),
                language: AccountLanguage::default(),
                action: Some(
                    Action::builder()
                        .sentence(Some("Confirm access.".into()))
                        .link(Some(Link::builder().label("Confirm").url(url).build()))
                        .build(),
                ),
            })
        })
    }
}

#[tokio::test]
async fn extra_policies_deliver_individual_and_batched_summary_emails() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let (notice, account, directory, events) = extra_policy_fixture(start)?;
        seed_directory(db, events[0].tenant_id, &directory).await?;
        queue_mail(db, vec![notice.clone()], &directory, &clock, &events).await?;
        let queued = list_deliveries(db.database.connection(), account).await?;
        assert_extra_policy_intents(&queued, &events[0]);

        let tenant = events[0].tenant_id.context("missing tenant")?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
        let jobs = run_worker(db, TypeRegistry::new(vec![notice])?, settings).await?;
        let settled = until(async || {
            let rows = list_deliveries(db.database.connection(), account).await?;
            Ok(
                (rows.len() == 7 && rows.iter().all(|row| row.state != DeliveryState::Pending))
                    .then_some(rows),
            )
        })
        .await;
        jobs.stop().await;

        let settled = settled?;
        assert!(
            settled.iter().all(|row| row.state == DeliveryState::Sent),
            "every extra-policy email including the batched summary must deliver, got {settled:?}"
        );
        assert_extra_policy_emails(&notifier.emails(), tenant)
    })
    .await
}

fn extra_policy_notice() -> NotificationType {
    let transactional = EventPolicy::builder()
        .class(NotificationClass::Transactional)
        .update_kind(Some(UpdateKind::Result))
        .email(EmailRule::Always {
            footer: "Lorebay always sends urgent notices. You can't turn them off.".into(),
            listed: Some("urgent notices".into()),
            pace: EmailPace::AtOnce,
        })
        .build();
    let batched = EventPolicy::builder()
        .class(NotificationClass::Activity {
            category: Some(Category::WaitingOnYou),
        })
        .update_kind(Some(UpdateKind::Answer))
        .email(EmailRule::ByCategory {
            pace: EmailPace::Batched,
        })
        .build();
    NotificationType::builder()
        .key("test.extra_policy")
        .class(NotificationClass::Activity { category: None })
        .update_kind(Some(UpdateKind::Task))
        .email(EmailRule::Never)
        .extra_policies(vec![transactional.clone(), batched.clone()])
        .moments(BTreeMap::from([("test.extra_policy".into(), vec![1])]))
        .handler(Arc::new(ExtraPolicyNotice {
            transactional,
            batched,
        }))
        .build()
}

fn extra_policy_fixture(
    start: DateTime<Utc>,
) -> Result<(NotificationType, Uuid, Directory, Vec<Event>)> {
    let (template, mut directory) = fan_out(1)?;
    let account = Uuid::from_u128(1);
    let person = *template.recipients.first().context("missing person")?;
    let tenant = template.tenant_id.context("missing tenant")?;
    let agent = Uuid::now_v7();
    let notice = extra_policy_notice();
    directory
        .addresses
        .insert(account, "member@example.test".into());
    directory
        .zones
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(account, "UTC".into());
    directory.summaries.insert(
        (account, agent),
        CurrentNotification::Ready(
            NotificationFacts::builder()
                .names(BTreeMap::from([
                    (agent, named("Harbor")),
                    (tenant, named("Acme")),
                ]))
                .build(),
        ),
    );
    let modes = [
        "never",
        "transactional",
        "batched",
        "batched",
        "batched",
        "batched",
        "batched",
        "batched",
    ];
    let events = modes
        .into_iter()
        .map(|mode| {
            let mut event = template.clone();
            event.id = Uuid::now_v7();
            event.kind = "test.extra_policy".into();
            event.occurred_at = start;
            event.metadata.insert("mode".into(), json!(mode));
            event.actor = Some(
                Actor::builder()
                    .kind(ActorKind::Agent)
                    .person_id(person)
                    .agent_id(agent)
                    .channel(ActorChannel::Mcp)
                    .build(),
            );
            directory.current.insert(
                (account, event.id),
                CurrentNotification::Ready(NotificationFacts::default()),
            );
            event
        })
        .collect();
    Ok((notice, account, directory, events))
}

fn assert_extra_policy_intents(queued: &[DeliveryIntent], never_event: &Event) {
    assert_eq!(queued.len(), 7);
    assert!(
        !queued
            .iter()
            .any(|row| row.source_key == format!("event:{}", never_event.id)),
        "baseline EmailRule::Never queues no delivery row"
    );
    assert_eq!(
        queued
            .iter()
            .filter(|row| row.purpose == "notice" && row.class == EmailClass::Transactional)
            .count(),
        1
    );
    assert_eq!(
        queued
            .iter()
            .filter(|row| row.purpose == "request" && row.class == EmailClass::Activity)
            .count(),
        5
    );
    assert_eq!(
        queued
            .iter()
            .filter(|row| row.purpose == "batched" && row.class == EmailClass::Activity)
            .count(),
        1
    );
}

fn assert_extra_policy_emails(emails: &[RenderedEmail], tenant: Uuid) -> Result<()> {
    assert_eq!(emails.len(), 7);
    let transactional: Vec<_> = emails
        .iter()
        .filter(|mail| mail.class == EmailClass::Transactional)
        .collect();
    assert_eq!(transactional.len(), 1);
    assert_eq!(transactional[0].subject, "Notice transactional");
    assert!(transactional[0].unsubscribe.is_none());

    let batched_individual: Vec<_> = emails
        .iter()
        .filter(|mail| mail.class == EmailClass::Activity && mail.subject == "Notice batched")
        .collect();
    assert_eq!(batched_individual.len(), 5);
    assert!(
        batched_individual
            .iter()
            .all(|mail| mail.unsubscribe.is_some())
    );

    let summary = emails
        .iter()
        .find(|mail| mail.subject == "More from Harbor are waiting")
        .context("missing batched summary email")?;
    assert_eq!(summary.class, EmailClass::Activity);
    assert!(summary.unsubscribe.is_some());
    assert!(summary.text.contains(&format!(
        "Open Waiting on you: https://lorebay.example.com/team/inbox?namespace={tenant}"
    )));
    Ok(())
}

struct ExtraPolicyNotice {
    transactional: EventPolicy,
    batched: EventPolicy,
}

impl TypeHandler for ExtraPolicyNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let mode = event.metadata.get("mode")?.as_str()?;
        Some(Fields(BTreeMap::from([("mode".into(), json!(mode))])))
    }

    fn policy(&self, fields: &Fields) -> Option<EventPolicy> {
        match fields.0.get("mode").and_then(Value::as_str) {
            Some("transactional") => Some(self.transactional.clone()),
            Some("batched") => Some(self.batched.clone()),
            _ => None,
        }
    }

    fn render(&self, fields: &Fields, _context: &RenderContext) -> Option<RenderedText> {
        let mode = fields.0.get("mode")?.as_str()?;
        let words = format!("Notice {mode}");
        Some(
            RenderedText::builder()
                .subject(words.clone())
                .lines(vec![words.into()])
                .build(),
        )
    }
}
