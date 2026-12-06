use std::slice::from_ref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::Event;
use lorebay_notifications::{
    Action, AddressRead, AddressedSend, Category, Channel, CurrentNotification, Delivery,
    DeliveryIntent, DeliveryState, EmailClass, EmailPace, EmailRule, Link, NotificationClass,
    NotificationFacts, Notifier, NotifierCapabilities, RenderContext, RenderedEmail, TypeRegistry,
    core_types, list_deliveries,
};
use serde_json::json;
use tokio::sync::Semaphore;
use tokio::time::timeout;
use uuid::Uuid;

use super::{
    CONFIRM, CONFIRM_ADDRESS, PREVIOUS, account_mail, addressed_event, declaration, delivery_when,
    queue_mail,
};
use crate::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, WAIT, run_worker, with_database,
    worker_settings,
};
use crate::pipeline::{Directory, fan_out, set_unavailable_kept_reader};
use crate::unsubscribe::keys;

const RECOVERING_READER: u128 = 5;
const KEPT_UNREADABLE_READER: u128 = 6;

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
                identical_open_requests: 2,
                ..NotificationFacts::default()
            })),
        ),
        (
            KEPT_UNREADABLE_READER,
            Some(CurrentNotification::Ready(NotificationFacts {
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
            owed: record,
            address: "bad\raddress@example.test",
        });
        let mut notice = declaration(
            CONFIRM,
            NotificationClass::Activity { category: None },
            EmailRule::Always {
                phrase: "confirmation emails".into(),
                pace: EmailPace::AtOnce,
            },
        );
        notice.address = Some(authority.clone());
        let mut types = core_types();
        types.push(notice);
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
            owed: record_id,
            address: CONFIRM_ADDRESS,
        });
        let mut notice = declaration(
            CONFIRM,
            NotificationClass::Activity { category: None },
            EmailRule::Always {
                phrase: "confirmation emails".into(),
                pace: EmailPace::AtOnce,
            },
        );
        notice.address = Some(authority.clone());
        let (mut ended, ended_id) = addressed_event()?;
        ended.occurred_at = start;
        queue_mail(
            db,
            vec![notice.clone()],
            &directory,
            &clock,
            &[event, ended],
        )
        .await?;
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
            clock.set(retry.next_attempt_at);
            delivery_when(db, record_id, |row| row.state == DeliveryState::Sent).await
        }
        .await;
        jobs.stop().await;
        assert!(result?.address.is_none());
        assert_record_mail(&notifier.emails());
        assert_eq!(authority.attempt.load(Ordering::SeqCst), 2);
        Ok(())
    })
    .await
}

fn assert_record_mail(emails: &[RenderedEmail]) {
    assert_eq!(emails.len(), 2);
    for (index, mail) in emails.iter().enumerate() {
        let token = format!("authority-{}", index + 1);
        assert_eq!(mail.to, CONFIRM_ADDRESS);
        assert!(mail.text.contains(&token) && mail.html.contains(&token));
        assert!(!mail.text.contains("UTC") && !mail.text.contains("Berlin time"));
        assert!(!format!("{mail:?}").contains(&token));
        assert!(mail.unsubscribe.is_none());
    }
}

struct RecordAuthority {
    attempt: AtomicUsize,
    owed: Uuid,
    address: &'static str,
}

impl AddressRead for RecordAuthority {
    fn address<'a>(&'a self, _event: &'a Event) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async { Ok(Some(self.address.into())) })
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
            let attempt = self.attempt.fetch_add(1, Ordering::SeqCst) + 1;
            let mut url = context
                .web_base
                .clone()
                .context("missing web base")?
                .join("confirm")?;
            url.set_query(Some(&format!("authority-{attempt}")));
            Ok(AddressedSend::Owed {
                action: Some(
                    Action::builder()
                        .sentence("Confirm access.")
                        .link(Some(Link::builder().label("Confirm").url(url).build()))
                        .build(),
                ),
            })
        })
    }
}
