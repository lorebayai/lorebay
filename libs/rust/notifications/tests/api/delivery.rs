use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;
use std::sync::Arc;
use std::sync::PoisonError;
use std::sync::atomic::Ordering;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_auth::{
    AccountInbound, previous_account_addresses_in, remove_applied_previous_account_addresses,
};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Event, HandlerFailure, LiveBus, LogHandler, Position,
    RecordRef, parked_events, read_events,
};
use lorebay_database::{Database, DatabaseTimeout};
use lorebay_live::InProcessLiveBus;
use lorebay_messages::AccountLanguage;
use lorebay_notifications::{
    Action, AddressRead, AddressedSend, Channel, CurrentNotification, DeliveryIntent,
    DeliveryState, EmailClass, EmailPace, EmailRule, EmailSettings, Fields, Link, MailgunNotifier,
    NOTIFICATIONS_CONSUMER, NotificationClass, NotificationConsumer, NotificationFacts,
    NotificationType, NotifierAdapter, NotifierCapabilities, NotifierConfig, PipelineSettings,
    RecipientDirectory, RenderContext, RenderedText, TypeHandler, TypeRegistry, core_types,
    list_deliveries, list_inbox,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockBehavior, LockType, Query};
use sea_orm::{ConnectionTrait, DbBackend};
use serde_json::json;
use uuid::Uuid;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::helpers::{
    InboxHarness, TestClock, TestDatabase, append_positioned, released, render_context, run_worker,
    seed_tenant, until, with_database, worker_settings,
};
use super::inbox::inbox_query;
use super::pipeline::{Directory, account_event, commit_part, run};
use super::retention::sweep;

mod worker;

pub(super) const EXPORT: &str = "test.export_ready";
const CONFIRM: &str = "test.confirm";
pub(super) const PREVIOUS: &str = "old@example.test";
const CONFIRM_ADDRESS: &str = "invitee@example.test";
const TOKEN: &str = "test-transient-token";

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

#[tokio::test]
async fn addressed_moment_captures_record_address_without_inbox() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let account = Uuid::from_u128(1);
        let (event, record_id) = addressed_event()?;
        seed_tenant(db, event.tenant_id.context("missing tenant")?).await?;
        let address = Arc::new(Confirmation);
        let mut notice = declaration(
            CONFIRM,
            NotificationClass::Activity { category: None },
            EmailRule::Always {
                footer: "Lorebay always sends confirmation emails.".into(),
                listed: None,
                pace: EmailPace::Batched,
            },
        );
        notice.address = Some(address.clone());
        let bus = Arc::new(InProcessLiveBus::new(100));
        let producer = email_consumer(
            vec![notice],
            Directory::default(),
            bus.clone(),
            Arc::new(TestClock::new(event.occurred_at)),
            vec![EmailClass::Activity],
        )?;
        let mut stream = bus.subscribe().await?;
        let events = append_positioned(database, from_ref(&event)).await?;
        let read = producer.read(database, &events).await?;
        commit_part(database, &producer, &events[0], &read, None).await?;

        assert!(
            list_deliveries(database.connection(), account)
                .await?
                .is_empty()
        );
        let rows = list_deliveries(database.connection(), record_id).await?;
        assert_eq!(
            rows.len(),
            1,
            "The addressed record still receives its individual email"
        );
        assert_eq!(
            (rows[0].recipient_kind.as_str(), rows[0].recipient_id),
            ("record", record_id)
        );
        assert_eq!(rows[0].purpose, "request");
        assert_eq!(rows[0].address.as_deref(), Some(CONFIRM_ADDRESS));
        assert!(!format!("{rows:?}").contains(CONFIRM_ADDRESS));
        assert_confirmation_action(&*address, record_id).await?;
        assert!(
            futures_util::StreamExt::next(&mut stream)
                .now_or_never()
                .is_none()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn email_change_preserves_previous_address_read_failures() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let harness = InboxHarness::new(db).await?;
        let account = harness.account;
        let now = DateTime::<Utc>::from(harness.auth.clock.now());
        let bus = Arc::new(InProcessLiveBus::new(100));
        let mut directory = Directory::default();
        directory
            .addresses
            .insert(account, "current@example.test".into());
        let build = |directory| {
            email_consumer(
                core_types(),
                directory,
                bus.clone(),
                Arc::new(TestClock::new(now)),
                vec![EmailClass::Security],
            )
        };
        let producer = Arc::new(build(directory.clone())?);
        db.register(producer.clone()).await?;
        let inbound = AccountInbound::new(harness.auth.clone());
        for address in [PREVIOUS, "middle@example.test", "current@example.test"] {
            inbound.change_account_email(account, address, now).await?;
        }
        let events = until(async || {
            let events = read_events(database.connection(), Position::START, 1_000)
                .await?
                .into_iter()
                .filter(|event| event.kind == "account.email_changed")
                .collect::<Vec<_>>();
            Ok((events.len() == 3).then_some(events))
        })
        .await?;
        let ids = events.iter().map(|event| event.id).collect::<Vec<_>>();
        sweep(db, bus.clone(), now, None).await?;
        assert_eq!(
            previous_account_addresses_in(database.connection(), &ids)
                .await?
                .len(),
            2,
            "Registration without application cannot release addresses"
        );
        assert_previous_address_failures(database, &events, directory.clone(), &build).await?;
        assert_email_changes_parked(db, producer, &ids, bus.clone(), now).await?;
        directory.previous_database = Some(database.clone());
        let producer = Arc::new(build(directory.clone())?);
        replay_email_changes(db, producer, &events, &directory).await?;
        assert_email_changes_delivered(db, &harness, &ids, bus, now).await?;
        Ok(())
    })
    .await
}

