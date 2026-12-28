use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use jiff::tz::TimeZone;
use lorebay_core::{Event, LogHandler, Position, RecordRef, inbox_records, read_events};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    CurrentNotification, DEFAULT_DIGEST_TIMER, DIGEST_TYPE_KEY, DeliveryIntent, DeliveryState,
    DigestFrequency, DigestSetting, EmailSettings, NotificationFacts, QuietDays, TypeRegistry,
    core_types, set_digest_setting,
};
use uuid::Uuid;

use super::{add_member, run_digest};
use crate::delivery::{TEST_ADDRESS, delivery_when, queue_mail};
use crate::helpers::{
    CapturingNotifier, InboxHarness, TestClock, TestDatabase, named, run_worker, seed_directory,
    until, with_database, worker_settings,
};
use crate::new_work::finished_task;
use crate::pipeline::{Directory, commit_part, consumer, fan_out};
use crate::unsubscribe::keys;

const ACCOUNT: Uuid = Uuid::from_u128(1);
const FLOOR: &str = "2026-12-04T06:00:00Z";
const FIRST: &str = "2026-12-04T07:00:00Z";

async fn namespace_digest(db: &TestDatabase, tenant: Uuid) -> Result<DeliveryIntent> {
    let prefix = format!("digest:{ACCOUNT}:{tenant}:");
    delivery_when(db, ACCOUNT, |row| {
        row.type_key == DIGEST_TYPE_KEY
            && row.source_key.starts_with(&prefix)
            && row.state != DeliveryState::Pending
    })
    .await
}

fn inbox_event(template: &Event, at: DateTime<Utc>) -> Event {
    let mut event = template.clone();
    event.id = Uuid::now_v7();
    event.occurred_at = at;
    event
}

fn current_org(tenant: Uuid, label: &str) -> CurrentNotification {
    CurrentNotification::Ready(NotificationFacts {
        names: [(tenant, named(label))].into_iter().collect(),
        ..NotificationFacts::default()
    })
}

#[tokio::test]
async fn digest_is_not_sent_when_its_only_news_is_erased() -> Result<()> {
    with_database(async |db| {
        let at = FLOOR.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(at));
        let (template, mut directory) = fan_out(1)?;
        let tenant = template.tenant_id.context("missing tenant")?;
        let person = template.recipients[0];
        add_member(&mut directory, ACCOUNT, tenant, person, "Europe/Berlin");
        directory
            .digest_scopes
            .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
        directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
        let mut event = inbox_event(&template, at);
        event.kind = "knowledge.declined".into();
        event.refs.space_id = Some(Uuid::from_u128(30));
        let proposal = RecordRef::builder().id(Uuid::from_u128(31)).kind("request");
        event.refs.record = Some(proposal.key(Some("R-1".into())).build());
        event
            .metadata
            .insert("decision".into(), Uuid::from_u128(32).to_string().into());
        // No name for the decision: Core gives none for an erased proposal.
        let facts = CurrentNotification::Ready(NotificationFacts::default());
        directory.current_digest.insert((ACCOUNT, event.id), facts);
        seed_directory(db, Some(tenant), &directory).await?;
        queue_mail(db, core_types(), &directory, &clock, &[event]).await?;
        seed_daily_digest(db, &clock).await?;
        clock.set(FIRST.parse()?);
        run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, 1)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier, Some(keys()?))?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let digest = namespace_digest(db, tenant).await;
        jobs.stop().await;
        let digest = digest?;
        assert_eq!(
            (digest.state, digest.reason.as_deref()),
            (DeliveryState::Skipped, Some("quiet_day"))
        );
        Ok(())
    })
    .await
}

