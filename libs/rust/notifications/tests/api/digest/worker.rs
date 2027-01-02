use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Event, LogHandler, Position, RecordRef, Refs, inbox_records,
    read_events,
};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    AccountStop, Action, CurrentNotification, DEFAULT_DIGEST_TIMER, DIGEST_TYPE_KEY,
    DeliveryIntent, DeliveryState, DigestAsk, DigestContributions, DigestFrequency, DigestGoal,
    DigestRequest, DigestSections, DigestSetting, DigestSpace, EmailClass, EmailSettings, Link,
    NotificationFacts, QuietDays, RenderedEmail, RenderedText, TypeRegistry, core_types,
    list_inbox, set_digest_setting,
};
use serde_json::json;
use uuid::Uuid;

use super::{add_member, run_digest, seed_schedule};
use crate::delivery::{TEST_ADDRESS, delivery_when, queue_mail, queue_through};
use crate::helpers::{
    CapturingNotifier, InboxHarness, TestClock, TestDatabase, moment, named, run_worker,
    seed_directory, until, verbatim, with_database, worker_settings,
};
use crate::inbox::inbox_query;
use crate::new_work::finished_task;
use crate::pipeline::{Directory, account_event, commit_part, consumer, fan_out};
use crate::unsubscribe::keys;

const ACCOUNT: Uuid = Uuid::from_u128(1);
const FLOOR: &str = "2026-12-04T06:00:00Z";
const FIRST: &str = "2026-12-04T07:00:00Z";

#[tokio::test]
async fn digest_counts_work_outside_goals_as_news() -> Result<()> {
    for with_goals in [false, true] {
        with_database(async |db| {
            let clock = Arc::new(TestClock::new(FLOOR.parse::<DateTime<Utc>>()?));
            let (event, mut directory) = fan_out(1)?;
            let tenant = event.tenant_id.context("tenant")?;
            add_member(
                &mut directory,
                ACCOUNT,
                tenant,
                event.recipients[0],
                "Europe/Berlin",
            );
            directory
                .digest_scopes
                .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
            directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
            seed_directory(db, Some(tenant), &directory).await?;
            seed_schedule(
                db,
                &clock,
                ACCOUNT,
                (8, "Europe/Berlin"),
                DEFAULT_DIGEST_TIMER,
            )
            .await?;
            clock.set(FIRST.parse::<DateTime<Utc>>()?);
            run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, 1)).await?;
            let notifier = Arc::new(CapturingNotifier::default());
            let mut settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
            settings.sections = Arc::new(OutsideSections { with_goals });
            let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
            let delivery =
                delivery_when(db, ACCOUNT, |row| row.state != DeliveryState::Pending).await;
            jobs.stop().await;
            let delivery = delivery?;
            assert_eq!(delivery.state, DeliveryState::Sent, "{delivery:?}");
            let emails = notifier.emails();
            assert_goal_digest(
                emails.first().context("digest with outside work")?,
                with_goals,
            )
        })
        .await?;
    }
    Ok(())
}

fn assert_goal_digest(email: &RenderedEmail, with_goals: bool) -> Result<()> {
    assert!(
        email
            .subject
            .starts_with("Acme: 4 new results, nothing waiting on you"),
        "{}",
        email.subject
    );
    for part in [&email.text, &email.html] {
        assert!(part.contains("4 new results"), "{part}");
        assert!(!part.contains("results to see"), "{part}");
        assert!(part.contains("1 task failed"), "{part}");
        assert!(part.contains("Nothing is waiting on you."), "{part}");
        assert!(part.contains("Ops: 4 tasks done, 1 failed"), "{part}");
        if with_goals {
            assert!(part.contains("3 goals changed"), "{part}");
        } else {
            assert!(
                !part.contains("goal changed") && !part.contains("goals changed"),
                "{part}"
            );
        }
    }
    let preview = email.html.split("</div>").next().unwrap_or_default();
    if with_goals {
        let goal = email.text.find("A goal changed").context("goal row")?;
        let more = email
            .text
            .find("+2 more in Ops")
            .context("remaining goals")?;
        let outside = email
            .text
            .find("Ops: 4 tasks done, 1 failed")
            .context("outside work")?;
        assert!(goal < more && more < outside);
        assert!(preview.contains("A goal changed"), "{preview}");
    } else {
        assert!(preview.contains("Ops: 4 tasks done, 1 failed"), "{preview}");
    }
    Ok(())
}