async fn assert_previous_address_failures(
    database: &Database,
    events: &[Event],
    mut directory: Directory,
    build: impl Fn(Directory) -> Result<NotificationConsumer>,
) -> Result<()> {
    let account = events[0].account_id.context("missing account")?;
    let missing = previous_address_error(&build(directory.clone())?, database, events).await?;
    let failure = missing
        .downcast_ref::<HandlerFailure>()
        .context("missing required address is a handler failure")?;
    assert_eq!(failure.code, "missing_previous_address");
    assert!(!missing.chain().any(|cause| cause.is::<DatabaseTimeout>()));
    directory.previous_failure = Some(HandlerFailure {
        code: "test_identity_read",
        step: Some("previous_address"),
    });
    let outage = previous_address_error(&build(directory.clone())?, database, events).await?;
    let failure = outage
        .downcast_ref::<HandlerFailure>()
        .context("missing Host failure")?;
    assert_eq!(
        (failure.code, failure.step),
        ("test_identity_read", Some("previous_address"))
    );
    assert!(outage.chain().any(|cause| cause.is::<DatabaseTimeout>()));
    assert!(
        list_deliveries(database.connection(), account)
            .await?
            .is_empty()
    );

    Ok(())
}

async fn assert_email_changes_parked(
    db: &TestDatabase,
    producer: Arc<NotificationConsumer>,
    ids: &[Uuid],
    bus: Arc<InProcessLiveBus>,
    now: DateTime<Utc>,
) -> Result<()> {
    let database = &db.database;
    let jobs = run(db, producer).await?;
    until(async || {
        let parked = parked_events(database.connection(), NOTIFICATIONS_CONSUMER).await?;
        Ok((parked.len() == 2 && parked.iter().all(|row| row.applied_at.is_none())).then_some(()))
    })
    .await?;
    jobs.stop().await;
    sweep(db, bus, now, None).await?;
    assert_eq!(
        previous_account_addresses_in(database.connection(), ids)
            .await?
            .len(),
        2
    );

    Ok(())
}

async fn replay_email_changes(
    db: &TestDatabase,
    producer: Arc<NotificationConsumer>,
    events: &[Event],
    directory: &Directory,
) -> Result<()> {
    let database = &db.database;
    let ids = events
        .iter()
        .skip(1)
        .map(|event| event.id)
        .collect::<Vec<_>>();
    directory
        .previous_batches
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    producer.read(database, events).await?;
    assert_eq!(
        *directory
            .previous_batches
            .read()
            .unwrap_or_else(PoisonError::into_inner),
        vec![ids]
    );
    let jobs = run(db, producer).await?;
    until(async || {
        let parked = parked_events(database.connection(), NOTIFICATIONS_CONSUMER).await?;
        Ok((parked.len() == 2 && parked.iter().all(|row| row.applied_at.is_some())).then_some(()))
    })
    .await?;
    jobs.stop().await;
    Ok(())
}

