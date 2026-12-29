use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{Actor, ActorChannel, ActorKind, Event, LogHandler};
use lorebay_database::Database;
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    Category, Choice, DeliveryIntent, EmailClass, EmailPace, EmailRule, NotificationClass,
    NotificationConsumer, NotificationType, list_deliveries, set_notification_preference,
};
use uuid::Uuid;

use super::delivery::{declaration, email_consumer};
use super::helpers::{TestClock, append_positioned, seed_directory, with_database};
use super::pipeline::{commit_part, fan_out};
use super::retention::sweep_ages;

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
                Arc::new(InProcessLiveBus::new(100)),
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

#[tokio::test]
async fn restore_release_starts_fresh_batch_window_and_skips_replays() -> Result<()> {
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Query};
    with_database(async |db| {
        let start = past_window_start()?;
        let released = start + TimeDelta::minutes(10);
        let (template, directory) = fan_out(1)?;
        seed_directory(db, template.tenant_id, &directory).await?;
        let clock = Arc::new(TestClock::new(released + TimeDelta::minutes(1)));
        let account = Uuid::from_u128(1);
        let producer = email_consumer(
            vec![batch_declaration()],
            directory,
            Arc::new(InProcessLiveBus::new(100)),
            clock,
            vec![EmailClass::Activity],
        )?;
        let agent = Uuid::now_v7();
        let before: Vec<_> = (0..5)
            .map(|mins| asked(&template, agent, start + TimeDelta::minutes(mins)))
            .collect::<Result<_>>()?;
        project(&db.database, &producer, &before).await?;
        db.database
            .write(async |tx| {
                tx.execute(
                    Query::update()
                        .table(Alias::new("restore_state"))
                        .value(Alias::new("released_at"), released.fixed_offset()),
                )
                .await
            })
            .await?;
        let replayed = asked(&template, agent, start + TimeDelta::minutes(6))?;
        project(&db.database, &producer, from_ref(&replayed)).await?;
        assert_eq!(
            list_deliveries(db.database.connection(), account)
                .await?
                .len(),
            5
        );

        let after = asked(&template, agent, released + TimeDelta::seconds(30))?;
        project(&db.database, &producer, from_ref(&after)).await?;
        let rows = list_deliveries(db.database.connection(), account).await?;
        assert_eq!(rows.len(), 6);
        assert!(rows.iter().all(|row| row.purpose != "batched"));
        assert!(
            rows.iter()
                .any(|row| row.source_key == format!("event:{}", after.id)
                    && row.purpose == "request")
        );
        Ok(())
    })
    .await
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