struct OutsideSections {
    with_goals: bool,
}

impl DigestSections for OutsideSections {
    fn sections<'a>(&'a self, _ask: &'a DigestAsk) -> BoxFuture<'a, Result<DigestContributions>> {
        Box::pin(async {
            Ok(DigestContributions {
                requests: Vec::new(),
                goals: vec![DigestSpace {
                    name: "Ops".into(),
                    goals: self
                        .with_goals
                        .then(|| DigestGoal {
                            name: verbatim("A goal changed"),
                            url: "https://lorebay.example.com/team/goals/G-1".parse().ok(),
                            checks_passed: Some(1),
                            checks_total: Some(3),
                            state: Some("active".into()),
                            health: Some("on_track".into()),
                            status_lead: Some(verbatim("On track.")),
                            status_danger: false,
                            note: Some(verbatim("Moving forward.")),
                        })
                        .into_iter()
                        .collect(),
                    goals_url: "https://lorebay.example.com/team/goals".parse().ok(),
                    more_count: if self.with_goals { 2 } else { 0 },
                    off_track_count: 0,
                    at_risk_count: 0,
                    on_track_count: 0,
                    total_goals: 0,
                    done: 4,
                    failed: 1,
                    more: self
                        .with_goals
                        .then(|| digest_section("+2 more in Ops"))
                        .transpose()?,
                    outside: Some(digest_section("Ops: 4 tasks done, 1 failed")?),
                }],
            })
        })
    }
}

fn digest_section(subject: &str) -> Result<RenderedText> {
    Ok(RenderedText {
        subject: verbatim(subject),
        preheader: None,
        lines: Vec::new(),
        action: Some(Action {
            sentence: Some(verbatim("Open the target.")),
            link: Some(Link {
                label: verbatim("Open"),
                url: "https://lorebay.example.com/team/feed".parse()?,
            }),
        }),
    })
}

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
        clock.set(FIRST.parse::<DateTime<Utc>>()?);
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