async fn assert_email_changes_delivered(
    db: &TestDatabase,
    harness: &InboxHarness,
    ids: &[Uuid],
    bus: Arc<InProcessLiveBus>,
    now: DateTime<Utc>,
) -> Result<()> {
    let database = &db.database;
    let account = harness.account;
    let rows = list_deliveries(database.connection(), account).await?;
    assert_eq!(
        rows.iter()
            .map(|row| (
                row.source_key.clone(),
                row.address.as_deref().unwrap_or_default()
            ))
            .collect::<BTreeSet<_>>(),
        [
            (format!("event:{}", ids[1]), PREVIOUS),
            (format!("event:{}", ids[2]), "middle@example.test")
        ]
        .into_iter()
        .collect()
    );
    assert_eq!(
        rows.len(),
        2,
        "First assignment has no previous recipient; replay owes each replacement once"
    );
    assert_eq!(
        list_inbox(
            database.connection(),
            &inbox_query(account, harness.tenant, 10)
        )
        .await?
        .len(),
        3
    );
    cleanup_skips_locked_address(db, ids[1]).await?;
    let commits = db.library_commits.load(Ordering::SeqCst);
    sweep(db, bus, now, None).await?;
    assert_eq!(db.library_commits.load(Ordering::SeqCst), commits + 1);
    assert!(
        previous_account_addresses_in(database.connection(), ids)
            .await?
            .is_empty()
    );
    assert_eq!(list_deliveries(database.connection(), account).await?, rows);
    Ok(())
}

async fn cleanup_skips_locked_address(db: &TestDatabase, id: Uuid) -> Result<()> {
    if db.database.connection().get_database_backend() != DbBackend::Postgres {
        return Ok(());
    }
    let held = db.database.begin_write().await?;
    held.query_all(
        Query::select()
            .column(Alias::new("event_id"))
            .from(Alias::new("account_previous_email"))
            .and_where(Expr::col(Alias::new("event_id")).eq(id))
            .lock_with_behavior(LockType::Update, LockBehavior::Nowait),
    )
    .await?;
    let page = remove_applied_previous_account_addresses(
        &db.database,
        &db.library,
        NOTIFICATIONS_CONSUMER,
        None,
    )
    .await?;
    assert_eq!(page.removed, 1);
    assert!(
        previous_account_addresses_in(db.database.connection(), &[id])
            .await?
            .contains_key(&id)
    );
    held.rollback().await?;
    Ok(())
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

async fn previous_address_error(
    producer: &NotificationConsumer,
    database: &Database,
    events: &[Event],
) -> Result<anyhow::Error> {
    producer
        .read(database, events)
        .await
        .err()
        .context("missing or unavailable previous address must stop projection")
}

async fn assert_confirmation_action(address: &dyn AddressRead, record_id: Uuid) -> Result<()> {
    let send = address.send(record_id, &render_context()?).await?;
    let AddressedSend::Owed {
        action: Some(action),
        ..
    } = &send
    else {
        anyhow::bail!("missing send-time action");
    };
    assert_eq!(
        action.link.as_ref().and_then(|link| link.url.query()),
        Some(TOKEN)
    );
    assert!(!format!("{send:?} {action:?} {:?}", action.link).contains(TOKEN));
    Ok(())
}

pub(super) fn addressed_event() -> Result<(Event, Uuid)> {
    let mut event = account_event(1)?;
    let record_id = Uuid::now_v7();
    event.kind = CONFIRM.into();
    event.account_id = None;
    event.tenant_id = Some(Uuid::now_v7());
    event.recipients = vec![record_id];
    event.refs.record = Some(RecordRef::builder().id(record_id).kind("invite").build());
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Agent)
            .agent_id(Uuid::now_v7())
            .person_id(Uuid::now_v7())
            .channel(ActorChannel::Mcp)
            .build(),
    );
    Ok((event, record_id))
}

