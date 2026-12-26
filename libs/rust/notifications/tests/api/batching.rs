use std::collections::BTreeMap;
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{Actor, ActorChannel, ActorKind, Event, LogHandler};
use lorebay_database::Database;
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    Category, Choice, CurrentNotification, DeliveryIntent, DeliveryState, EmailClass, EmailPace,
    EmailRule, EmailSettings, NotificationClass, NotificationConsumer, NotificationFacts,
    NotificationType, TypeRegistry, list_deliveries, set_notification_preference,
};
use uuid::Uuid;

use super::delivery::{TEST_ADDRESS, declaration, delivery_when, email_consumer, email_pipeline};
use super::helpers::{
    CapturingNotifier, TestClock, append_positioned, named, run_worker, seed_directory,
    with_database, worker_settings,
};
use super::pipeline::{Directory, commit_part, fan_out};
use super::retention::sweep_ages;
use super::unsubscribe::keys;

pub(super) const ASKED: &str = "test.asked";

#[tokio::test]
async fn sixth_batched_email_in_an_hour_becomes_one_summary() -> Result<()> {
    with_database(async |db| {
        let start = past_window_start()?;
        let (template, directory) = fan_out(1)?;
        seed_directory(db, template.tenant_id, &directory).await?;
        let clock = Arc::new(TestClock::new(start + TimeDelta::minutes(6)));
        let account = Uuid::from_u128(1);
        let database = &db.database;
        let build = |classes| {
            email_consumer(
                vec![batch_declaration()],
                directory.clone(),
                Arc::new(InProcessLiveBus::default()),
                clock.clone(),
                classes,
            )
        };
        let producer = build(vec![EmailClass::Activity])?;
        let agent = Uuid::now_v7();

        let disabled = build(vec![EmailClass::Security])?;
        project_ineligible(database, &producer, &disabled, &template, (agent, start)).await?;

        let events = [0, 0, 0, 0, 0, 4, 5]
            .into_iter()
            .map(|mins| asked(&template, agent, start + TimeDelta::minutes(mins)))
            .collect::<Result<Vec<_>>>()?;
        let mut positioned = project(database, &producer, &events[..5]).await?;
        apply(database, &producer, &positioned[..1]).await?;
        positioned.extend(project(database, &producer, &events[5..]).await?);
        let actual = list_deliveries(database.connection(), account).await?;
        assert_summary(&actual, start)?;

        apply(database, &producer, &positioned[4..]).await?;
        assert_eq!(
            list_deliveries(database.connection(), account).await?,
            actual
        );
        clock.set(start + TimeDelta::hours(3));
        sweep_ages(db).await?;
        apply(database, &producer, &positioned[5..]).await?;
        let late = asked(&template, agent, start + TimeDelta::minutes(12))?;
        project(database, &producer, from_ref(&late)).await?;
        assert_eq!(
            list_deliveries(database.connection(), account).await?,
            actual,
            "The retained summary suppresses replay and genuinely late events in a full window"
        );

        let next = asked(&template, agent, start + TimeDelta::hours(1))?;
        project(database, &producer, from_ref(&next)).await?;
        let rows = list_deliveries(database.connection(), account).await?;
        assert_eq!(rows.len(), 7);
        assert!(
            rows.iter()
                .any(|row| row.source_key == format!("event:{}", next.id)
                    && row.purpose == "request")
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn third_ask_becomes_summary_when_two_single_emails_are_allowed() -> Result<()> {
    with_database(async |db| {
        let start = past_window_start()?;
        let (template, directory) = fan_out(1)?;
        seed_directory(db, template.tenant_id, &directory).await?;
        let mut settings = email_pipeline(
            directory,
            Arc::new(InProcessLiveBus::default()),
            Arc::new(TestClock::new(start)),
            vec![EmailClass::Activity],
        );
        settings.emails = EmailSettings::builder().single_emails_per_hour(2).build();
        let types = Arc::new(TypeRegistry::new(vec![batch_declaration()])?);
        let producer = NotificationConsumer::new(types, settings);
        let agent = Uuid::now_v7();
        let asks = (0..3)
            .map(|minute| asked(&template, agent, start + TimeDelta::minutes(minute)))
            .collect::<Result<Vec<_>>>()?;

        project(&db.database, &producer, &asks).await?;

        let rows = list_deliveries(db.database.connection(), Uuid::from_u128(1)).await?;
        let mut purposes: Vec<_> = rows.iter().map(|row| row.purpose.as_str()).collect();
        purposes.sort_unstable();
        assert_eq!(purposes, ["batched", "request", "request"]);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn summary_is_sent_when_first_ask_is_older_than_keep_trying_for() -> Result<()> {
    with_database(async |db| {
        let start = past_window_start()?;
        let (template, mut directory) = fan_out(1)?;
        let (account, agent) = (Uuid::from_u128(1), Uuid::now_v7());
        let tenant = template.tenant_id.context("missing org")?;
        make_summary_mailable(&mut directory, (account, agent, tenant))?;
        seed_directory(db, template.tenant_id, &directory).await?;
        let clock = Arc::new(TestClock::new(start));
        let mut settings = email_pipeline(
            directory.clone(),
            Arc::new(InProcessLiveBus::default()),
            clock.clone(),
            vec![EmailClass::Activity],
        );
        let minute = Duration::from_secs(60);
        settings.emails = EmailSettings::builder().keep_trying_for(minute).build();
        let types = Arc::new(TypeRegistry::new(vec![batch_declaration()])?);
        let producer = NotificationConsumer::new(types, settings);
        let singles = (0..5)
            .map(|_| asked(&template, agent, start))
            .collect::<Result<Vec<_>>>()?;
        project(&db.database, &producer, &singles).await?;
        let later = start + TimeDelta::minutes(2);
        clock.set(later);
        project(&db.database, &producer, &[asked(&template, agent, later)?]).await?;

        let notifier = Arc::new(CapturingNotifier::default());
        let worker = worker_settings(directory, clock, notifier, Some(keys()?))?;
        let registry = TypeRegistry::new(vec![batch_declaration()])?;
        let jobs = run_worker(db, registry, worker).await?;
        let summary = delivery_when(db, account, |row| {
            row.purpose == "batched" && row.state != DeliveryState::Pending
        })
        .await;
        jobs.stop().await;
        let summary = summary?;
        assert_eq!(
            (summary.state, summary.reason.as_deref()),
            (DeliveryState::Sent, None)
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn batching_admits_late_events_without_reopening_swept_window() -> Result<()> {
    with_database(async |db| {
        let start = past_window_start()?;
        let (template, directory) = fan_out(1)?;
        seed_directory(db, template.tenant_id, &directory).await?;
        let account = Uuid::from_u128(1);
        let database = &db.database;
        let clock = Arc::new(TestClock::new(start));
        let producer = email_consumer(
            vec![batch_declaration()],
            directory,
            Arc::new(InProcessLiveBus::default()),
            clock.clone(),
            vec![EmailClass::Activity],
        )?;
        let agent = Uuid::now_v7();
        let first = asked(&template, agent, start)?;
        project(database, &producer, &[first]).await?;
        clock.set(start + TimeDelta::hours(3));
        sweep_ages(db).await?;
        let late = (1..=6)
            .map(|minute| asked(&template, agent, start + TimeDelta::minutes(minute)))
            .collect::<Result<Vec<_>>>()?;
        let positioned = project(database, &producer, &late).await?;
        let actual = list_deliveries(database.connection(), account).await?;
        assert_summary(&actual, start)?;
        apply(database, &producer, &positioned[4..]).await?;
        assert_eq!(
            list_deliveries(database.connection(), account).await?,
            actual
        );

        clock.set(start + TimeDelta::hours(26));
        let stale = asked(&template, Uuid::now_v7(), start)?;
        project(database, &producer, &[stale]).await?;
        assert_eq!(
            list_deliveries(database.connection(), account).await?,
            actual,
            "A first processing past the deadline owes no external request email"
        );
        Ok(())
    })
    .await
}

fn make_summary_mailable(
    directory: &mut Directory,
    (account, agent, tenant): (Uuid, Uuid, Uuid),
) -> Result<()> {
    directory.addresses.insert(account, TEST_ADDRESS.into());
    directory
        .zones
        .write()
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .insert(account, "UTC".into());
    let names = BTreeMap::from([(agent, named("Harbor")), (tenant, named("Acme"))]);
    let facts = NotificationFacts::builder().names(names).build();
    directory
        .summaries
        .insert((account, agent), CurrentNotification::Ready(facts));
    Ok(())
}

fn assert_summary(rows: &[DeliveryIntent], start: DateTime<Utc>) -> Result<()> {
    assert_eq!(
        rows.iter().filter(|row| row.purpose == "request").count(),
        5
    );
    assert_eq!(rows.len(), 6);
    let summary = rows
        .iter()
        .find(|row| row.purpose == "batched")
        .context("missing summary intent")?;
    assert_eq!(summary.type_key, ASKED);
    assert!(
        summary
            .source_key
            .ends_with(&format!(":{}", start.timestamp_micros())),
        "The summary identity uses the first due instant"
    );
    Ok(())
}

pub(super) fn batch_declaration() -> NotificationType {
    declaration(
        ASKED,
        NotificationClass::Activity {
            category: Some(Category::WaitingOnYou),
        },
        EmailRule::ByCategory {
            pace: EmailPace::Batched,
        },
    )
}

async fn project_ineligible(
    database: &Database,
    producer: &NotificationConsumer,
    disabled: &NotificationConsumer,
    template: &Event,
    (agent, start): (Uuid, DateTime<Utc>),
) -> Result<()> {
    let account = Uuid::from_u128(1);
    let off = asked(template, agent, start - TimeDelta::minutes(48))?;
    set_notification_preference(database, account, Category::WaitingOnYou, Choice::Off).await?;
    project(database, producer, from_ref(&off)).await?;
    set_notification_preference(database, account, Category::WaitingOnYou, Choice::On).await?;
    let no_class = asked(template, agent, start - TimeDelta::minutes(47))?;
    project(database, disabled, from_ref(&no_class)).await?;
    let mut reminder = asked(template, agent, start - TimeDelta::minutes(46))?;
    reminder.kind = "test.reminder".into();
    project(database, producer, from_ref(&reminder)).await?;
    Ok(())
}

pub(super) fn asked(template: &Event, agent: Uuid, at: DateTime<Utc>) -> Result<Event> {
    let mut event = template.clone();
    event.id = Uuid::now_v7();
    event.kind = ASKED.into();
    event.occurred_at = at;
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Agent)
            .person_id(*template.recipients.first().context("missing person")?)
            .agent_id(agent)
            .channel(ActorChannel::Mcp)
            .build(),
    );
    Ok(event)
}

async fn project(
    database: &Database,
    consumer: &NotificationConsumer,
    events: &[Event],
) -> Result<Vec<Event>> {
    let events = append_positioned(database, events).await?;
    apply(database, consumer, &events).await?;
    Ok(events)
}

async fn apply(
    database: &Database,
    consumer: &NotificationConsumer,
    events: &[Event],
) -> Result<()> {
    let read = consumer.read(database, events).await?;
    for event in events {
        commit_part(database, consumer, event, &read, None).await?;
    }
    Ok(())
}

fn past_window_start() -> Result<DateTime<Utc>> {
    let yesterday = Utc::now()
        .date_naive()
        .pred_opt()
        .context("missing yesterday")?;
    Ok(yesterday
        .and_hms_opt(10, 58, 0)
        .context("missing batch start")?
        .and_utc())
}