#[tokio::test]
async fn digest_holds_only_updates_of_its_organization() -> Result<()> {
    with_database(async |db| {
        let (template, mut directory, tenant) = acme_reader_of_additions()?;
        let other = Uuid::from_u128(1_000);
        let mut elsewhere = template.clone();
        elsewhere.tenant_id = Some(other);
        let person_elsewhere = Uuid::from_u128(23);
        elsewhere.recipients = vec![person_elsewhere];
        directory.accounts.insert(person_elsewhere, ACCOUNT);
        add_member(
            &mut directory,
            ACCOUNT,
            other,
            person_elsewhere,
            "Europe/Berlin",
        );
        let account = inbox_event(&account_event(1)?, FLOOR.parse::<DateTime<Utc>>()?);
        let facts = CurrentNotification::Ready(NotificationFacts::default());
        directory
            .current
            .insert((ACCOUNT, account.id), facts.clone());
        directory
            .current_digest
            .insert((ACCOUNT, account.id), facts);
        let events = [
            addition_by(&mut directory, &template, "Nils", 10)?,
            addition_by(&mut directory, &elsewhere, "Olga", 20)?,
            account.clone(),
        ];

        let (digest, mailed) = send_digest(db, directory, &events, tenant).await?;

        assert_eq!(digest.state, DeliveryState::Sent);
        let text = &mailed
            .iter()
            .find(|email| email.class == EmailClass::Activity)
            .context("no digest")?
            .text;
        assert!(text.contains("by Nils"), "{text}");
        assert!(!text.contains("by Olga"), "{text}");
        assert!(!text.contains("password changed"), "{text}");
        let query = inbox_query(ACCOUNT, other, 10);
        let inbox = list_inbox(db.database.connection(), &query).await?;
        for event in &events[1..] {
            assert!(inbox.iter().any(|row| row.event_id == event.id));
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn digest_after_restart_covers_only_newer_updates() -> Result<()> {
    with_database(async |db| {
        let (template, mut directory, tenant) = acme_reader_of_additions()?;
        let events = [
            addition_by(&mut directory, &template, "Olga", 10)?,
            addition_by(&mut directory, &template, "Nils", 40)?,
        ];
        let at = FLOOR.parse::<DateTime<Utc>>()? + TimeDelta::minutes(30);
        directory
            .stops
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(ACCOUNT, AccountStop::Restarted { at });

        let (digest, mailed) = send_digest(db, directory, &events, tenant).await?;

        assert_eq!(digest.state, DeliveryState::Sent);
        let [email] = mailed.as_slice() else {
            anyhow::bail!("expected one digest")
        };
        assert!(email.text.contains("by Nils"), "{}", email.text);
        assert!(!email.text.contains("by Olga"), "{}", email.text);
        Ok(())
    })
    .await
}

/// A reader in Acme, and the template of an addition there.
fn acme_reader_of_additions() -> Result<(Event, Directory, Uuid)> {
    let (template, mut directory) = fan_out(1)?;
    let tenant = template.tenant_id.context("missing tenant")?;
    let person = template.recipients[0];
    add_member(&mut directory, ACCOUNT, tenant, person, "Europe/Berlin");
    directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
    directory
        .digest_scopes
        .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
    Ok((template, directory, tenant))
}

/// An addition by `name`, this many minutes after the floor.
fn addition_by(
    directory: &mut Directory,
    template: &Event,
    name: &str,
    minutes: i64,
) -> Result<Event> {
    let tenant = template.tenant_id.context("missing tenant")?;
    let at = FLOOR.parse::<DateTime<Utc>>()? + TimeDelta::minutes(minutes);
    let mut event = inbox_event(template, at);
    let actor = Uuid::now_v7();
    let author = Actor::builder()
        .kind(ActorKind::Person)
        .person_id(actor)
        .channel(ActorChannel::Web);
    event.actor = Some(author.build());
    let names = BTreeMap::from([(tenant, named("Acme")), (actor, named(name))]);
    let facts = CurrentNotification::Ready(NotificationFacts::builder().names(names).build());
    directory.current_digest.insert((ACCOUNT, event.id), facts);
    Ok(event)
}

/// Fills the inbox from the events, then composes and settles the organization's daily digest.
async fn send_digest(
    db: &TestDatabase,
    directory: Directory,
    events: &[Event],
    tenant: Uuid,
) -> Result<(DeliveryIntent, Vec<RenderedEmail>)> {
    let at = FLOOR.parse::<DateTime<Utc>>()?;
    let clock = Arc::new(TestClock::new(at + TimeDelta::minutes(40)));
    seed_directory(db, None, &directory).await?;
    seed_daily_digest(db, &TestClock::new(at)).await?;
    // An email sent at once would keep its update out of the digest, so none is queued.
    let bus = Arc::new(InProcessLiveBus::new(100));
    let inbox = consumer(core_types(), directory.clone(), bus, 0)?;
    queue_through(db, &inbox, events).await?;
    clock.set(FIRST.parse::<DateTime<Utc>>()?);
    run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, 1)).await?;
    let notifier = Arc::new(CapturingNotifier::default());
    let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
    let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
    let digest = namespace_digest(db, tenant).await;
    jobs.stop().await;
    Ok((digest?, notifier.emails()))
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
    clock.set(FIRST.parse::<DateTime<Utc>>()?);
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

        assert!(text.contains("1 new result"), "{text}");
        assert!(text.contains("See it"), "{text}");
        assert!(text.contains("Ship it"), "{text}");
        assert!(text.contains("Nothing is waiting on you."), "{text}");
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
    event.occurred_at = FLOOR.parse::<DateTime<Utc>>()?;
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

#[tokio::test]
async fn digest_links_org_removed_request_transfer_space() -> Result<()> {
    with_database(async |db| {
        let (tenant, space, recipient, departed) = (
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
        );
        let mut directory = Directory {
            accounts: HashMap::from([(recipient, ACCOUNT)]),
            space_paths: HashMap::from([(space, "acme/spaces/annual-plans".into())]),
            ..Directory::default()
        };
        add_member(&mut directory, ACCOUNT, tenant, recipient, "Europe/Berlin");
        directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
        directory
            .digest_scopes
            .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
        let event = org_removed_request_event((tenant, space), (recipient, departed))?;
        let names = BTreeMap::from([
            (tenant, named("Acme")),
            (space, named("Annual plans")),
            (departed, named("Pat")),
        ]);
        let facts = CurrentNotification::Ready(NotificationFacts::builder().names(names).build());
        directory
            .current_digest
            .insert((ACCOUNT, event.id), facts.clone());
        directory.current.insert((ACCOUNT, event.id), facts);

        let (digest, mailed) = send_digest(db, directory, &[event], tenant).await?;
        assert_eq!(digest.state, DeliveryState::Sent);
        let [email] = mailed.as_slice() else {
            anyhow::bail!("expected one digest")
        };
        assert!(
            email.html.contains("acme/spaces/annual-plans"),
            "org-removed request transfer must link its space: {}",
            email.html
        );
        Ok(())
    })
    .await
}

fn org_removed_request_event(
    (tenant, space): (Uuid, Uuid),
    (recipient, departed): (Uuid, Uuid),
) -> Result<Event> {
    let mut event = moment(
        "member.removed",
        "RemovePerson",
        serde_json::from_value(json!({
            "cause": "person_removed",
            "passed_requests": [{ "to": recipient, "count": 1 }],
        }))?,
    )?;
    event.occurred_at = FLOOR.parse::<DateTime<Utc>>()?;
    event.tenant_id = Some(tenant);
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Person)
            .person_id(recipient)
            .channel(ActorChannel::Web)
            .build(),
    );
    event.recipients = vec![recipient];
    event.refs = Refs::builder()
        .space_id(Some(space))
        .record(Some(
            RecordRef::builder().kind("person").id(departed).build(),
        ))
        .build();
    Ok(event)
}

async fn send_custom_digest(
    frequency: DigestFrequency,
    sections: Arc<dyn DigestSections>,
) -> Result<RenderedEmail> {
    let mut out = None;
    with_database(async |db| {
        let clock = Arc::new(TestClock::new(FLOOR.parse::<DateTime<Utc>>()?));
        let (event, mut directory) = fan_out(1)?;
        let tenant = event.tenant_id.context("tenant")?;
        add_member(
            &mut directory,
            ACCOUNT,
            tenant,
            event.recipients[0],
            "Europe/Berlin",
        );
        directory
            .digest_scopes
            .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
        directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
        seed_directory(db, Some(tenant), &directory).await?;
        let setting = DigestSetting {
            account_id: ACCOUNT,
            frequency,
            hour: 8,
            quiet_days: QuietDays::Skip,
            zone: TimeZone::get("Europe/Berlin")?,
        };
        set_digest_setting(
            &db.database,
            &setting,
            clock.as_ref(),
            &EmailSettings::default(),
        )
        .await?;
        let slot = match frequency {
            DigestFrequency::Daily => FIRST.parse::<DateTime<Utc>>()?,
            DigestFrequency::Weekly | DigestFrequency::Off => "2026-12-07T07:00:00Z".parse()?,
        };
        clock.set(slot);
        run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, 1)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let mut settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
        settings.sections = sections;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let delivery = delivery_when(db, ACCOUNT, |row| row.state != DeliveryState::Pending).await;
        jobs.stop().await;
        assert_eq!(delivery?.state, DeliveryState::Sent);
        out = notifier.emails().into_iter().next();
        Ok(())
    })
    .await?;
    out.context("missing custom digest")
}