pub(super) fn always() -> EmailRule {
    EmailRule::Always {
        footer: "Lorebay always sends emails about your exports. You can't turn them off.".into(),
        listed: Some("your exports".into()),
        pace: EmailPace::AtOnce,
    }
}

struct Confirmation;

impl AddressRead for Confirmation {
    fn address<'a>(&'a self, _event: &'a Event) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(ready(Ok(Some(CONFIRM_ADDRESS.into()))))
    }

    fn send<'a>(
        &'a self,
        _record: Uuid,
        context: &'a RenderContext,
    ) -> BoxFuture<'a, Result<AddressedSend>> {
        Box::pin(async move {
            let mut url = context
                .web_base
                .clone()
                .context("missing web base")?
                .join("confirm")?;
            url.set_query(Some(TOKEN));
            Ok(AddressedSend::Owed {
                fields: Fields::default(),
                names: BTreeMap::new(),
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
                .subject("Your update")
                .preheader(self.preheader.clone().map(Into::into))
                .lines(Vec::new())
                .build(),
        )
    }
}

#[tokio::test]
async fn mailgun_retry_honors_retry_after() -> Result<()> {
    with_database(async |db| {
        let start = super::helpers::AT.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let (event, directory) = account_mail(1, start)?;
        let account = event.account_id.context("missing account")?;
        queue_mail(db, core_types(), &directory, &clock, from_ref(&event)).await?;
        let server = MockServer::start().await;
        mount_retry_responses(&server).await;
        let config = NotifierConfig {
            adapter: NotifierAdapter::Mailgun,
            security_from: Some("security@lorebay.example.com".into()),
            security_key: Some("test-key".to_owned().into()),
            mailgun_api_url: Some(server.uri().parse()?),
            ..NotifierConfig::default()
        };
        let notifier = Arc::new(MailgunNotifier::new(&config, &EmailSettings::default())?);
        let settings = worker_settings(directory, clock.clone(), notifier, None)?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let outcome = async {
            let retry = delivery_when(db, account, |row| {
                row.reason.as_deref() == Some("provider_retry")
            })
            .await?;
            assert_eq!((retry.state, retry.attempts), (DeliveryState::Pending, 1));
            assert!(retry.next_attempt_at >= start + TimeDelta::seconds(120));
            let requests = server
                .received_requests()
                .await
                .context("missing first request")?;
            assert_eq!(requests.len(), 1);
            clock.set(start + TimeDelta::seconds(121));
            let sent = delivery_when(db, account, |row| row.state == DeliveryState::Sent).await?;
            assert_eq!(
                sent.provider_message.as_deref(),
                Some("<m1@lorebay.example.com>")
            );
            assert_mailgun_requests(&server).await
        }
        .await;
        jobs.stop().await;
        outcome
    })
    .await
}

async fn mount_retry_responses(server: &MockServer) {
    for (priority, response) in [
        (
            1,
            ResponseTemplate::new(429).insert_header("Retry-After", "120"),
        ),
        (
            2,
            ResponseTemplate::new(200).set_body_json(json!({
                "id": "<m1@lorebay.example.com>", "message": "Queued"
            })),
        ),
    ] {
        Mock::given(method("POST"))
            .and(path("/v3/lorebay.example.com/messages"))
            .respond_with(response)
            .with_priority(priority)
            .up_to_n_times(1)
            .mount(server)
            .await;
    }
}

async fn assert_mailgun_requests(server: &MockServer) -> Result<()> {
    let requests = server
        .received_requests()
        .await
        .context("missing Mailgun requests")?;
    assert_eq!(requests.len(), 2);
    for request in &requests {
        // The inline logo makes the body binary.
        let body = String::from_utf8_lossy(&request.body);
        for (field, value) in [
            ("from", "Lorebay <security@lorebay.example.com>"),
            ("to", TEST_ADDRESS),
            ("o:tracking", "no"),
        ] {
            assert!(body.contains(&format!("name=\"{field}\"\r\n\r\n{value}\r\n")));
        }
        assert!(body.contains("name=\"inline\"; filename=\"lorebay-logo.png\""));
        assert!(!body.contains("h:List-Unsubscribe"));
    }
    Ok(())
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
