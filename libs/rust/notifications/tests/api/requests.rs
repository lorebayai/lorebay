use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::slice::from_ref;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Event, HandlerFailure, RecordRef, Refs, States,
};
use lorebay_messages::Value as MessageValue;
use lorebay_notifications::{
    Category, Choice, CurrentNotification, DecisionFacts, DeliveryIntent, DeliveryState, EmailPace,
    EmailRule, IdenticalAsk, NotificationClass, NotificationFacts, NotificationType,
    REQUESTS_ANSWERED_TYPE_KEY, RenderedEmail, RequestFacts, TypeRegistry, core_types,
    list_deliveries, set_notification_preference,
};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::delivery::{declaration, delivery_when, queue_mail};
use crate::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, moment, render_context, request_facts,
    run_worker, seed_directory, until, values, with_database, worker_settings,
};
use crate::pipeline::Directory;
use crate::unsubscribe::keys;

const TENANT: Uuid = Uuid::from_u128(1_900);
const SPACE: Uuid = Uuid::from_u128(1_901);
const HARBOR: Uuid = Uuid::from_u128(1_902);
const SAM: Uuid = Uuid::from_u128(1_903);
const LARK: Uuid = Uuid::from_u128(1_904);
const PRIYA: Uuid = Uuid::from_u128(1_905);
const LEDGER: Uuid = Uuid::from_u128(1_906);
const INKWELL: Uuid = Uuid::from_u128(1_907);
const LARK_ACCOUNT: Uuid = Uuid::from_u128(1);
const SHORT_LINK: &str = "https://lorebay.example.com/team/r/k3x9";
const SAME_DAY: &str = "Still waiting on you since 10:02 AM Berlin time: Harbor's question on Refunds batch 3 · Annual plans";
const LATER_DAY: &str =
    "Still waiting on you since Monday: Harbor's question on Refunds batch 3 · Annual plans";
const AFTER_MIDNIGHT_IN_BERLIN: &str = "Still waiting on you since 12:30 AM Berlin time: Harbor's question on Refunds batch 3 · Annual plans";
const MULTI_LINE: &str = "Can the batch\n  go out\ttoday? The bank closes at five and the run takes an hour, so say which.";
const MULTI_LINE_SUBJECT: &str = "Harbor asks you: \"Can the batch go out today? The bank closes at five and the run takes an hour, s…\" · Refunds batch 3 · Annual plans";
const HOST_KEY: &str = "test.host_request";
const GENERIC_WHY: &str = "because of your Waiting on you setting";