/// Composes and sends the reader's digest holding the finished task, returning its text.
async fn finished_task_digest(
    db: &TestDatabase,
    harness: &InboxHarness,
    directory: Directory,
    event: Event,
    quiet_days: QuietDays,
) -> Result<String> {
    let clock = Arc::new(TestClock::new(event.occurred_at));
    let account = harness.account;
    let timer = DEFAULT_DIGEST_TIMER;
    set_digest_setting(
        &db.database,
        &DigestSetting {
            account_id: account,
            frequency: DigestFrequency::Daily,
            hour: 8,
            quiet_days,
            zone: TimeZone::get("Europe/Berlin")?,
        },
        clock.as_ref(),
        &EmailSettings::builder().digest_every(timer).build(),
    )
    .await?;
    let bus = Arc::new(InProcessLiveBus::new(100));
    let producer = consumer(core_types(), directory.clone(), bus, 0)?;
    db.register(producer.clone()).await?;
    let events = [event];
    let read = producer.read(&db.database, &events).await?;
    commit_part(&db.database, &producer, &events[0], &read, None).await?;
    clock.set(FIRST.parse()?);
    run_digest(db, &directory, &clock, timer, (account, 1)).await?;
    let notifier = Arc::new(CapturingNotifier::default());
    let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
    let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
    let sent = delivery_when(db, account, |row| row.state == DeliveryState::Sent).await;
    jobs.stop().await;
    sent?;
    let emails = notifier.emails();
    let email = emails.first().context("no digest")?;
    Ok(email.text.clone())
}

/// A digest that would be sent even on a day with nothing new.
async fn seed_daily_digest(db: &TestDatabase, clock: &TestClock) -> Result<()> {
    let setting = DigestSetting {
        account_id: ACCOUNT,
        frequency: DigestFrequency::Daily,
        hour: 8,
        quiet_days: QuietDays::Send,
        zone: TimeZone::get("Europe/Berlin")?,
    };
    set_digest_setting(&db.database, &setting, clock, &EmailSettings::default()).await?;
    Ok(())
}

#[tokio::test]
async fn digest_names_finished_task_by_its_title() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let event = finished_task_event(db, &harness).await?;
        let mut directory = acme_reader(&harness, event.id);
        allow_finished_task(db, &harness, &mut directory, &event).await?;

        let text = finished_task_digest(db, &harness, directory, event, QuietDays::Skip).await?;

        assert!(text.contains("delivered a result on Ship it"), "{text}");
        assert!(
            !text.contains("T-1\n"),
            "the key never stands alone: {text}"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn digest_omits_task_when_the_recipient_cannot_read_it() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let event = finished_task_event(db, &harness).await?;
        let directory = acme_reader(&harness, event.id);
        let text = finished_task_digest(db, &harness, directory, event, QuietDays::Send).await?;
        assert!(!text.contains("Ship it"), "{text}");
        assert!(!text.contains("delivered a result"), "{text}");
        Ok(())
    })
    .await
}

async fn allow_finished_task(
    db: &TestDatabase,
    harness: &InboxHarness,
    directory: &mut Directory,
    event: &Event,
) -> Result<()> {
    let id = event.refs.record.as_ref().context("no finished task")?.id;
    let records = inbox_records(db.database.connection(), harness.person, &[id]).await?;
    let task = records.tasks.get(&id).context("no stored task")?;
    directory
        .digest_tasks
        .insert((harness.account, id), task.clone());
    Ok(())
}

/// Alice's agent finishes "Ship it"; returns the event, addressed to her at the digest floor.
async fn finished_task_event(db: &TestDatabase, harness: &InboxHarness) -> Result<Event> {
    harness.space("alice").await?;
    finished_task(db, harness, "alice", None).await?;
    let mut event = until(async || {
        let events = read_events(db.database.connection(), Position::START, 100).await?;
        Ok(events
            .into_iter()
            .find(|event| event.kind == "task.finished"))
    })
    .await?;
    event.occurred_at = FLOOR.parse()?;
    event.recipients = vec![harness.person];
    Ok(event)
}

/// A directory where Alice, in Acme, may read the event.
fn acme_reader(harness: &InboxHarness, event: Uuid) -> Directory {
    let (account, tenant, person) = (harness.account, harness.tenant, harness.person);
    let mut directory = Directory {
        accounts: HashMap::from([(person, account)]),
        ..Directory::default()
    };
    add_member(&mut directory, account, tenant, person, "Europe/Berlin");
    directory.addresses.insert(account, TEST_ADDRESS.into());
    directory
        .digest_scopes
        .insert((account, tenant), current_org(tenant, "Acme"));
    directory
        .current_digest
        .insert((account, event), current_org(tenant, "Acme"));
    directory
}