struct FixedSections(DigestContributions);

impl DigestSections for FixedSections {
    fn sections<'a>(&'a self, _ask: &'a DigestAsk) -> BoxFuture<'a, Result<DigestContributions>> {
        let copy = self.0.clone();
        Box::pin(async move { Ok(copy) })
    }
}

fn waiting_request(title: &str, asker: &str, url: &str) -> Result<DigestRequest> {
    Ok(DigestRequest {
        text: RenderedText {
            subject: verbatim(title),
            preheader: None,
            lines: vec![verbatim(asker)],
            action: Some(Action {
                sentence: None,
                link: Some(Link {
                    label: verbatim("Open"),
                    url: url.parse()?,
                }),
            }),
        },
        blocking: true,
        waiting_since: FLOOR.parse()?,
        question: Some(verbatim(title)),
        subject_question: None,
        asker: Some(verbatim(asker)),
    })
}

#[tokio::test]
async fn digest_daily_shows_top_three_more_link_and_omits_zero_counts() -> Result<()> {
    let long_first = "Please review and approve the final accessibility checklist and rollout timeline for the onboarding guide before Friday afternoon ends";
    let requests = (1..=5)
        .map(|n| {
            let title = if n == 1 {
                long_first.to_owned()
            } else {
                format!("Question {n}?")
            };
            waiting_request(
                &title,
                &format!("Agent {n}"),
                &format!("https://lorebay.example.com/r/q{n}"),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let goals = vec![DigestSpace {
        name: "Growth".into(),
        goals: Vec::new(),
        goals_url: None,
        more_count: 0,
        off_track_count: 0,
        at_risk_count: 0,
        on_track_count: 0,
        total_goals: 0,
        done: 4,
        failed: 0,
        more: None,
        outside: None,
    }];
    let email = send_custom_digest(
        DigestFrequency::Daily,
        Arc::new(FixedSections(DigestContributions { requests, goals })),
    )
    .await?;
    let excerpt = email
        .subject
        .split_once("waiting on you: ")
        .context("subject excerpt")?
        .1;
    assert!(
        excerpt.chars().count() <= 81 && excerpt.ends_with('…'),
        "subject excerpt too long: {excerpt}"
    );
    assert!(email.text.contains("5 waiting on you"), "{}", email.text);
    assert!(email.text.contains("Answer now"), "{}", email.text);
    assert!(email.text.contains("Question 3?"), "{}", email.text);
    assert!(!email.text.contains("Question 4?"), "{}", email.text);
    assert!(
        email.text.contains("2 more in your Inbox"),
        "{}",
        email.text
    );
    assert!(email.text.contains("4 results to see"), "{}", email.text);
    assert!(!email.text.contains("task failed"), "{}", email.text);
    assert!(!email.text.contains("goal changed"), "{}", email.text);
    assert!(!email.html.contains("Blocking"), "{}", email.html);
    assert!(email.text.contains("Email settings"), "{}", email.text);
    assert!(email.text.contains("Unsubscribe"), "{}", email.text);
    Ok(())
}

fn weekly_goal(name: &str, health: &str, passed: i64, total: i64) -> Result<DigestGoal> {
    Ok(DigestGoal {
        name: verbatim(name),
        url: Some("https://lorebay.example.com/team/g/abc".parse()?),
        checks_passed: Some(passed),
        checks_total: Some(total),
        state: Some("active".into()),
        health: Some(health.into()),
        status_lead: Some(verbatim(match health {
            "off_track" => "Off track.",
            "at_risk" => "At risk.",
            _ => "On track.",
        })),
        status_danger: health == "off_track",
        note: Some(verbatim("Status note.")),
    })
}

async fn send_weekly_goals(goals: Vec<DigestGoal>) -> Result<RenderedEmail> {
    send_custom_digest(
        DigestFrequency::Weekly,
        Arc::new(FixedSections(DigestContributions {
            requests: Vec::new(),
            goals: vec![DigestSpace {
                name: "Product".into(),
                goals,
                goals_url: Some("https://lorebay.example.com/team/goals".parse()?),
                more_count: 0,
                off_track_count: 0,
                at_risk_count: 0,
                on_track_count: 0,
                total_goals: 0,
                done: 0,
                failed: 0,
                more: None,
                outside: None,
            }],
        })),
    )
    .await
}

#[tokio::test]
async fn digest_weekly_orders_off_track_first_with_goal_bars() -> Result<()> {
    let email = send_weekly_goals(vec![
        weekly_goal("G-1 Healthy goal", "on_track", 3, 3)?,
        weekly_goal("G-2 Slipped goal", "off_track", 1, 4)?,
    ])
    .await?;
    assert!(email.text.contains("Acme"), "{}", email.text);
    assert!(email.text.contains("1 goal off track"), "{}", email.text);
    assert!(email.text.contains("See what's wrong"), "{}", email.text);
    let slipped = email.text.find("G-2 Slipped goal").context("slipped")?;
    let healthy = email.text.find("G-1 Healthy goal").context("healthy")?;
    assert!(slipped < healthy);
    assert!(email.html.contains("1 of 4"), "{}", email.html);
    assert!(email.html.contains("width: 25%"), "{}", email.html);
    Ok(())
}

#[tokio::test]
async fn digest_weekly_distinguishes_on_track_at_risk_and_changed() -> Result<()> {
    let all_on = send_weekly_goals(vec![weekly_goal("Healthy goal", "on_track", 3, 3)?]).await?;
    assert!(all_on.text.contains("1 goal on track"), "{}", all_on.text);
    assert!(all_on.text.contains("Your goals,"), "{}", all_on.text);
    assert!(!all_on.text.contains("Changed goals"), "{}", all_on.text);
    assert!(
        all_on.subject.contains("1 goal on track"),
        "{}",
        all_on.subject
    );
    assert!(all_on.text.contains("See your goals"), "{}", all_on.text);
    assert!(
        !all_on.text.contains("You're receiving this email"),
        "{}",
        all_on.text
    );

    let at_risk = send_weekly_goals(vec![weekly_goal("Risky goal", "at_risk", 1, 2)?]).await?;
    assert!(at_risk.text.contains("1 goal at risk"), "{}", at_risk.text);
    assert!(
        at_risk.subject.contains("1 goal at risk"),
        "{}",
        at_risk.subject
    );
    assert!(!at_risk.text.contains("on track"), "{}", at_risk.text);
    assert!(
        !at_risk.text.contains("no goals off track"),
        "{}",
        at_risk.text
    );
    Ok(())
}

#[tokio::test]
async fn digest_weekly_without_goals_uses_waiting_or_news_hero() -> Result<()> {
    let email = send_custom_digest(
        DigestFrequency::Weekly,
        Arc::new(FixedSections(DigestContributions {
            requests: vec![waiting_request(
                "Approve release?",
                "Harbor",
                "https://lorebay.example.com/r/rel",
            )?],
            goals: Vec::new(),
        })),
    )
    .await?;
    assert!(email.text.contains("1 waiting on you"), "{}", email.text);
    assert!(!email.text.contains("goal on track"), "{}", email.text);
    assert!(!email.text.contains("goal at risk"), "{}", email.text);
    Ok(())
}

#[tokio::test]
async fn digest_strips_non_local_goal_and_request_links() -> Result<()> {
    let email = send_custom_digest(
        DigestFrequency::Weekly,
        Arc::new(FixedSections(DigestContributions {
            requests: vec![waiting_request(
                "External ask?",
                "Harbor",
                "https://evil.example/phish",
            )?],
            goals: vec![DigestSpace {
                name: "Product".into(),
                goals: vec![DigestGoal {
                    name: verbatim("G-1 Off track"),
                    url: Some("https://evil.example/goal".parse()?),
                    checks_passed: Some(0),
                    checks_total: Some(2),
                    state: Some("active".into()),
                    health: Some("off_track".into()),
                    status_lead: Some(verbatim("Off track.")),
                    status_danger: true,
                    note: Some(verbatim("Blocked.")),
                }],
                goals_url: Some("https://evil.example/goals".parse()?),
                more_count: 0,
                off_track_count: 0,
                at_risk_count: 0,
                on_track_count: 0,
                total_goals: 0,
                done: 0,
                failed: 0,
                more: None,
                outside: None,
            }],
        })),
    )
    .await?;
    assert!(!email.html.contains("evil.example"), "{}", email.html);
    assert!(!email.text.contains("evil.example"), "{}", email.text);
    assert!(
        email
            .text
            .contains("See what's wrong: https://lorebay.example.com/team/inbox"),
        "{}",
        email.text
    );
    Ok(())
}

#[tokio::test]
async fn digest_clear_goal_section_puts_note_last_and_keeps_checks() -> Result<()> {
    let email = send_custom_digest(
        DigestFrequency::Daily,
        Arc::new(FixedSections(DigestContributions {
            requests: Vec::new(),
            goals: vec![DigestSpace {
                name: "Ops".into(),
                goals: vec![weekly_goal("Deploy check", "off_track", 1, 4)?],
                goals_url: Some("https://lorebay.example.com/team/goals".parse()?),
                more_count: 0,
                off_track_count: 1,
                at_risk_count: 0,
                on_track_count: 0,
                total_goals: 1,
                done: 0,
                failed: 0,
                more: None,
                outside: None,
            }],
        })),
    )
    .await?;
    let goal_pos = email.text.find("Deploy check").context("goal in text")?;
    let note_pos = email
        .text
        .find("Nothing is waiting on you.")
        .context("note in text")?;
    assert!(goal_pos < note_pos, "{}", email.text);
    assert!(email.text.contains("1 of 4"), "{}", email.text);
    let html_goal = email.html.find("Deploy check").context("goal in html")?;
    let html_note = email
        .html
        .find("Nothing is waiting on you.")
        .context("note in html")?;
    assert!(html_goal < html_note, "{}", email.html);
    assert!(email.html.contains("width: 25%"), "{}", email.html);
    Ok(())
}

#[tokio::test]
async fn digest_weekly_caps_waiting_unheads_outside_and_styles_zero_check_goal() -> Result<()> {
    let requests = (1..=4)
        .map(|i| {
            waiting_request(
                &format!("Weekly ask {i}?"),
                "Harbor",
                &format!("https://lorebay.example.com/r/w{i}"),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let email = send_custom_digest(
        DigestFrequency::Weekly,
        Arc::new(FixedSections(DigestContributions {
            requests,
            goals: vec![DigestSpace {
                name: "Ops".into(),
                goals: vec![
                    weekly_goal("With checks", "off_track", 1, 2)?,
                    weekly_goal("No checks", "on_track", 0, 0)?,
                ],
                goals_url: Some("https://lorebay.example.com/team/goals".parse()?),
                more_count: 1,
                off_track_count: 1,
                at_risk_count: 0,
                on_track_count: 1,
                total_goals: 2,
                done: 2,
                failed: 0,
                more: Some(digest_section("1 more goal in Ops")?),
                outside: Some(digest_section("Ops: 2 tasks done")?),
            }],
        })),
    )
    .await?;
    assert!(email.text.contains("Weekly ask 3?"), "{}", email.text);
    assert!(!email.text.contains("Weekly ask 4?"), "{}", email.text);
    assert!(
        email.text.contains("1 more in your Inbox"),
        "{}",
        email.text
    );
    assert!(
        !email.text.contains("more waiting on you"),
        "{}",
        email.text
    );
    let more_pos = email.text.find("1 more goal in Ops").context("more goal")?;
    let wait_pos = email.text.find("Waiting on you").context("waiting")?;
    assert!(more_pos < wait_pos, "{}", email.text);
    assert!(!email.html.contains(">Ops</h2>"), "{}", email.html);
    assert!(email.text.contains("Ops: 2 tasks done"), "{}", email.text);
    assert!(!email.text.contains("2 results to see"), "{}", email.text);
    let zero_pos = email.html.find("No checks").context("zero goal")?;
    let head = &email.html[zero_pos.saturating_sub(600)..zero_pos];
    assert!(head.contains("700 18px/24px"), "{head}");
    assert!(!email.text.contains("other update"), "{}", email.text);
    assert!(email.html.contains("#b82c41"), "{}", email.html);
    assert!(email.html.contains("Off track."), "{}", email.html);
    Ok(())
}

#[tokio::test]
async fn digest_weekly_same_day_window_names_one_day() -> Result<()> {
    let email = send_same_day_weekly().await?;
    assert!(
        email.text.contains("Your goals, December 7"),
        "{}",
        email.text
    );
    assert!(
        !email.text.contains("December 7 to December 6"),
        "{}",
        email.text
    );
    Ok(())
}

async fn restarted_directory(tenant: Uuid, recipient: Uuid) -> Result<Directory> {
    let mut directory = Directory::default();
    add_member(&mut directory, ACCOUNT, tenant, recipient, "Europe/Berlin");
    directory
        .digest_scopes
        .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
    directory
        .stops
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(
            ACCOUNT,
            AccountStop::Restarted {
                at: "2026-12-07T06:00:00Z".parse()?,
            },
        );
    directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
    Ok(directory)
}

async fn send_same_day_weekly() -> Result<RenderedEmail> {
    let mut out = None;
    with_database(async |db| {
        let clock = Arc::new(TestClock::new(
            "2026-12-07T05:00:00Z".parse::<DateTime<Utc>>()?,
        ));
        let (event, _) = fan_out(1)?;
        let tenant = event.tenant_id.context("tenant")?;
        let directory = restarted_directory(tenant, event.recipients[0]).await?;
        seed_directory(db, Some(tenant), &directory).await?;
        let setting = DigestSetting {
            account_id: ACCOUNT,
            frequency: DigestFrequency::Weekly,
            hour: 8,
            quiet_days: QuietDays::Skip,
            zone: TimeZone::get("Europe/Berlin")?,
        };
        set_digest_setting(
            &db.database,
            &setting,
            clock.as_ref(),
            &EmailSettings::default(),
        )
        .await?;
        clock.set("2026-12-07T07:00:00Z".parse::<DateTime<Utc>>()?);
        run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, 1)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let mut settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
        let goal = weekly_goal("Launch Crew", "on_track", 3, 6)?;
        settings.sections = Arc::new(FixedSections(DigestContributions {
            requests: Vec::new(),
            goals: vec![
                DigestSpace::builder()
                    .name("Product")
                    .goals(vec![goal])
                    .goals_url(Some("https://lorebay.example.com/team/goals".parse()?))
                    .on_track_count(1usize)
                    .total_goals(1usize)
                    .build(),
            ],
        }));
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let delivery = delivery_when(db, ACCOUNT, |row| row.state != DeliveryState::Pending).await;
        jobs.stop().await;
        assert_eq!(delivery?.state, DeliveryState::Sent);
        out = notifier.emails().into_iter().next();
        Ok(())
    })
    .await?;
    out.context("same-day weekly digest")
}
