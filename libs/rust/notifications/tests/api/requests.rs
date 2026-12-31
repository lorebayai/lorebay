use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{Actor, ActorChannel, ActorKind, Event, RecordRef, Refs, States};
use lorebay_messages::Value as MessageValue;
use lorebay_notifications::{
    Category, CurrentNotification, DecisionFacts, DeliveryIntent, DeliveryState, EmailPace,
    EmailRule, NotificationClass, NotificationFacts, NotificationType, REQUESTS_ANSWERED_TYPE_KEY,
    RenderedEmail, RequestFacts, TypeRegistry, core_types, list_deliveries,
};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::delivery::{declaration, queue_mail};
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
        let (emails, rows) = mail(db, asks.to_vec(), AT.parse()?, 200).await?;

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
        let (emails, rows) = mail(db, asks, due, 200).await?;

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
    cut_title: usize,
) -> Result<(Vec<RenderedEmail>, Vec<DeliveryIntent>)> {
    let directory = directory(&asks);
    seed_directory(db, Some(TENANT), &directory).await?;
    let clock = Arc::new(TestClock::new(now));
    let events: Vec<_> = asks.into_iter().map(|(event, _)| event).collect();
    queue_mail(db, types(), &directory, &clock, &events).await?;
    let notifier = Arc::new(CapturingNotifier::default());
    let mut settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
    settings.emails.cut_title = cut_title;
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
        let (emails, _) = mail(db, vec![(event, current)], AT.parse()?, 200).await?;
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

#[tokio::test]
async fn email_cuts_title_and_inbox_keeps_it_whole() -> Result<()> {
    with_database(async |db| {
        let registry = TypeRegistry::new(core_types())?;
        let notice = registry.get("requests.waiting").context("waiting type")?;
        let event = request_event("request.created", json!({"kind":"question"}))?;
        let fields = notice.handler.fields(&event).context("fields")?;
        let title = "Launch milestones for the first customer group and their teams";
        let request = RequestFacts {
            target_title: Some(title.to_owned()),
            ..question("Can this go out today?")?
        };
        let mut context = render_context()?;
        context.names = names();
        context.request = Some(Box::new(request.clone()));
        let inbox = notice.handler.render(&fields, &context).context("inbox")?;
        assert!(inbox.subject.english().contains(title));
        let (sent, _) = mail(db, vec![(event, ready(request))], AT.parse()?, 50).await?;
        let email = sent.first().context("sent email")?;
        let kept: String = title.chars().take(50).collect();
        let cut = format!("{}…", kept.trim_end());
        assert!(email.subject.contains(&cut), "{}", email.subject);
        assert!(!email.subject.contains(title));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn answered_email_cuts_host_title_and_inbox_keeps_it_whole() -> Result<()> {
    with_database(async |db| {
        let title = "Launch milestones for the first customer group and their teams";
        let decision = DecisionFacts {
            target_key: None,
            target_title: Some(title.to_owned()),
            words: None,
            ..sample_decision_facts()?
        };
        let event = resolved_event(
            "AnswerRequest",
            "question",
            Some(LARK),
            Some(Uuid::now_v7()),
            "resolved",
        )?;
        let registry = TypeRegistry::new(core_types())?;
        let notice = registry
            .get(REQUESTS_ANSWERED_TYPE_KEY)
            .context("answered type")?;
        let fields = notice.handler.fields(&event).context("fields")?;
        let mut context = render_context()?;
        context.names = names();
        context.decision = Some(Box::new(decision.clone()));
        let inbox = notice.handler.render(&fields, &context).context("inbox")?;
        assert!(inbox.subject.english().contains(title));
        let current = CurrentNotification::Ready(
            NotificationFacts::builder()
                .names(names())
                .decision(Some(Box::new(decision)))
                .build(),
        );
        let (sent, _) = mail(db, vec![(event, current)], AT.parse()?, 50).await?;
        let email = sent.first().context("sent email")?;
        let kept: String = title.chars().take(50).collect();
        assert!(
            email.subject.contains(&format!("{}…", kept.trim_end())),
            "{}",
            email.subject
        );
        assert!(!email.subject.contains(title));
        assert!(email.text.contains(title));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn ownership_offer_reminder_and_waiting_email_use_own_headline_and_unquoted_words()
-> Result<()> {
    with_database(async |db| {
        let offer = "Harbor offered you G-4 Refunds batch 3.";
        let mut waiting = request_event(
            "request.created",
            json!({"kind": "ownership", "blocking": true}),
        )?;
        waiting.refs.space_id = Some(SPACE);
        let mut reminder = request_event("request.reminder_due", json!({"kind": "ownership"}))?;
        reminder.occurred_at = "2026-12-04T09:10:00Z".parse()?;
        let facts = RequestFacts {
            target_title: Some("Refunds batch 3".into()),
            words: offer.into(),
            waiting_since: "2026-12-04T09:02:00Z".parse()?,
            ..question(offer)?
        };
        let (emails, _) = mail(
            db,
            vec![
                (waiting, ready(facts.clone())),
                (reminder, ready(facts)),
            ],
            "2026-12-04T09:10:00Z".parse()?,
            200,
        )
        .await?;
        let ask = by_subject(
            &emails,
            "Harbor offered you ownership of Refunds batch 3 · Annual plans",
        )?;
        let remind = by_subject(
            &emails,
            "Still waiting on you since 10:02 AM Berlin time: Harbor offered you ownership of Refunds batch 3 · Annual plans",
        )?;
        for email in [ask, remind] {
            assert!(email.text.contains(offer), "{}", email.text);
            assert!(!email.text.contains(&format!("\"{offer}\"")), "{}", email.text);
        }
        Ok(())
    })
    .await
}