#[tokio::test]
async fn requests_waiting_sends_question_and_skips_it_when_resolved_at_send() -> Result<()> {
    with_database(async |db| {
        let resolved = request_event("request.created", json!({"kind": "question"}))?;
        let plain = request_event("request.created", json!({"kind": "question"}))?;
        let chat = request_event("request.created", json!({"kind": "question"}))?;
        let host = moment(HOST_KEY, "AskRequest", serde_json::Map::new())?;
        let host = Event {
            tenant_id: Some(TENANT),
            recipients: vec![LARK],
            ..host
        };
        let bare = CurrentNotification::Ready(NotificationFacts::builder().names(names()).build());
        let asks = [
            (host.clone(), bare),
            (resolved.clone(), CurrentNotification::Resolved),
            (
                plain.clone(),
                ready(question("Can the refund batch go out today?")?),
            ),
            (
                chat.clone(),
                ready(RequestFacts {
                    has_chat: true,
                    ..question("Should Lark hold the invoice run?")?
                }),
            ),
        ];
        let (emails, rows) = mail(db, asks.to_vec(), AT.parse()?).await?;

        let skipped = row_for(&rows, &resolved)?;
        assert_eq!(
            (skipped.state, skipped.reason.as_deref()),
            (DeliveryState::Skipped, Some("resolved")),
            "a question answered elsewhere before the send is not emailed"
        );
        assert_eq!(
            emails.len(),
            3,
            "each open question and the Host's request is emailed once"
        );
        assert_question_email(&emails)?;
        let hosted = by_subject(&emails, "Your update")?;
        assert_eq!(
            row_for(&rows, &host)?.attempts,
            1,
            "a Host's request type needs no request facts, so its email is not retried"
        );
        assert!(
            hosted.text.contains(GENERIC_WHY) && !hosted.text.contains("Sent because this"),
            "a Host's request type keeps the category's generic footer"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn requests_waiting_titles_email_by_trigger() -> Result<()> {
    with_database(async |db| {
        let cut = format!("{}…", "x".repeat(80));
        let asks = trigger_asks()?;
        let (emails, _) = mail(db, asks.to_vec(), AT.parse()?).await?;

        let mut subjects: Vec<_> = emails.iter().map(|email| email.subject.clone()).collect();
        subjects.sort();
        let mut expected = vec![
            "Sam handed you Harbor's question on Refunds batch 3 · Annual plans".to_owned(),
            "Sam reassigned you Harbor's blocked goal on Refunds batch 3 · Annual plans".to_owned(),
            "Sam reassigned you Harbor's approval on Refunds batch 3 · Annual plans".to_owned(),
            "Harbor's question on Refunds batch 3 passed to you from Priya · Annual plans"
                .to_owned(),
            "Harbor asks you to approve: Ship the refund batch · Refunds batch 3 · Annual plans"
                .to_owned(),
            "Harbor asks you to unblock Refunds batch 3: \"Unblock refunds\" · Annual plans"
                .to_owned(),
            format!("Harbor asks you: \"{cut}\" · Refunds batch 3 · Annual plans"),
            "Harbor asks you: \"Anything for Acme?\" · Refunds batch 3 · Acme".to_owned(),
            "Harbor asks you: \"Where should it go?\" · Refunds batch 3 · Annual plans".to_owned(),
            MULTI_LINE_SUBJECT.to_owned(),
            format!(
                "Harbor asks you: \"{}…\" · Refunds batch 3 · Annual plans",
                "a".repeat(79)
            ),
        ];
        expected.sort();
        assert_eq!(
            subjects, expected,
            "each trigger and kind has its own title"
        );

        assert_passed_on_reason(&emails)?;
        assert_trigger_details(&emails)?;
        assert_quote_details(&emails)?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn requests_reminder_sends_once_and_skips_when_resolved() -> Result<()> {
    with_database(async |db| {
        let due = AT.parse::<DateTime<Utc>>()? + TimeDelta::hours(3);
        let reminders = [
            (AT, Some(SAME_DAY)),
            ("2026-11-30T09:02:00Z", Some(LATER_DAY)),
            ("2026-12-03T23:30:00Z", Some(AFTER_MIDNIGHT_IN_BERLIN)),
            (AT, None),
        ]
        .map(|(since, subject)| -> Result<_> {
            let mut event = request_event("request.reminder_due", json!({"kind": "question"}))?;
            event.occurred_at = due;
            let current = match subject {
                Some(_) => ready(RequestFacts {
                    waiting_since: since.parse()?,
                    ..question("Can the refund batch go out today?")?
                }),
                None => CurrentNotification::Resolved,
            };
            Ok((event, current, subject))
        });
        let reminders = reminders.into_iter().collect::<Result<Vec<_>>>()?;
        let asks = reminders
            .iter()
            .map(|(event, current, _)| (event.clone(), current.clone()))
            .collect();
        let (emails, rows) = mail(db, asks, due).await?;

        assert_eq!(rows.len(), 4, "each reminder owes one intent");
        assert!(
            rows.iter()
                .all(|row| row.purpose == "reminder" && row.attempts == 1),
            "a reminder is its own purpose and is tried once"
        );
        assert_reminder_outcomes(&rows, &emails, &reminders)?;
        assert_eq!(
            emails.len(),
            3,
            "three open reminders are emailed, and the resolved one is not"
        );
        let first = &emails[0];
        assert!(
            first
                .text
                .contains("Sent because this question waits on you in Acme.")
                && first.text.contains("Answer in Lorebay:"),
            "a reminder carries the request's footer and its action"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn requests_reminder_stays_outside_agents_hour() -> Result<()> {
    with_database(async |db| {
        let agent = json!({"asker_agent": HARBOR});
        let ask = |kind: &str| {
            let mut metadata = json!({"kind": "question"});
            if let (Value::Object(metadata), Value::Object(agent)) = (&mut metadata, agent.clone())
            {
                metadata.extend(agent);
            }
            request_event(kind, metadata)
        };
        let kinds = [
            "request.created",
            "request.created",
            "request.created",
            "request.created",
            "request.reminder_due",
            "request.reminder_due",
            "request.created",
        ];
        let mut asks = Vec::new();
        for kind in kinds {
            asks.push((
                ask(kind)?,
                ready(question("Can the refund batch go out today?")?),
            ));
        }
        let directory = directory(&asks);
        seed_directory(db, Some(TENANT), &directory).await?;
        let clock = Arc::new(TestClock::new(AT.parse()?));
        let events: Vec<_> = asks.into_iter().map(|(event, _)| event).collect();
        queue_mail(db, core_types(), &directory, &clock, &events).await?;

        let rows = list_deliveries(db.database.connection(), LARK_ACCOUNT).await?;
        let count = |purpose: &str| rows.iter().filter(|row| row.purpose == purpose).count();
        assert_eq!(
            (count("request"), count("reminder"), count("batched")),
            (5, 2, 0),
            "reminders take no place in an agent's hour, so all five requests stay their own emails"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn requests_waiting_retries_when_read_answers_without_request() -> Result<()> {
    with_database(async |db| {
        let event = request_event("request.created", json!({"kind": "question"}))?;
        let bare = CurrentNotification::Ready(NotificationFacts::builder().names(names()).build());
        let directory = directory(&[(event.clone(), bare)]);
        seed_directory(db, Some(TENANT), &directory).await?;
        let clock = Arc::new(TestClock::new(AT.parse()?));
        queue_mail(db, core_types(), &directory, &clock, from_ref(&event)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let retry = delivery_when(db, LARK_ACCOUNT, |row| {
            row.reason.as_deref() == Some("core_unavailable")
        })
        .await;
        jobs.stop().await;
        assert_eq!(
            retry?.state,
            DeliveryState::Pending,
            "an answer without the request's facts waits for a complete one"
        );
        assert!(
            notifier.emails().is_empty(),
            "an email the facts cannot complete is not sent"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn requests_waiting_writes_nothing_when_request_is_not_question_approval_or_blocking()
-> Result<()> {
    with_database(async |db| {
        let events = [
            request_event(
                "request.created",
                json!({"kind": "proposal", "blocking": false}),
            )?,
            request_event("request.created", json!({"kind": "result"}))?,
            request_event(
                "request.created",
                json!({"kind": "result", "blocking": false}),
            )?,
            request_event("request.created", json!({}))?,
            request_event("request.created", json!({"kind": "  "}))?,
        ];
        let directory = directory(&[]);
        seed_directory(db, Some(TENANT), &directory).await?;
        let clock = Arc::new(TestClock::new(AT.parse()?));
        queue_mail(db, core_types(), &directory, &clock, &events).await?;
        assert!(
            list_deliveries(db.database.connection(), LARK_ACCOUNT)
                .await?
                .is_empty(),
            "a result, an unmarked request or one without a kind owes no email"
        );

        let blocking = request_event(
            "request.created",
            json!({"kind": "result", "blocking": true}),
        )?;
        queue_mail(db, core_types(), &directory, &clock, &[blocking]).await?;
        assert_eq!(
            list_deliveries(db.database.connection(), LARK_ACCOUNT)
                .await?
                .len(),
            1,
            "a Blocking request of any kind waits on its reader"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn identical_questions_write_one_intent() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let later = start + TimeDelta::hours(25);
        let (first, second, third, fourth) = (
            ask_at("question", later)?,
            ask_at("question", later)?,
            ask_at("question", later)?,
            ask_at("question", later)?,
        );
        let approval = ask_at("approval", later)?;
        let reassigned = Event {
            id: Uuid::now_v7(),
            kind: "request.reassigned".into(),
            ..first.clone()
        };
        let facts = question("Can the batch go out?")?;
        let mut asks: Vec<_> = [&first, &second, &third, &fourth, &reassigned]
            .iter()
            .map(|event| ((*event).clone(), twice(facts.clone())))
            .collect();
        asks.push((approval.clone(), ready(facts.clone())));
        let mut directory = directory(&asks);
        directory.identical = [&second, &fourth]
            .map(|event| (record_of(event), LARK))
            .into();
        let clock = Arc::new(TestClock::new(AT.parse()?));

        let stale = ask_at("question", start)?;
        let expired = ask_at("question", start)?;
        seed_directory(db, Some(TENANT), &directory).await?;
        queue_mail(db, core_types(), &directory, &clock, from_ref(&stale)).await?;
        clock.set(later);
        let opening = [expired, first.clone(), approval.clone()];
        queue_mail(db, core_types(), &directory, &clock, &opening).await?;
        assert!(
            asked(&directory)?.is_empty(),
            "a person with no live earlier question is never asked: an intent or a question past its expiry is not earlier, and an approval is never compared"
        );
        assert_opted_out_never_compared(db, &directory, &clock, ask_at("question", later)?).await?;
        queue_mail(db, core_types(), &directory, &clock, from_ref(&second)).await?;
        assert_eq!(
            asked(&directory)?,
            [ask_for(&second, &[&first])],
            "a later batch compares with the question intents already written"
        );
        let batch = [third.clone(), fourth.clone()];
        queue_mail(db, core_types(), &directory, &clock, &batch).await?;
        assert_batch_comparison(db, &directory, [&stale, &first, &approval, &third, &fourth])
            .await?;
        queue_mail(db, core_types(), &directory, &clock, from_ref(&reassigned)).await?;
        assert_eq!(
            asked(&directory)?[3],
            ask_for(&reassigned, &[&third]),
            "a request handed again is never compared with its own earlier intent"
        );

        assert_identical_emails(&deliver_all(db, directory, clock).await?);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn identical_questions_fail_read_when_directory_read_fails() -> Result<()> {
    with_database(async |db| {
        let first = request_event("request.created", json!({"kind": "question"}))?;
        let second = request_event("request.created", json!({"kind": "question"}))?;
        let mut directory = directory(&[]);
        seed_directory(db, Some(TENANT), &directory).await?;
        let clock = Arc::new(TestClock::new(AT.parse()?));
        queue_mail(db, core_types(), &directory, &clock, from_ref(&first)).await?;
        directory.identical_failure = Some(HandlerFailure {
            code: "identical_unavailable",
            step: None,
        });

        let failed = queue_mail(db, core_types(), &directory, &clock, from_ref(&second)).await;
        assert!(
            failed.is_err(),
            "a question that cannot be compared is retried, not written"
        );
        assert_eq!(
            list_deliveries(db.database.connection(), LARK_ACCOUNT)
                .await?
                .len(),
            1,
            "a failed comparison writes no intent for the second question"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn sixth_request_email_in_hour_becomes_batched_summary() -> Result<()> {
    with_database(async |db| {
        let hours = Hours::new()?;
        let directory = hours.directory()?;
        seed_directory(db, Some(TENANT), &directory).await?;
        let clock = Arc::new(TestClock::new(AT.parse()?));

        for events in [&hours.harbor, &hours.ledger, &hours.inkwell] {
            queue_mail(db, core_types(), &directory, &clock, events).await?;
        }
        clock.set(hours.next_hour.occurred_at);
        queue_mail(
            db,
            core_types(),
            &directory,
            &clock,
            from_ref(&hours.next_hour),
        )
        .await?;
        let rows = list_deliveries(db.database.connection(), LARK_ACCOUNT).await?;
        hours.assert_windows(&rows);

        let emails = deliver_all(db, directory, clock).await?;
        let summary = by_subject(&emails, "More from Harbor are waiting")?;
        assert!(
            summary.text.contains(&format!(
                "Open Waiting on you: https://lorebay.example.com/team/inbox?namespace={TENANT}"
            )) && summary
                .html
                .contains(&format!("/team/inbox?namespace={TENANT}")),
            "the summary links to the Waiting on you page under the web prefix"
        );
        Ok(())
    })
    .await
}

struct Hours {
    harbor: Vec<Event>,
    ledger: Vec<Event>,
    inkwell: Vec<Event>,
    next_hour: Event,
}

impl Hours {
    fn new() -> Result<Self> {
        let from = |agent: Uuid, kinds: &[&str]| {
            kinds
                .iter()
                .map(|kind| request_event(kind, json!({"kind": "question", "asker_agent": agent})))
                .collect::<Result<Vec<_>>>()
        };
        let created = "request.created";
        let mut next_hour = from(HARBOR, &[created])?.remove(0);
        next_hour.occurred_at += TimeDelta::minutes(61);
        Ok(Self {
            harbor: from(HARBOR, &[created; 7])?,
            ledger: from(
                LEDGER,
                &[
                    created,
                    created,
                    created,
                    created,
                    "request.handed_off",
                    created,
                ],
            )?,
            inkwell: from(INKWELL, &[created; 7])?,
            next_hour,
        })
    }

    fn directory(&self) -> Result<Directory> {
        let facts = question("Can the batch go out?")?;
        let asks: Vec<_> = [&self.harbor, &self.ledger, &self.inkwell]
            .into_iter()
            .flatten()
            .chain([&self.next_hour])
            .map(|event| (event.clone(), ready(facts.clone())))
            .collect();
        let mut directory = directory(&asks);
        directory.identical = [&self.inkwell[4], &self.inkwell[5]]
            .map(|event| (record_of(event), LARK))
            .into();
        for agent in [HARBOR, LEDGER] {
            directory.summaries.insert(
                (LARK_ACCOUNT, agent),
                CurrentNotification::Ready(NotificationFacts::builder().names(names()).build()),
            );
        }
        Ok(directory)
    }

    fn assert_windows(&self, rows: &[DeliveryIntent]) {
        let shapes = [
            (
                shape(rows, &self.harbor, HARBOR),
                (5, 1),
                "the sixth email in an agent's hour is a summary, and a seventh writes nothing",
            ),
            (
                shape(rows, from_ref(&self.next_hour), HARBOR),
                (1, 1),
                "an email in the next hour starts a new window and joins no summary",
            ),
            (
                shape(rows, &self.ledger, LEDGER),
                (5, 1),
                "a request handed to the person counts toward the asking agent's hour",
            ),
            (
                shape(rows, &self.inkwell, INKWELL),
                (5, 0),
                "an identical question counts nothing toward the agent's hour",
            ),
        ];
        for (actual, expected, message) in shapes {
            assert_eq!(actual, expected, "{message}");
        }
    }
}

fn assert_identical_emails(emails: &[RenderedEmail]) {
    assert_eq!(
        emails.len(),
        4,
        "the first, approval, third and reassigned emails are sent"
    );
    let line = "2 identical requests are waiting on you.";
    let (approvals, questions): (Vec<_>, Vec<_>) = emails
        .iter()
        .partition(|email| email.subject.contains("to approve"));
    assert!(
        questions.len() == 3 && questions.iter().all(|email| email.text.contains(line)),
        "each question email states how many identical requests are waiting"
    );
    assert!(
        approvals.iter().all(|email| !email.text.contains(line)),
        "an approval is never counted as identical"
    );
}

fn ask_at(kind: &str, at: DateTime<Utc>) -> Result<Event> {
    let mut event = request_event("request.created", json!({"kind": kind}))?;
    event.occurred_at = at;
    Ok(event)
}

async fn assert_opted_out_never_compared(
    db: &TestDatabase,
    directory: &Directory,
    clock: &Arc<TestClock>,
    muted: Event,
) -> Result<()> {
    let database = &db.database;
    let before = list_deliveries(database.connection(), LARK_ACCOUNT)
        .await?
        .len();
    set_notification_preference(database, LARK_ACCOUNT, Category::WaitingOnYou, Choice::Off)
        .await?;
    queue_mail(db, core_types(), directory, clock, &[muted]).await?;
    set_notification_preference(database, LARK_ACCOUNT, Category::WaitingOnYou, Choice::On).await?;
    assert!(
        asked(directory)?.is_empty()
            && list_deliveries(database.connection(), LARK_ACCOUNT)
                .await?
                .len()
                == before,
        "a person who turned Waiting on you off is never compared and owes no email"
    );
    Ok(())
}

async fn assert_batch_comparison(
    db: &TestDatabase,
    directory: &Directory,
    [stale, first, approval, third, fourth]: [&Event; 5],
) -> Result<()> {
    assert_eq!(
        asked(directory)?[1..],
        [ask_for(third, &[first]), ask_for(fourth, &[first, third])],
        "the batch's earlier questions join the intents, and an identical one is in neither"
    );
    let rows = list_deliveries(db.database.connection(), LARK_ACCOUNT).await?;
    let sources: BTreeSet<_> = rows.iter().map(|row| row.source_key.clone()).collect();
    let expected: BTreeSet<_> = [stale, first, approval, third]
        .map(|event| format!("event:{}", event.id))
        .into();
    assert_eq!(
        sources, expected,
        "an identical question writes no intent, in a later batch or in the same one"
    );
    Ok(())
}

async fn deliver_all(
    db: &TestDatabase,
    directory: Directory,
    clock: Arc<TestClock>,
) -> Result<Vec<RenderedEmail>> {
    let notifier = Arc::new(CapturingNotifier::default());
    let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
    let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
    let settled = until(async || {
        let rows = list_deliveries(db.database.connection(), LARK_ACCOUNT).await?;
        Ok(rows
            .iter()
            .all(|row| row.state != DeliveryState::Pending)
            .then_some(()))
    })
    .await;
    jobs.stop().await;
    settled?;
    Ok(notifier.emails())
}

fn shape(rows: &[DeliveryIntent], events: &[Event], agent: Uuid) -> (usize, usize) {
    let sources: BTreeSet<_> = events
        .iter()
        .map(|event| format!("event:{}", event.id))
        .collect();
    let requests = rows
        .iter()
        .filter(|row| row.purpose == "request" && sources.contains(&row.source_key))
        .count();
    let summaries = rows
        .iter()
        .filter(|row| row.purpose == "batched" && row.source_key.contains(&agent.to_string()))
        .count();
    (requests, summaries)
}

fn record_of(event: &Event) -> Uuid {
    event
        .refs
        .record
        .as_ref()
        .map_or_else(Uuid::nil, |record| record.id)
}

fn ask_for(event: &Event, earlier: &[&Event]) -> IdenticalAsk {
    IdenticalAsk::builder()
        .request_id(record_of(event))
        .person_id(LARK)
        .tenant_id(TENANT)
        .earlier(
            earlier
                .iter()
                .map(|event| record_of(event))
                .collect::<Vec<_>>(),
        )
        .build()
}

fn asked(directory: &Directory) -> Result<Vec<IdenticalAsk>> {
    Ok(directory
        .asked
        .read()
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .clone())
}

fn twice(request: RequestFacts) -> CurrentNotification {
    CurrentNotification::Ready(
        NotificationFacts::builder()
            .names(names())
            .identical_open_requests(2_u32)
            .request(Some(Box::new(request)))
            .build(),
    )
}

type Reminders = [(Event, CurrentNotification, Option<&'static str>)];

fn assert_reminder_outcomes(
    rows: &[DeliveryIntent],
    emails: &[RenderedEmail],
    reminders: &Reminders,
) -> Result<()> {
    for (event, _, subject) in reminders {
        let row = row_for(rows, event)?;
        match subject {
            Some(subject) => {
                assert_eq!(
                    row.state,
                    DeliveryState::Sent,
                    "an open request is reminded"
                );
                by_subject(emails, subject)?;
            }
            None => assert_eq!(
                (row.state, row.reason.as_deref()),
                (DeliveryState::Skipped, Some("resolved")),
                "a request answered before the reminder is not reminded"
            ),
        }
    }
    Ok(())
}

fn assert_question_email(emails: &[RenderedEmail]) -> Result<()> {
    let email = by_subject(
        emails,
        "Harbor asks you: \"Can the refund batch go out today?\" · Refunds batch 3 · Annual plans",
    )?;
    assert!(
        !email.text.contains("Open the question in Lorebay."),
        "the button says it"
    );
    assert!(
        email
            .text
            .contains("Harbor, working for Ana · Annual plans · T-38 Refunds batch 3"),
        "the body names the provenance, space and target"
    );
    assert_eq!(
        email
            .text
            .matches("Can the refund batch go out today?")
            .count(),
        1,
        "the heading holds the question, so the body doesn't quote it again"
    );
    assert!(
        email
            .text
            .contains("Options: Yes · No, or an answer in your own words."),
        "a question lists its options"
    );
    assert!(
        email
            .text
            .contains(&format!("Answer in Lorebay: {SHORT_LINK}"))
            && email.html.contains(SHORT_LINK),
        "the action opens the request's short link"
    );
    assert!(
        email
            .text
            .contains("Sent because this question waits on you in Acme.")
            && !email.text.contains("Answer on the page")
            && !email.text.contains("agent's chat"),
        "the footer names the kind and namespace, and offers no chat when there is none"
    );
    assert!(
        !email.text.contains(GENERIC_WHY)
            && email
                .text
                .contains("Unsubscribe from Waiting on you email:"),
        "the request's own reason replaces the category's and the Waiting on you links stay"
    );
    assert_chat_footer(emails)
}

fn assert_chat_footer(emails: &[RenderedEmail]) -> Result<()> {
    let with_chat = by_subject(
        emails,
        "Harbor asks you: \"Should Lark hold the invoice run?\" · Refunds batch 3 · Annual plans",
    )?;
    assert!(
        with_chat
            .text
            .contains("Answer on the page or in your own agent's chat."),
        "a reader with a chat is told they can answer there"
    );
    Ok(())
}

fn assert_passed_on_reason(emails: &[RenderedEmail]) -> Result<()> {
    let passed = by_subject(
        emails,
        "Harbor's question on Refunds batch 3 passed to you from Priya · Annual plans",
    )?;
    assert!(
        passed
            .text
            .contains("It was waiting on Priya, whose role in Annual plans no longer allows it."),
        "a passed-on request says why it is with the reader"
    );
    Ok(())
}

fn assert_trigger_details(emails: &[RenderedEmail]) -> Result<()> {
    let approval = by_subject(
        emails,
        "Harbor asks you to approve: Ship the refund batch · Refunds batch 3 · Annual plans",
    )?;
    assert!(
        approval
            .text
            .starts_with("Harbor asks you to approve: Ship the refund batch\n"),
        "the heading leaves the space and task to the line below"
    );
    assert!(
        approval
            .text
            .contains(&format!("Open in Lorebay: {SHORT_LINK}")),
        "an approval opens rather than answers"
    );
    let gate = by_subject(
        emails,
        "Sam reassigned you Harbor's approval on Refunds batch 3 · Annual plans",
    )?;
    assert!(
        gate.text
            .contains(&format!("Open in Lorebay: {SHORT_LINK}"))
            && gate.text.contains("Blocking since 10:02 AM Berlin time"),
        "a Blocking approval is opened, not answered, and says when it began blocking"
    );
    let blocked_goal = by_subject(
        emails,
        "Sam reassigned you Harbor's blocked goal on Refunds batch 3 · Annual plans",
    )?;
    assert!(
        blocked_goal
            .text
            .contains(&format!("Answer in Lorebay: {SHORT_LINK}")),
        "a Blocked goal is always Blocking, so it is emailed and answered"
    );
    let blocking = by_subject(
        emails,
        "Harbor asks you to unblock Refunds batch 3: \"Unblock refunds\" · Annual plans",
    )?;
    assert!(
        blocking
            .text
            .contains(&format!("Answer in Lorebay: {SHORT_LINK}")),
        "a Blocking request is answered, not just opened"
    );
    assert!(
        blocking
            .text
            .contains("Blocking since 10:02 AM Berlin time on December 4, 2026"),
        "a Blocking request says when it began blocking"
    );
    assert!(
        blocking
            .text
            .contains("Sent because this blocked goal waits on you in Acme."),
        "the footer names a blocked goal by its own words"
    );
    Ok(())
}

fn assert_quote_details(emails: &[RenderedEmail]) -> Result<()> {
    let long = by_subject(
        emails,
        &format!(
            "Harbor asks you: \"{}…\" · Refunds batch 3 · Annual plans",
            "x".repeat(80)
        ),
    )?;
    assert!(
        long.text.contains(&format!("\"{}…\"", "x".repeat(300)))
            && !long.text.contains(&"x".repeat(301)),
        "the body quote is cut at 300 characters"
    );
    let multi_line = by_subject(emails, MULTI_LINE_SUBJECT)?;
    assert!(
        multi_line.text.contains(&format!("\"{MULTI_LINE}\"")),
        "the body quotes the words as the asker wrote them"
    );
    let outside = by_subject(
        emails,
        "Harbor asks you: \"Anything for Acme?\" · Refunds batch 3 · Acme",
    )?;
    assert!(
        outside
            .text
            .contains("Harbor, working for Ana · Acme · Refunds batch 3"),
        "outside a space the org stands in the space's place and the target has no key"
    );
    Ok(())
}

fn trigger_asks() -> Result<Vec<(Event, CurrentNotification)>> {
    let outside = {
        let mut event = request_event("request.created", json!({"kind": "question"}))?;
        event.refs.space_id = None;
        event
    };
    let asks = vec![
        (
            request_event("request.handed_off", json!({"kind": "question"}))?,
            ready(question("Is Annual plans still on?")?),
        ),
        (
            request_event("request.reassigned", json!({"kind": "blocked_goal"}))?,
            ready(question("Which goal first?")?),
        ),
        (
            request_event(
                "request.reassigned",
                json!({"kind": "approval", "blocking": true}),
            )?,
            ready(RequestFacts {
                blocking_since: Some(AT.parse()?),
                ..question("Gate the deploy")?
            }),
        ),
        (
            request_event(
                "request.passed_on",
                json!({"kind": "question", "cause": "role_changed"}),
            )?,
            ready(RequestFacts {
                passed_from: Some(PRIYA),
                ..question("Who signs off?")?
            }),
        ),
        (
            request_event("request.created", json!({"kind": "approval"}))?,
            ready(question("Ship the refund batch")?),
        ),
        (
            request_event(
                "request.created",
                json!({"kind": "blocked_goal", "blocking": true}),
            )?,
            ready(RequestFacts {
                blocking_since: Some(AT.parse()?),
                ..question("Unblock refunds")?
            }),
        ),
        (outside, ready(question("Anything for Acme?")?)),
    ];
    Ok(asks.into_iter().chain(wording_asks()?).collect())
}

fn wording_asks() -> Result<Vec<(Event, CurrentNotification)>> {
    let long = "x".repeat(350);
    Ok(vec![
        (
            request_event("request.created", json!({"kind": "question"}))?,
            ready(question(&long)?),
        ),
        (
            request_event("request.created", json!({"kind": "question"}))?,
            ready(question(MULTI_LINE)?),
        ),
        (
            request_event("request.created", json!({"kind": "question"}))?,
            ready(question(&format!(
                "{}\n\n{}",
                "a".repeat(79),
                "b".repeat(20)
            ))?),
        ),
        (
            request_event("request.created", json!({"kind": "question"}))?,
            ready(RequestFacts {
                target_title: Some("Refunds\nbatch  3".into()),
                ..question("Where should it go?")?
            }),
        ),
    ])
}

fn ready(request: RequestFacts) -> CurrentNotification {
    CurrentNotification::Ready(
        NotificationFacts::builder()
            .names(names())
            .request(Some(Box::new(request)))
            .build(),
    )
}

fn types() -> Vec<NotificationType> {
    let mut types = core_types();
    types.push(declaration(
        HOST_KEY,
        NotificationClass::Activity {
            category: Some(Category::WaitingOnYou),
        },
        EmailRule::ByCategory {
            pace: EmailPace::Batched,
        },
    ));
    types
}

fn question(words: &str) -> Result<RequestFacts> {
    Ok(RequestFacts {
        words: words.into(),
        ..request_facts()?
    })
}

fn names() -> BTreeMap<Uuid, MessageValue> {
    values(stored_names())
}

fn stored_names() -> BTreeMap<Uuid, String> {
    BTreeMap::from([
        (TENANT, "Acme".into()),
        (SPACE, "Annual plans".into()),
        (HARBOR, "Harbor".into()),
        (SAM, "Sam".into()),
        (LARK, "Lark".into()),
        (PRIYA, "Priya".into()),
        (LEDGER, "Ledger".into()),
        (INKWELL, "Inkwell".into()),
    ])
}

fn directory(asks: &[(Event, CurrentNotification)]) -> Directory {
    let directory = Directory {
        accounts: HashMap::from([(LARK, LARK_ACCOUNT)]),
        addresses: HashMap::from([(LARK_ACCOUNT, "member@example.test".into())]),
        current: asks
            .iter()
            .map(|(event, current)| ((LARK_ACCOUNT, event.id), current.clone()))
            .collect(),
        ..Directory::default()
    };
    directory
        .zones
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(LARK_ACCOUNT, "Europe/Berlin".into());
    *directory
        .names
        .write()
        .unwrap_or_else(PoisonError::into_inner) = stored_names().into_iter().collect();
    directory
}

fn request_event(kind: &str, metadata: Value) -> Result<Event> {
    let Value::Object(metadata) = metadata else {
        anyhow::bail!("request metadata is an object");
    };
    let mut event = moment(kind, "AskRequest", metadata)?;
    event.tenant_id = Some(TENANT);
    event.recipients = vec![LARK];
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Person)
            .person_id(SAM)
            .channel(ActorChannel::Web)
            .build(),
    );
    event.refs = Refs::builder()
        .space_id(Some(SPACE))
        .record(Some(
            RecordRef::builder()
                .kind("request")
                .id(Uuid::now_v7())
                .key(None::<String>)
                .build(),
        ))
        .build();
    Ok(event)
}

async fn mail(
    db: &TestDatabase,
    asks: Vec<(Event, CurrentNotification)>,
    now: DateTime<Utc>,
) -> Result<(Vec<RenderedEmail>, Vec<DeliveryIntent>)> {
    let directory = directory(&asks);
    seed_directory(db, Some(TENANT), &directory).await?;
    let clock = Arc::new(TestClock::new(now));
    let events: Vec<_> = asks.into_iter().map(|(event, _)| event).collect();
    queue_mail(db, types(), &directory, &clock, &events).await?;
    let notifier = Arc::new(CapturingNotifier::default());
    let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
    let jobs = run_worker(db, TypeRegistry::new(types())?, settings).await?;
    let rows = until(async || {
        let rows = list_deliveries(db.database.connection(), LARK_ACCOUNT).await?;
        Ok((rows.len() == events.len()
            && rows.iter().all(|row| row.state != DeliveryState::Pending))
        .then_some(rows))
    })
    .await;
    jobs.stop().await;
    Ok((notifier.emails(), rows?))
}

fn row_for<'a>(rows: &'a [DeliveryIntent], event: &Event) -> Result<&'a DeliveryIntent> {
    rows.iter()
        .find(|row| row.source_key == format!("event:{}", event.id))
        .context("the event owes an intent")
}

fn by_subject<'a>(emails: &'a [RenderedEmail], subject: &str) -> Result<&'a RenderedEmail> {
    emails
        .iter()
        .find(|email| email.subject == subject)
        .with_context(|| format!("no email titled {subject}"))
}

#[tokio::test]
async fn goal_proposal_waits_for_owner_in_email() -> Result<()> {
    with_database(async |db| {
        let mut asks = Vec::new();
        for trigger in ["request.created", "request.handed_off"] {
            let event =
                request_event(trigger, json!({"kind":"proposal","goal_id":Uuid::now_v7()}))?;
            let facts = RequestFacts {
                target_key: Some("G-7".into()),
                target_title: Some("Release plan".into()),
                ..question("Ship the release")?
            };
            asks.push((event, ready(facts)));
        }
        let (emails, _) = mail(db, asks, AT.parse()?).await?;
        assert_eq!(emails.len(), 2);
        assert!(
            emails
                .iter()
                .any(|e| e.subject.contains("asks you to approve: Ship the release"))
        );
        assert!(
            emails
                .iter()
                .any(|e| e.subject.contains("handed you Harbor's proposal"))
        );
        assert!(emails.iter().all(|e| e.text.contains("G-7")
            && e.text.contains(&format!("Open in Lorebay: {SHORT_LINK}"))));
        Ok(())
    })
    .await
}

#[test]
fn requests_answered_accepts_only_person_asked_questions_and_approvals() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .get(REQUESTS_ANSWERED_TYPE_KEY)
        .context("missing requests.answered")?;
    for kind in ["question", "approval"] {
        let dec = Some(Uuid::now_v7());
        let event = resolved_event("AnswerRequest", kind, Some(SAM), dec, "resolved")?;
        assert!(notice.handler.fields(&event).is_some(), "{kind} accepted");
        assert_eq!(
            notice.handler.recipients(&event),
            Some(BTreeSet::from([SAM]))
        );
        assert_eq!(notice.handler.agent(&event), None);
    }
    assert_rejected_resolved_events(notice)
}

fn assert_rejected_resolved_events(notice: &NotificationType) -> Result<()> {
    for (op, kind, asker, dec, after) in [
        (
            "AnswerRequest",
            "proposal",
            Some(SAM),
            Some(Uuid::now_v7()),
            "resolved",
        ),
        (
            "AcceptTask",
            "result",
            Some(SAM),
            Some(Uuid::now_v7()),
            "resolved",
        ),
        (
            "ConfirmGoal",
            "achievement",
            Some(SAM),
            Some(Uuid::now_v7()),
            "resolved",
        ),
        (
            "WithdrawRequest",
            "question",
            Some(SAM),
            Some(Uuid::now_v7()),
            "resolved",
        ),
        ("AnswerRequest", "question", Some(SAM), None, "resolved"),
        (
            "AnswerRequest",
            "question",
            None,
            Some(Uuid::now_v7()),
            "resolved",
        ),
        (
            "WithdrawRequest",
            "question",
            Some(SAM),
            Some(Uuid::now_v7()),
            "withdrawn",
        ),
    ] {
        let event = resolved_event(op, kind, asker, dec, after)?;
        assert!(
            notice.handler.fields(&event).is_none(),
            "rejected ({op}, {kind})"
        );
    }
    Ok(())
}

#[tokio::test]
async fn requests_answered_renders_inbox_email_and_omits_words_when_absent() -> Result<()> {
    with_database(async |db| {
        let decision = sample_decision_facts()?;
        let mut event = resolved_event(
            "AnswerRequest",
            "question",
            Some(LARK),
            Some(Uuid::now_v7()),
            "resolved",
        )?;
        event.recipients = vec![LARK, PRIYA];
        let current = CurrentNotification::Ready(
            NotificationFacts::builder()
                .names(names())
                .decision(Some(Box::new(decision.clone())))
                .build(),
        );
        let (emails, _) = mail(db, vec![(event, current)], AT.parse()?).await?;
        assert_eq!(emails.len(), 1);
        assert_eq!(
            emails[0].subject,
            "Sam answered your question on T-59: \"stopping it after this run\" · Annual plans"
        );
        assert!(
            emails[0]
                .text
                .contains("This request is on T-59 Refunds batch 3 in Annual plans.")
        );
        assert!(
            emails[0]
                .text
                .contains("Lorebay always sends answers to your requests.")
        );
        assert_answered_without_words(decision)
    })
    .await
}

fn sample_decision_facts() -> Result<DecisionFacts> {
    Ok(DecisionFacts::builder()
        .decider_id(Some(SAM))
        .decision(Some("answer_request".to_owned()))
        .request_kind("question")
        .target_key(Some("T-59".to_owned()))
        .target_title(Some("Refunds batch 3".to_owned()))
        .words(Some("stopping it after this run".to_owned()))
        .space_id(Some(SPACE))
        .decided_at(None)
        .link(Some(Url::parse(
            "https://lorebay.example.com/team/annual-plans/requests/R-12",
        )?))
        .build())
}

fn assert_answered_without_words(decision: DecisionFacts) -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .get(REQUESTS_ANSWERED_TYPE_KEY)
        .context("missing type")?;
    let mut fields_event = resolved_event(
        "AnswerRequest",
        "question",
        Some(SAM),
        Some(Uuid::now_v7()),
        "resolved",
    )?;
    fields_event.recipients = vec![SAM];
    let fields = notice.handler.fields(&fields_event).context("fields")?;
    let mut ctx = render_context()?;
    ctx.names = names();
    ctx.decision = Some(Box::new(DecisionFacts {
        words: None,
        ..decision
    }));
    let rendered = notice.handler.render(&fields, &ctx).context("rendered")?;
    assert_eq!(
        rendered
            .subject
            .render(&lorebay_messages::Locale::ENGLISH)
            .as_deref(),
        Some("Sam answered your question on T-59 · Annual plans")
    );
    Ok(())
}

#[test]
fn requests_answered_words_dismissed_approved_and_declined() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .get(REQUESTS_ANSWERED_TYPE_KEY)
        .context("missing type")?;
    let base = sample_decision_facts()?;
    for (op, req_kind, dec, words, expected) in [
        (
            "DeclineRequest",
            "question",
            "decline_request",
            Some("Already handled"),
            "Sam dismissed your question on T-59: \"Already handled\" · Annual plans",
        ),
        (
            "ApproveRequest",
            "approval",
            "approve_request",
            Some("Should not appear"),
            "Sam approved your request on T-59 · Annual plans",
        ),
        (
            "DeclineRequest",
            "approval",
            "decline_request",
            Some("Out of scope"),
            "Sam declined your request on T-59: \"Out of scope\" · Annual plans",
        ),
    ] {
        let mut event = resolved_event(op, req_kind, Some(SAM), Some(Uuid::now_v7()), "resolved")?;
        event.recipients = vec![SAM];
        let fields = notice.handler.fields(&event).context("fields")?;
        let mut ctx = render_context()?;
        ctx.names = names();
        ctx.decision = Some(Box::new(DecisionFacts {
            request_kind: req_kind.to_owned(),
            decision: Some(dec.to_owned()),
            words: words.map(str::to_owned),
            ..base.clone()
        }));
        let rendered = notice.handler.render(&fields, &ctx).context("rendered")?;
        assert_eq!(
            rendered
                .subject
                .render(&lorebay_messages::Locale::ENGLISH)
                .as_deref(),
            Some(expected)
        );
    }
    Ok(())
}

#[test]
fn requests_answered_context_lines_are_sentences() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .get(REQUESTS_ANSWERED_TYPE_KEY)
        .context("missing type")?;
    let base = sample_decision_facts()?;
    for (target_key, target_title, space_id, expected) in [
        (
            Some("T-59"),
            None,
            Some(SPACE),
            "This request is on T-59 in Annual plans.",
        ),
        (None, None, None, "This request is in Acme."),
    ] {
        let mut event = resolved_event(
            "AnswerRequest",
            "question",
            Some(SAM),
            Some(Uuid::now_v7()),
            "resolved",
        )?;
        if space_id.is_none() {
            event.refs.space_id = None;
        }
        event.recipients = vec![SAM];
        let fields = notice.handler.fields(&event).context("fields")?;
        let mut ctx = render_context()?;
        ctx.names = names();
        ctx.decision = Some(Box::new(DecisionFacts {
            target_key: target_key.map(str::to_owned),
            target_title: target_title.map(str::to_owned),
            space_id,
            ..base.clone()
        }));
        let rendered = notice.handler.email_text(&fields, &ctx).context("email")?;
        assert_eq!(
            rendered
                .lines
                .first()
                .and_then(|line| line.render(&lorebay_messages::Locale::ENGLISH))
                .as_deref(),
            Some(expected)
        );
    }
    Ok(())
}

fn resolved_event(
    operation: &str,
    kind: &str,
    asker: Option<Uuid>,
    decision: Option<Uuid>,
    after: &str,
) -> Result<Event> {
    let mut event = request_event(
        "request.resolved",
        json!({
            "kind": kind,
            "asker": asker,
            "decision": decision,
        }),
    )?;
    event.operation = operation.into();
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Agent)
            .person_id(SAM)
            .agent_id(Some(HARBOR))
            .channel(ActorChannel::Mcp)
            .build(),
    );
    event.states = Some(States {
        before: Some("pending".into()),
        after: Some(after.into()),
    });
    Ok(event)
}
