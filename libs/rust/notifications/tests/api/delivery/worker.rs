use std::collections::BTreeMap;
use std::slice::from_ref;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_config::Checks;
use lorebay_core::{Actor, ActorChannel, ActorKind, Event, RecordRef};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    AccountStop, Category, CurrentNotification, Delivery, DeliveryIntent, DeliveryState,
    EmailClass, EmailPace, EmailRule, EmailSettings, EmailsConfig, EventPolicy, Fields,
    NotificationClass, NotificationConsumer, NotificationFacts, NotificationType, RenderContext,
    RenderedEmail, RenderedText, TypeHandler, TypeRegistry, UpdateKind, core_types,
    list_deliveries,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{account_mail, declaration, delivery_when, email_pipeline, queue_mail, queue_through};
use crate::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, moment, named, released, run_worker,
    seed_directory, until, verbatim, with_database, worker_settings,
};
use crate::pipeline::{Directory, fan_out, set_unavailable_kept_reader};
use crate::unsubscribe::keys;

const RECOVERING_READER: u128 = 5;
const KEPT_UNREADABLE_READER: u128 = 6;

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

#[tokio::test]
async fn new_sign_in_email_disconnect_link_names_the_sign_in() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let (password, mut directory) = account_mail(1, start)?;
        let account = password.account_id.context("missing account")?;
        let sign_in = agent_sign_in(&mut directory, account)?;
        let record = sign_in.refs.record.as_ref().context("missing sign-in")?.id;
        seed_directory(db, sign_in.tenant_id, &directory).await?;
        let clock = Arc::new(TestClock::new(start));
        queue_mail(db, core_types(), &directory, &clock, &[sign_in]).await?;

        let notifier = Arc::new(CapturingNotifier::default());
        let mut settings = worker_settings(directory, clock, notifier.clone(), None)?;
        settings.released = released(&["agent_view"]);
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let rows = settled(db, account).await;
        jobs.stop().await;
        rows?;

        let email = notifier.emails().pop().context("no email")?;
        let link = format!("action=disconnect&sign_in={record}");
        assert!(email.text.contains(&link), "{}", email.text);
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
            footer: verbatim("Lorebay always sends urgent notices. You can't turn them off."),
            listed: Some(verbatim("urgent notices")),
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
                .subject(verbatim(words.clone()))
                .lines(vec![verbatim(words)])
                .build(),
        )
    }
}
