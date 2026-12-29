use std::collections::BTreeMap;
use std::slice::from_ref;
use std::sync::Arc;
use std::sync::PoisonError;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use lorebay_core::{Event, LiveBus, LogHandler};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    Channel, CurrentNotification, DeliveryIntent, DeliveryState, EmailClass, EmailPace, EmailRule,
    Fields, NotificationClass, NotificationConsumer, NotificationFacts, NotificationType,
    NotifierCapabilities, PipelineSettings, RecipientDirectory, RenderContext, RenderedText,
    TypeHandler, TypeRegistry, list_deliveries, list_inbox,
};
use uuid::Uuid;

use super::helpers::{
    TestClock, TestDatabase, append_positioned, released, until, verbatim, with_database,
};
use super::inbox::inbox_query;
use super::pipeline::{Directory, account_event, commit_part};

mod worker;

pub(super) const EXPORT: &str = "test.export_ready";

#[tokio::test]
async fn email_only_moment_creates_intent_without_inbox_hint() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let mut event = account_event(1)?;
        event.kind = EXPORT.into();
        let clock = Arc::new(TestClock::new(event.occurred_at));
        let bus = Arc::new(InProcessLiveBus::new(100));
        let producer = email_consumer(
            vec![declaration(
                EXPORT,
                NotificationClass::Transactional,
                always(),
            )],
            Directory::default(),
            bus.clone(),
            clock,
            vec![EmailClass::Transactional],
        )?;
        let mut stream = bus.subscribe().await?;
        let events = append_positioned(database, from_ref(&event)).await?;
        let read = producer.read(database, &events).await?;
        commit_part(database, &producer, &events[0], &read, None).await?;
        commit_part(database, &producer, &events[0], &read, None).await?;

        let account = event.account_id.context("missing account")?;
        let rows = list_deliveries(database.connection(), account).await?;
        assert_eq!(rows.len(), 1, "The same moment owes only one email");
        let row = &rows[0];
        assert_eq!(row.type_key, EXPORT);
        assert_eq!(row.state, DeliveryState::Pending);
        assert_eq!(
            (row.recipient_kind.as_str(), row.recipient_id),
            ("account", account)
        );
        assert_eq!((row.class, row.lane), (EmailClass::Transactional, 0));
        assert!(
            list_inbox(
                database.connection(),
                &inbox_query(account, Uuid::now_v7(), 10)
            )
            .await?
            .is_empty()
        );
        assert!(
            futures_util::StreamExt::next(&mut stream)
                .now_or_never()
                .is_none()
        );
        Ok(())
    })
    .await
}

pub(super) fn email_consumer(
    types: Vec<NotificationType>,
    directory: Directory,
    bus: Arc<dyn LiveBus>,
    clock: Arc<TestClock>,
    classes: Vec<EmailClass>,
) -> Result<NotificationConsumer> {
    Ok(NotificationConsumer::new(
        Arc::new(TypeRegistry::new(types)?),
        email_pipeline(directory, bus, clock, classes),
    ))
}

pub(super) fn email_pipeline(
    directory: Directory,
    bus: Arc<dyn LiveBus>,
    clock: Arc<TestClock>,
    classes: Vec<EmailClass>,
) -> PipelineSettings {
    PipelineSettings::builder()
        .directory(Arc::new(directory) as Arc<dyn RecipientDirectory>)
        .bus(bus)
        .clock(clock as Arc<dyn lorebay_types::Clock>)
        .notifier(NotifierCapabilities {
            channels: vec![Channel::Email],
            classes,
        })
        .released(released(&[]))
        .build()
}

pub(super) fn declaration(
    key: &str,
    class: NotificationClass,
    email: EmailRule,
) -> NotificationType {
    NotificationType::builder()
        .key(key)
        .class(class)
        .email(email)
        .moments(BTreeMap::from([(key.into(), vec![1])]))
        .handler(Arc::new(HostNotice { preheader: None }))
        .build()
}

pub(super) fn always() -> EmailRule {
    EmailRule::Always {
        footer: verbatim(
            "Lorebay always sends emails about your exports. You can't turn them off.",
        ),
        listed: Some(verbatim("your exports")),
        pace: EmailPace::AtOnce,
    }
}

pub(super) struct HostNotice {
    pub(super) preheader: Option<String>,
}

impl TypeHandler for HostNotice {
    fn fields(&self, _event: &Event) -> Option<Fields> {
        Some(Fields::default())
    }

    fn render(&self, _fields: &Fields, _context: &RenderContext) -> Option<RenderedText> {
        Some(
            RenderedText::builder()
                .subject(verbatim("Your update"))
                .preheader(self.preheader.clone().map(verbatim))
                .lines(Vec::new())
                .build(),
        )
    }
}

pub(super) const TEST_ADDRESS: &str = "member@example.test";

pub(super) fn account_mail(number: u128, at: DateTime<Utc>) -> Result<(Event, Directory)> {
    let mut event = account_event(number)?;
    event.occurred_at = at;
    let account = event.account_id.context("missing account")?;
    let mut directory = Directory::default();
    directory.addresses.insert(account, TEST_ADDRESS.into());
    directory
        .zones
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(account, "Europe/Berlin".into());
    directory.current.insert(
        (account, event.id),
        CurrentNotification::Ready(NotificationFacts::default()),
    );
    Ok((event, directory))
}

pub(super) async fn queue_mail(
    db: &TestDatabase,
    types: Vec<NotificationType>,
    directory: &Directory,
    clock: &Arc<TestClock>,
    events: &[Event],
) -> Result<()> {
    let producer = email_consumer(
        types,
        directory.clone(),
        Arc::new(InProcessLiveBus::new(100)),
        clock.clone(),
        vec![
            EmailClass::Activity,
            EmailClass::Security,
            EmailClass::Transactional,
        ],
    )?;
    queue_through(db, &producer, events).await
}

pub(super) async fn queue_through(
    db: &TestDatabase,
    producer: &NotificationConsumer,
    events: &[Event],
) -> Result<()> {
    let events = append_positioned(&db.database, events).await?;
    let read = producer.read(&db.database, &events).await?;
    for event in &events {
        commit_part(&db.database, producer, event, &read, None).await?;
    }
    Ok(())
}

pub(super) async fn delivery_when(
    db: &TestDatabase,
    recipient: Uuid,
    matches: impl Fn(&DeliveryIntent) -> bool,
) -> Result<DeliveryIntent> {
    until(async || {
        Ok(list_deliveries(db.database.connection(), recipient)
            .await?
            .into_iter()
            .find(&matches))
    })
    .await
}
