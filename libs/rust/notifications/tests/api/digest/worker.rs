use std::collections::{BTreeMap, HashMap};
use std::mem::take;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::{env, fs};

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Event, LogHandler, Position, ProposalFacts, RecordRef,
    inbox_records, read_events,
};
use lorebay_jobs::{JobRunner, RunningJobs};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    AccountStop, Action, Channel, CurrentNotification, DEFAULT_DIGEST_TIMER, DIGEST_TYPE_KEY,
    Delivery, DeliveryIntent, DeliveryState, DigestAsk, DigestContributions, DigestFrequency,
    DigestRequest, DigestSections, DigestSetting, DigestSpace, EmailClass, EmailRule,
    EmailSettings, Fields, Link, NotificationClass, NotificationFacts, NotificationType,
    NotifierCapabilities, QuietDays, RelayCopy, RelayCopyJob, RenderContext, RenderedEmail,
    RenderedText, TypeHandler, TypeRegistry, core_types, list_inbox, set_digest_setting,
};
use uuid::Uuid;

use super::{add_member, run_digest, seed_schedule, update_zone};
use crate::delivery::{TEST_ADDRESS, always, delivery_when, queue_mail};
use crate::helpers::{
    CapturingNotifier, InboxHarness, TestClock, TestDatabase, named, released, run_worker,
    seed_directory, until, with_database, without_bdi, worker_settings,
};
use crate::inbox::inbox_query;
use crate::new_work::finished_task;
use crate::pipeline::{
    Directory, account_event, commit_part, consumer, fan_out, set_unavailable_kept_reader,
};
use crate::relay::relay_facts;
use crate::types::comment_moment;
use crate::unsubscribe::keys;

const ACCOUNT: Uuid = Uuid::from_u128(1);
const FLOOR: &str = "2026-12-04T06:00:00Z";
const FIRST: &str = "2026-12-04T07:00:00Z";
const SECOND: &str = "2026-12-05T06:00:00Z";
const GOAL_TARGET: &str = "https://lorebay.example.com/team/goals/g1";
const INBOX_TARGET: &str = "https://lorebay.example.com/team/inbox/n1";
const OTHER_ORIGIN: &str = "https://outside.example.test/team/goals/g2";
const OTHER_PREFIX: &str = "https://lorebay.example.com/team-elsewhere/goals/g3";
const QUIET_TENANT: Uuid = Uuid::from_u128(1000);
const REQUEST_TARGET: &str = "https://lorebay.example.com/team/requests/r1";

#[tokio::test]
async fn digest_counts_work_outside_goals_as_news() -> Result<()> {
    with_database(async |db| {
        let clock = Arc::new(TestClock::new(FLOOR.parse()?));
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
        clock.set(FIRST.parse()?);
        run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, 1)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let mut settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
        settings.sections = Arc::new(OutsideSections);
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let delivery = delivery_when(db, ACCOUNT, |row| row.state != DeliveryState::Pending).await;
        jobs.stop().await;
        let delivery = delivery?;
        assert_eq!(delivery.state, DeliveryState::Sent, "{delivery:?}");
        let emails = notifier.emails();
        let email = emails.first().context("outside-only digest")?;
        assert!(email.subject.contains("1 update"), "{}", email.subject);
        assert!(email.text.contains("Ops: 4 tasks done, 1 failed"));
        assert!(email.html.contains("Ops: 4 tasks done, 1 failed"));
        let preview = email.html.split("</div>").next().unwrap_or_default();
        assert!(preview.contains("Ops: 4 tasks done, 1 failed"), "{preview}");
        if let Ok(path) = env::var("LOREBAY_DIGEST_EVIDENCE") {
            fs::write(path, &email.html)?;
        }
        Ok(())
    })
    .await
}

struct OutsideSections;

impl DigestSections for OutsideSections {
    fn sections<'a>(&'a self, _ask: &'a DigestAsk) -> BoxFuture<'a, Result<DigestContributions>> {
        Box::pin(async {
            Ok(DigestContributions {
                requests: Vec::new(),
                goals: vec![DigestSpace {
                    name: "Ops".into(),
                    goals: Vec::new(),
                    more: None,
                    outside: Some(RenderedText {
                        subject: "Ops: 4 tasks done, 1 failed".into(),
                        preheader: None,
                        lines: Vec::new(),
                        action: Some(fixture_action(GOAL_TARGET)?),
                    }),
                }],
            })
        })
    }
}

#[tokio::test]
async fn digest_retries_frozen_window_and_counts_scoped_unread_updates() -> Result<()> {
    with_database(async |db| {
        let start = "2026-12-04T05:00:00Z".parse()?;
        let first = FIRST.parse::<DateTime<Utc>>()?;
        let second = SECOND.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let mut directory = digest_inbox(db, &clock).await?;
        seed_schedule(
            db,
            &clock,
            ACCOUNT,
            (8, "Europe/Berlin"),
            DEFAULT_DIGEST_TIMER,
        )
        .await?;
        let mail = DigestMail::rate_limited();

        issue(db, &mut directory, &clock, (first, "Europe/Berlin"), 1).await?;
        let first_attempt = mail
            .tick(
                db,
                &directory,
                &clock,
                ("2026-12-04", DeliveryState::Pending),
            )
            .await?;
        seed_schedule(
            db,
            &clock,
            ACCOUNT,
            (8, "Europe/Athens"),
            DEFAULT_DIGEST_TIMER,
        )
        .await?;

        issue(db, &mut directory, &clock, (second, "Europe/Athens"), 2).await?;
        mail.retry_unreadable_kept_names(db, &directory, &clock, "2026-12-05")
            .await?;
        let second_attempt = mail
            .tick(
                db,
                &directory,
                &clock,
                ("2026-12-05", DeliveryState::Pending),
            )
            .await?;
        clock.set(first_attempt.next_attempt_at);
        mail.tick(db, &directory, &clock, ("2026-12-04", DeliveryState::Sent))
            .await?;
        clock.set(second_attempt.next_attempt_at);
        mail.tick(db, &directory, &clock, ("2026-12-05", DeliveryState::Sent))
            .await?;

        let asks = mail.asks();
        assert_windows(&asks, first, second)?;
        assert_messages(&mail.notifier.emails(), asks[0].tenant_id)?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn digest_excludes_account_updates_from_every_namespace() -> Result<()> {
    with_database(async |db| {
        let at = FLOOR.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(at));
        let types = types_with_inbox_target()?;
        let (directory, tenant) = scoped_digest_inbox(db, &clock, at, types.clone()).await?;
        let timer = DEFAULT_DIGEST_TIMER;
        seed_schedule(db, &clock, ACCOUNT, (8, "Europe/Berlin"), timer).await?;
        clock.set(FIRST.parse()?);
        run_digest(db, &directory, &clock, timer, (ACCOUNT, 2)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
        let jobs = run_worker(db, TypeRegistry::new(types)?, settings).await?;
        let outcome = async {
            let active = namespace_digest(db, tenant).await?;
            let quiet = namespace_digest(db, QUIET_TENANT).await?;
            Ok::<_, anyhow::Error>((active, quiet))
        }
        .await;
        jobs.stop().await;
        let (active, quiet) = outcome?;
        assert_eq!(active.state, DeliveryState::Sent);
        assert_eq!(
            (quiet.state, quiet.reason.as_deref()),
            (DeliveryState::Skipped, Some("quiet_day"))
        );
        let emails = notifier.emails();
        let digests: Vec<_> = emails
            .iter()
            .filter(|email| email.class == EmailClass::Activity)
            .collect();
        assert_eq!(digests.len(), 1);
        assert_eq!(digests[0].subject, "Acme: 4 updates · Dec 4");
        assert_space_links(digests[0], tenant);
        for part in [&digests[0].text, &digests[0].html] {
            let part = without_bdi(part);
            assert!(part.contains("You were added to Acme"));
            assert!(part.contains("new in Acme · Dec 4"));
            assert!(!part.contains("Your Lorebay password changed"));
        }
        Ok(())
    })
    .await
}

fn assert_space_links(email: &RenderedEmail, tenant: Uuid) {
    let annual = Uuid::from_u128(24);
    let closed = Uuid::from_u128(25);
    let private = Uuid::from_u128(26);
    let link = format!("href=\"https://lorebay.example.com/team/{tenant}/");
    assert!(
        email.html.contains(&format!("{link}{annual}\"")),
        "a space update links the space"
    );
    assert!(
        !email.html.contains(&format!("{link}{closed}\"")),
        "a removal links no space"
    );
    assert!(
        !email.html.contains(&format!("{link}{private}\"")),
        "a space the reader can't see gets no link"
    );
    assert!(email.text.contains("You were removed from Closed books"));
    assert!(email.text.contains("a space you were in"));
    let all = format!("https://lorebay.example.com/team/inbox?namespace={tenant}&view=all");
    assert!(email.text.contains(&format!("Open your Inbox: {all}")));
}

#[tokio::test]
async fn digest_names_every_space_reader_was_added_to_in_one_line() -> Result<()> {
    let text = digest_of_additions([(24, "Ops", DANA), (25, "Design", DANA)]).await?;

    assert!(
        text.contains("You were added to Design and Ops by Dana"),
        "{text}"
    );
    assert_eq!(text.matches("You were added to").count(), 1, "{text}");
    Ok(())
}

#[tokio::test]
async fn digest_names_no_one_person_for_a_space_two_people_added_the_reader_to() -> Result<()> {
    let text = digest_of_additions([(25, "Design", DANA), (25, "Design", ELI)]).await?;

    assert!(text.contains("You were added to Design"), "{text}");
    assert!(!text.contains("Design by"), "{text}");
    Ok(())
}

const DANA: (u128, &str) = (99, "Dana");
const ELI: (u128, &str) = (98, "Eli");

/// The digest of one reader added twice, each by the space and the person given.
async fn digest_of_additions(added: [(u128, &str, (u128, &str)); 2]) -> Result<String> {
    let mut text = String::new();
    with_database(async |db| {
        let at = FLOOR.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(at));
        let (directory, additions) = additions_events(at, added)?;
        seed_directory(db, additions[0].tenant_id, &directory).await?;
        queue_mail(db, core_types(), &directory, &clock, &additions).await?;
        let timer = DEFAULT_DIGEST_TIMER;
        seed_schedule(db, &clock, ACCOUNT, (8, "Europe/Berlin"), timer).await?;
        clock.set(FIRST.parse()?);
        run_digest(db, &directory, &clock, timer, (ACCOUNT, 1)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let delivered = delivery_when(db, ACCOUNT, |row| {
            row.type_key == DIGEST_TYPE_KEY && row.state != DeliveryState::Pending
        })
        .await;
        jobs.stop().await;
        delivered?;
        let emails = notifier.emails();
        text.clone_from(&emails.first().context("no digest")?.text);
        Ok(())
    })
    .await?;
    Ok(text)
}

fn additions_events(
    at: DateTime<Utc>,
    added: [(u128, &str, (u128, &str)); 2],
) -> Result<(Directory, [Event; 2])> {
    let (template, mut directory) = fan_out(1)?;
    let tenant = template.tenant_id.context("missing tenant")?;
    let person = template.recipients[0];
    add_member(&mut directory, ACCOUNT, tenant, person, "Europe/Berlin");
    directory
        .digest_scopes
        .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
    directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
    let mut later = 0;
    let additions = added.map(|(id, name, (actor, by))| {
        let (space, actor) = (Uuid::from_u128(id), Uuid::from_u128(actor));
        let mut event = inbox_event(&template, at + TimeDelta::seconds(later));
        later += 1;
        event.kind = "member.added".into();
        event.actor = Some(
            Actor::builder()
                .kind(ActorKind::Person)
                .person_id(actor)
                .channel(ActorChannel::WebApi)
                .build(),
        );
        event.refs.space_id = Some(space);
        event.refs.record = Some(RecordRef::builder().id(person).kind("person").build());
        let facts = NotificationFacts {
            names: BTreeMap::from([(space, named(name)), (actor, named(by))]),
            ..NotificationFacts::default()
        };
        directory
            .current_digest
            .insert((ACCOUNT, event.id), CurrentNotification::Ready(facts));
        event
    });
    Ok((directory, additions))
}

async fn scoped_digest_inbox(
    db: &TestDatabase,
    clock: &Arc<TestClock>,
    at: DateTime<Utc>,
    types: Vec<NotificationType>,
) -> Result<(Directory, Uuid)> {
    let (template, mut directory) = fan_out(1)?;
    let tenant = template.tenant_id.context("missing tenant")?;
    for (tenant, person, name) in [
        (tenant, template.recipients[0], "Acme"),
        (QUIET_TENANT, Uuid::from_u128(23), "Quiet org"),
    ] {
        add_member(&mut directory, ACCOUNT, tenant, person, "Europe/Berlin");
        directory
            .digest_scopes
            .insert((ACCOUNT, tenant), current_org(tenant, name));
    }
    directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
    let changed = inbox_event(&template, at);
    directory
        .current_digest
        .insert((ACCOUNT, changed.id), current_org(tenant, "Acme"));
    let moments = space_moments(&mut directory, &changed, tenant);
    let security = inbox_event(&account_event(1)?, at);
    let security_id = security.id;
    let facts = CurrentNotification::Ready(NotificationFacts::default());
    directory
        .current
        .insert((ACCOUNT, security_id), facts.clone());
    directory
        .current_digest
        .insert((ACCOUNT, security_id), facts);
    seed_directory(db, Some(tenant), &directory).await?;
    let events: Vec<_> = [changed, security].into_iter().chain(moments).collect();
    queue_mail(db, types, &directory, clock, &events).await?;
    let inbox = list_inbox(
        db.database.connection(),
        &inbox_query(ACCOUNT, QUIET_TENANT, 10),
    )
    .await?;
    assert!(
        inbox
            .iter()
            .any(|row| row.event_id == security_id && !row.read),
        "The usual Inbox includes the unread account notice"
    );
    Ok((directory, tenant))
}

/// A space the reader joined, one they were removed from and one they can no longer see.
fn space_moments(directory: &mut Directory, template: &Event, tenant: Uuid) -> Vec<Event> {
    let person = template.recipients[0];
    let spaces = [
        (24, "member.added", Some("Annual plans")),
        (25, "member.removed", Some("Closed books")),
        (26, "member.added", None),
    ];
    let moment = |(id, kind, name): (u128, &str, Option<&str>)| {
        let space = Uuid::from_u128(id);
        let mut event = inbox_event(template, template.occurred_at);
        event.kind = kind.into();
        event.refs.space_id = Some(space);
        event.refs.record = Some(RecordRef::builder().id(person).kind("person").build());
        directory
            .space_paths
            .insert(space, format!("{tenant}/{space}"));
        let mut names = BTreeMap::from([(tenant, named("Acme"))]);
        names.extend(name.map(|name| (space, named(name))));
        let facts = NotificationFacts {
            names,
            ..NotificationFacts::default()
        };
        directory
            .current_digest
            .insert((ACCOUNT, event.id), CurrentNotification::Ready(facts));
        event
    };
    spaces.map(moment).into()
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

async fn digest_inbox(db: &TestDatabase, clock: &Arc<TestClock>) -> Result<Directory> {
    let (template, mut directory) = fan_out(1)?;
    let tenant = template.tenant_id.context("missing tenant")?;
    let person = template.recipients[0];
    add_member(&mut directory, ACCOUNT, tenant, person, "Europe/Berlin");
    directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
    directory
        .digest_scopes
        .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
    let floor = FLOOR.parse::<DateTime<Utc>>()?;
    let second = SECOND.parse::<DateTime<Utc>>()?;
    let mut events = Vec::new();
    for (offset, org) in (0..7).map(|offset| (offset, "Included org")) {
        let event = inbox_event(&template, floor + TimeDelta::seconds(offset));
        directory
            .current_digest
            .insert((ACCOUNT, event.id), current_org(tenant, org));
        events.push(event);
    }
    for offset in 1..=101 {
        let event = inbox_event(&template, second - TimeDelta::seconds(offset));
        directory
            .current_digest
            .insert((ACCOUNT, event.id), CurrentNotification::Denied);
        events.push(event);
    }
    let boundary = inbox_event(&template, second);
    directory
        .current_digest
        .insert((ACCOUNT, boundary.id), current_org(tenant, "Next slot org"));
    events.push(boundary);
    seed_directory(db, Some(tenant), &directory).await?;
    queue_mail(db, types_with_inbox_target()?, &directory, clock, &events).await?;
    Ok(directory)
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

fn provider_wait(seconds: u64) -> Delivery {
    Delivery::Retry {
        wait: Some(Duration::from_secs(seconds)),
        status: Some(429),
    }
}

async fn issue(
    db: &TestDatabase,
    directory: &mut Directory,
    clock: &Arc<TestClock>,
    (at, zone): (DateTime<Utc>, &str),
    count: usize,
) -> Result<()> {
    update_zone(directory, ACCOUNT, zone);
    clock.set(at);
    run_digest(db, directory, clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, count)).await
}

struct DigestMail {
    notifier: Arc<CapturingNotifier>,
    sections: Arc<Sections>,
}

impl DigestMail {
    fn rate_limited() -> Self {
        Self {
            sections: Arc::new(Sections::default()),
            notifier: Arc::new(CapturingNotifier::answering([
                provider_wait(23 * 60 * 60 + 30 * 60),
                provider_wait(60 * 60),
            ])),
        }
    }

    fn asks(&self) -> Vec<DigestAsk> {
        take(
            &mut *self
                .sections
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    async fn tick(
        &self,
        db: &TestDatabase,
        directory: &Directory,
        clock: &Arc<TestClock>,
        (date, state): (&str, DeliveryState),
    ) -> Result<DeliveryIntent> {
        self.run_until(db, directory, clock, |row| {
            row.source_key.starts_with("digest:")
                && row.source_key.ends_with(date)
                && row.state == state
                && row.attempts > 0
                && (state != DeliveryState::Pending
                    || row.reason.as_deref() == Some("provider_retry"))
        })
        .await
    }

    async fn retry_unreadable_kept_names(
        &self,
        db: &TestDatabase,
        directory: &Directory,
        clock: &Arc<TestClock>,
        date: &str,
    ) -> Result<()> {
        set_unavailable_kept_reader(directory, Some(ACCOUNT));
        let retry = self
            .run_until(db, directory, clock, |row| {
                row.source_key.starts_with("digest:")
                    && row.source_key.ends_with(date)
                    && row.state == DeliveryState::Pending
                    && row.reason.as_deref() == Some("core_unavailable")
            })
            .await
            .context("a digest whose kept names are unreadable retries")?;
        assert_eq!(
            self.notifier.emails().len(),
            1,
            "A digest whose kept names are unreadable sends no email"
        );
        set_unavailable_kept_reader(directory, None);
        clock.set(retry.next_attempt_at);
        Ok(())
    }

    async fn run_until(
        &self,
        db: &TestDatabase,
        directory: &Directory,
        clock: &Arc<TestClock>,
        matches: impl Fn(&DeliveryIntent) -> bool,
    ) -> Result<DeliveryIntent> {
        let keys = keys()?;
        let mut settings = worker_settings(
            directory.clone(),
            clock.clone(),
            self.notifier.clone(),
            Some(keys),
        )?;
        settings.sections = self.sections.clone();
        let jobs = run_worker(db, TypeRegistry::new(types_with_inbox_target()?)?, settings).await?;
        let result = delivery_when(db, ACCOUNT, matches).await;
        jobs.stop().await;
        result
    }
}

fn assert_messages(mail: &[RenderedEmail], tenant: Uuid) -> Result<()> {
    assert_eq!(mail.len(), 4);
    for email in [&mail[1], &mail[3]] {
        let text = &email.text;
        let requests = text
            .find("A request waits")
            .context("requests lead the digest")?;
        let updates = text
            .find("New for you (7)")
            .context("Inbox follows requests")?;
        let goals = text
            .find("Annual plans\nA goal changed")
            .context("goals finish the digest under their space's name")?;
        let more = text
            .find("+2 more in Annual plans")
            .context("remaining goals")?;
        let outside = text
            .find("Annual plans: 4 tasks done, 1 failed")
            .context("outside work")?;
        assert!(requests < updates && updates < goals && goals < more && more < outside);
        if let Ok(path) = env::var("LOREBAY_DIGEST_GOALS_EVIDENCE") {
            fs::write(path, &email.html)?;
        }
        for part in [&email.text, &email.html] {
            assert!(part.contains("Waiting on you (7)"));
            assert!(part.contains("+2 more waiting on you"));
            assert!(!part.contains("Waiting request 6") && !part.contains("Waiting request 7"));
        }
        assert!(text.contains(&format!(
            "+2 more in your Inbox\nhttps://lorebay.example.com/team/inbox?namespace={tenant}&view=all"
        )));
        assert!(!text.contains("Next slot org"));
        assert!(
            email
                .subject
                .starts_with("Acme: 7 waiting on you, 11 updates · Dec ")
        );
        for part in [&email.text, &email.html] {
            assert!(part.contains("Sent daily at 8:00 AM "));
            assert!(part.contains(" time when something is new."));
            assert!(!part.contains("to answer them"), "the button says it all");
        }
        assert!(
            text.contains(&format!(
                "Answer what waits on you: https://lorebay.example.com/team/inbox?namespace={tenant}"
            )) && email.html.contains(&format!("/team/inbox?namespace={tenant}")),
            "the digest's one action opens Waiting on you in its namespace"
        );
        assert!(!text.contains("Open Home"));
        assert_row_links(email);
    }
    Ok(())
}

fn assert_row_links(email: &RenderedEmail) {
    let row = |title: &str, target: &str| (title.to_owned(), String::new(), target.to_owned(), 1);
    let waiting = |title: String, target: String| (title, " · 1 min".to_owned(), target, 1);
    let mut links = vec![
        waiting("A request waits".into(), REQUEST_TARGET.into()),
        (
            "You were added to Included org".into(),
            String::new(),
            INBOX_TARGET.into(),
            5,
        ),
        row("A goal changed", GOAL_TARGET),
    ];
    links.extend((2..=5).map(|id| waiting(format!("Waiting request {id}"), request_target(id))));
    let html = without_bdi(&email.html);
    let html = html.split_whitespace().collect::<Vec<_>>().join(" ");
    for (title, aside, target, count) in links {
        assert_eq!(
            email
                .text
                .matches(&format!("{title}{aside}\n{target}"))
                .count(),
            count,
            "Each rendered row is followed by its full destination in plain text"
        );
        assert_eq!(
            html.matches(&format!(
                "<a href=\"{target}\" style=\"color: #1f6f78; text-decoration: underline\" >{title}</a"
            ))
                .count(),
            count,
            "The HTML links the subject of each row to its destination"
        );
    }
    for (title, target) in [
        ("A goal from another origin", OTHER_ORIGIN),
        ("A goal outside the web prefix", OTHER_PREFIX),
    ] {
        for part in [&email.text, &email.html] {
            assert!(part.contains(title) && !part.contains(target));
        }
    }
}

fn request_target(id: u8) -> String {
    format!("https://lorebay.example.com/team/requests/r{id}")
}

fn types_with_inbox_target() -> Result<Vec<NotificationType>> {
    let mut types = core_types();
    let added = types
        .iter_mut()
        .find(|notice| notice.key == "tenancy.added_to_org")
        .context("the fixture needs the tenant Inbox declaration")?;
    added.handler = Arc::new(InboxLink(added.handler.clone()));
    Ok(types)
}

struct InboxLink(Arc<dyn TypeHandler>);

impl TypeHandler for InboxLink {
    fn fields(&self, event: &Event) -> Option<Fields> {
        self.0.fields(event)
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let mut rendered = self.0.render(fields, context)?;
        rendered.action = Some(fixture_action(INBOX_TARGET).ok()?);
        Some(rendered)
    }
}

fn fixture_action(target: &str) -> Result<Action> {
    Ok(Action {
        sentence: Some("Open the target.".into()),
        link: Some(Link {
            label: "Open".into(),
            url: target.parse()?,
        }),
    })
}

fn assert_windows(asks: &[DigestAsk], first: DateTime<Utc>, second: DateTime<Utc>) -> Result<()> {
    let floor = FLOOR.parse::<DateTime<Utc>>()?;
    assert_eq!(asks.len(), 4);
    assert_eq!(asks[0].window.end, first);
    for ask in [&asks[1], &asks[3]] {
        assert_eq!(ask.window, floor..second);
        assert_eq!(ask.updates.total, 7);
        assert_eq!(ask.updates.lines.len(), 5);
        assert!(
            ask.updates.lines.iter().all(|line| line
                .text
                .subject
                .english()
                .contains("Included org"))
        );
    }
    assert_eq!(asks[2].window, asks[0].window);
    Ok(())
}

#[derive(Default)]
struct Sections(Mutex<Vec<DigestAsk>>);

impl DigestSections for Sections {
    fn sections<'a>(&'a self, ask: &'a DigestAsk) -> BoxFuture<'a, Result<DigestContributions>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(ask.clone());
        Box::pin(async {
            let section = |subject: &str, target: &str| {
                Ok::<_, anyhow::Error>(RenderedText {
                    subject: subject.into(),
                    preheader: None,
                    lines: Vec::new(),
                    action: Some(fixture_action(target)?),
                })
            };
            let request = |subject: &str, target: &str| {
                Ok::<_, anyhow::Error>(DigestRequest {
                    text: section(subject, target)?,
                    blocking: false,
                    // Still ahead of every send here, so each wait reads the same.
                    waiting_since: "2027-01-01T00:00:00Z".parse()?,
                })
            };
            let mut requests = vec![request("A request waits", REQUEST_TARGET)?];
            for id in 2..=7 {
                requests.push(request(
                    &format!("Waiting request {id}"),
                    &request_target(id),
                )?);
            }
            let goals = DigestSpace {
                name: "Annual plans".into(),
                more: Some(section("+2 more in Annual plans", GOAL_TARGET)?),
                outside: Some(section(
                    "Annual plans: 4 tasks done, 1 failed",
                    GOAL_TARGET,
                )?),
                goals: vec![
                    section("A goal changed", GOAL_TARGET)?,
                    section("A goal from another origin", OTHER_ORIGIN)?,
                    section("A goal outside the web prefix", OTHER_PREFIX)?,
                ],
            };
            Ok(DigestContributions {
                requests,
                goals: vec![goals],
            })
        })
    }
}

#[tokio::test]
async fn digest_is_not_sent_when_its_only_news_was_mailed() -> Result<()> {
    with_database(async |db| {
        let (digest, mailed) = digest_after_mail(db, None, RelayCopy::Off).await?;

        assert_eq!(
            (digest.state, digest.reason.as_deref()),
            (DeliveryState::Skipped, Some("quiet_day"))
        );
        assert_eq!(mailed.len(), 1, "only the notice is mailed");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn digest_leaves_out_decision_already_sent_in_relay_copy() -> Result<()> {
    with_database(async |db| {
        let (digest, mailed) = digest_after_mail(db, None, RelayCopy::On).await?;
        assert_eq!(
            (digest.state, digest.reason.as_deref()),
            (DeliveryState::Skipped, Some("quiet_day"))
        );
        assert_eq!(mailed.len(), 1, "Only the relay copy is mailed");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn digest_is_sent_when_mailed_news_can_no_longer_be_read() -> Result<()> {
    with_database(async |db| {
        let denied = Some(CurrentNotification::Denied);
        let (digest, _) = digest_after_mail(db, denied, RelayCopy::Off).await?;

        assert_eq!(digest.state, DeliveryState::Sent);
        Ok(())
    })
    .await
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

#[tokio::test]
async fn digest_says_nothing_of_an_erased_proposal() -> Result<()> {
    with_database(async |db| {
        let at = FLOOR.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(at));
        let (template, mut directory) = fan_out(1)?;
        let tenant = template.tenant_id.context("missing tenant")?;
        let (person, space) = (template.recipients[0], Uuid::from_u128(30));
        let (proposal, decision) = (Uuid::from_u128(31), Uuid::from_u128(32));
        add_member(&mut directory, ACCOUNT, tenant, person, "Europe/Berlin");
        let org = current_org(tenant, "Acme");
        directory
            .digest_scopes
            .insert((ACCOUNT, tenant), org.clone());
        directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
        let mut erased = inbox_event(&template, at);
        erased.kind = "knowledge.declined".into();
        erased.refs.space_id = Some(space);
        erased.refs.record = Some(
            RecordRef::builder()
                .id(proposal)
                .kind("request")
                .key(Some("R-1".into()))
                .build(),
        );
        erased
            .metadata
            .insert("decision".into(), decision.to_string().into());
        // Core omits the erased decision's title even when the space and decline words remain.
        let facts = NotificationFacts::builder()
            .names(BTreeMap::from([(space, named("Team"))]))
            .proposal(Some(ProposalFacts::Declined {
                why: "Needs sources".into(),
            }))
            .build();
        let added = inbox_event(&template, at);
        directory
            .current_digest
            .insert((ACCOUNT, erased.id), CurrentNotification::Ready(facts));
        directory.current_digest.insert((ACCOUNT, added.id), org);
        seed_directory(db, Some(tenant), &directory).await?;
        queue_mail(db, core_types(), &directory, &clock, &[erased, added]).await?;
        seed_daily_digest(db, &clock).await?;
        clock.set(FIRST.parse()?);
        run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, 1)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let digest = namespace_digest(db, tenant).await;
        jobs.stop().await;
        assert_eq!(digest?.state, DeliveryState::Sent);
        assert_erased_proposal_digest(&notifier.emails())
    })
    .await
}

fn assert_erased_proposal_digest(emails: &[RenderedEmail]) -> Result<()> {
    let [email] = emails else {
        anyhow::bail!("expected one digest")
    };
    let news = email.text.split("New for you").nth(1).context("no news")?;
    let news = news.split("Open your Inbox").next().context("no lines")?;
    assert!(news.starts_with(" (1)"), "{news}");
    assert!(
        news.contains("A notice about a proposed change was erased · Team"),
        "{news}"
    );
    for leaked in ["R-1", "Needs sources", "/knowledge", "/requests"] {
        assert!(!news.contains(leaked), "digest leaked {leaked}: {news}");
    }
    Ok(())
}

/// Mails one update on its own, then composes a digest set to send on quiet days, whose read of
/// that update answers `later`, or what the mail's did.
async fn digest_after_mail(
    db: &TestDatabase,
    later: Option<CurrentNotification>,
    copy: RelayCopy,
) -> Result<(DeliveryIntent, Vec<RenderedEmail>)> {
    let at = FLOOR.parse::<DateTime<Utc>>()?;
    let clock = Arc::new(TestClock::new(at));
    let (mut event, mut directory) = fan_out(1)?;
    event.occurred_at = at;
    let tenant = event.tenant_id.context("missing tenant")?;
    let person = event.recipients[0];
    add_member(&mut directory, ACCOUNT, tenant, person, "Europe/Berlin");
    directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
    directory
        .digest_scopes
        .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
    let now = if copy != RelayCopy::Off {
        relay_facts("Juno", "Refund $500")?
    } else {
        current_org(tenant, "Acme")
    };
    directory.current.insert((ACCOUNT, event.id), now.clone());
    let later = later.unwrap_or(now);
    directory.current_digest.insert((ACCOUNT, event.id), later);
    let types = mailed_types(copy)?;
    seed_directory(db, Some(tenant), &directory).await?;
    seed_daily_digest(db, &clock).await?;
    queue_mail(db, types.clone(), &directory, &clock, &[event]).await?;
    let notifier = Arc::new(CapturingNotifier::default());
    let settings = worker_settings(
        directory.clone(),
        clock.clone(),
        notifier.clone(),
        Some(keys()?),
    )?;
    let jobs = run_worker(db, TypeRegistry::new(types)?, settings).await?;
    let relay_jobs = start_relay_copies(db, &directory, &clock).await?;

    let purpose = match copy {
        RelayCopy::Off => "notice",
        _ => "relay_copy",
    };
    let digest = async {
        delivery_when(db, ACCOUNT, |row| {
            row.purpose == purpose && row.state == DeliveryState::Sent
        })
        .await?;
        clock.set(FIRST.parse()?);
        run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, 1)).await?;
        namespace_digest(db, tenant).await
    }
    .await;
    relay_jobs.stop().await;
    jobs.stop().await;
    Ok((digest?, notifier.emails()))
}

fn mailed_types(copy: RelayCopy) -> Result<Vec<NotificationType>> {
    let mut types = core_types();
    let added = types
        .iter_mut()
        .find(|notice| notice.key == "tenancy.added_to_org")
        .context("missing the mailed type")?;
    added.class = NotificationClass::Transactional;
    added.email = match copy {
        RelayCopy::Off => always(),
        _ => EmailRule::Never,
    };
    added.relay_copy = copy;
    Ok(types)
}

async fn start_relay_copies(
    db: &TestDatabase,
    directory: &Directory,
    clock: &Arc<TestClock>,
) -> Result<RunningJobs> {
    let relay = RelayCopyJob::new(
        Arc::new(directory.clone()),
        clock.clone(),
        EmailSettings::default(),
        NotifierCapabilities {
            channels: vec![Channel::Email],
            classes: vec![EmailClass::Transactional],
        },
    );
    Ok(JobRunner::start(db.runner_settings(), vec![Arc::new(relay)]).await?)
}

#[tokio::test]
async fn digest_is_not_sent_while_account_is_stopped() -> Result<()> {
    with_database(async |db| {
        let (digest, mailed) = digest_under(db, AccountStop::Stopped).await?;

        assert_eq!(
            (digest.state, digest.reason.as_deref()),
            (DeliveryState::Skipped, Some("account_stopped"))
        );
        assert!(mailed.is_empty());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn digest_is_skipped_when_due_at_restart_instant() -> Result<()> {
    with_database(async |db| {
        let at = FIRST.parse()?;
        let (digest, _) = digest_under(db, AccountStop::Restarted { at }).await?;

        assert_eq!(
            (digest.state, digest.reason.as_deref()),
            (DeliveryState::Skipped, Some("account_stopped"))
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn digest_after_restart_covers_only_newer_updates() -> Result<()> {
    with_database(async |db| {
        let at = FLOOR.parse::<DateTime<Utc>>()? + TimeDelta::minutes(30);
        let (digest, mailed) = digest_under(db, AccountStop::Restarted { at }).await?;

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

/// Composes and settles a digest over one addition by Olga at the floor and one by Nils an hour
/// later, less twenty minutes, for an account with this stop.
async fn digest_under(
    db: &TestDatabase,
    stop: AccountStop,
) -> Result<(DeliveryIntent, Vec<RenderedEmail>)> {
    let at = FLOOR.parse::<DateTime<Utc>>()?;
    let clock = Arc::new(TestClock::new(at + TimeDelta::minutes(40)));
    let (template, mut directory) = fan_out(1)?;
    let tenant = template.tenant_id.context("missing tenant")?;
    let person = template.recipients[0];
    add_member(&mut directory, ACCOUNT, tenant, person, "Europe/Berlin");
    directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
    directory
        .digest_scopes
        .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
    let events = [("Olga", 10), ("Nils", 40)]
        .map(|(name, minutes)| addition_by(&mut directory, &template, name, minutes))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    directory
        .stops
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(ACCOUNT, stop);
    seed_directory(db, Some(tenant), &directory).await?;
    seed_daily_digest(db, &TestClock::new(at)).await?;
    queue_mail(db, core_types(), &directory, &clock, &events).await?;
    clock.set(FIRST.parse()?);
    run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, 1)).await?;
    let notifier = Arc::new(CapturingNotifier::default());
    let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
    let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
    let digest = namespace_digest(db, tenant).await;
    jobs.stop().await;
    Ok((digest?, notifier.emails()))
}

fn addition_by(
    directory: &mut Directory,
    template: &Event,
    name: &str,
    minutes: i64,
) -> Result<Event> {
    let tenant = template.tenant_id.context("missing tenant")?;
    let mut event = inbox_event(
        template,
        FLOOR.parse::<DateTime<Utc>>()? + TimeDelta::minutes(minutes),
    );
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

#[tokio::test]
async fn digest_names_other_persons_agent_with_its_person() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let event = finished_task_event(db, &harness).await?;
        let agent = event.actor.as_ref().and_then(|actor| actor.agent_id);
        let mut directory = acme_reader(&harness, event.id);
        allow_finished_task(db, &harness, &mut directory, &event).await?;
        let facts = NotificationFacts::builder()
            .names(BTreeMap::from([
                (harness.tenant, named("Acme")),
                (agent.context("finishing agent")?, named("Harbor")),
            ]))
            .agent_sponsor(Some((Uuid::now_v7(), "Dana".into())))
            .build();
        directory.current_digest.insert(
            (harness.account, event.id),
            CurrentNotification::Ready(facts),
        );

        let text = finished_task_digest(db, &harness, directory, event, QuietDays::Skip).await?;

        assert!(
            text.contains("Dana's Harbor delivered a result on Ship it"),
            "{text}"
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

#[tokio::test]
async fn digest_quotes_current_comment_words_up_to_three_hundred_characters() -> Result<()> {
    with_database(async |db| {
        let at = FLOOR.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(at));
        let (directory, tenant, types) = mention_digest_input(db, &clock, at).await?;
        seed_schedule(
            db,
            &clock,
            ACCOUNT,
            (8, "Europe/Berlin"),
            DEFAULT_DIGEST_TIMER,
        )
        .await?;
        clock.set(FIRST.parse()?);
        run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (ACCOUNT, 1)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let mut settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
        settings.released = released(&["comments"]);
        let jobs = run_worker(db, TypeRegistry::new(types)?, settings).await?;
        let result = namespace_digest(db, tenant).await;
        jobs.stop().await;
        assert_eq!(result?.state, DeliveryState::Sent);
        let emails = notifier.emails();
        let [email] = emails.as_slice() else {
            anyhow::bail!("Expected one digest")
        };
        assert!(email.text.contains(&"é".repeat(300)));
        assert!(!email.text.contains(&"é".repeat(301)));
        assert!(email.text.contains("K-2"));
        assert!(
            email
                .text
                .contains("A comment that mentioned you on K-3 was erased")
        );
        assert!(
            !email.text.contains("K-4"),
            "A deleted comment has no digest item"
        );
        assert!(
            email
                .html
                .contains("href=\"https://lorebay.example.com/team/annual/knowledge/notes\"")
        );
        assert!(!email.html.contains(&format!(">{}</a>", "é".repeat(300))));
        Ok(())
    })
    .await
}

async fn mention_digest_input(
    db: &TestDatabase,
    clock: &Arc<TestClock>,
    at: DateTime<Utc>,
) -> Result<(Directory, Uuid, Vec<NotificationType>)> {
    let (template, mut directory) = fan_out(1)?;
    let person = template.recipients[0];
    let mut events = Vec::new();
    for (key, erased, denied) in [
        ("K-2", false, false),
        ("K-3", true, false),
        ("K-4", false, true),
    ] {
        let mut event = comment_moment("entry", key, person)?;
        event.occurred_at = at;
        let space = event.refs.space_id.context("missing comment space")?;
        let actor = event
            .actor
            .as_ref()
            .context("missing comment author")?
            .person_id;
        let result = if denied {
            CurrentNotification::Denied
        } else {
            let comment = lorebay_notifications::CommentNoticeFacts {
                quote: (!erased).then(|| "é".repeat(301)),
                erased,
                removal: None,
                records: vec![],
                link: (!erased)
                    .then(|| "https://lorebay.example.com/team/annual/knowledge/notes".parse())
                    .transpose()?,
            };
            CurrentNotification::Ready(
                NotificationFacts::builder()
                    .names(BTreeMap::from([
                        (space, named("Annual plans")),
                        (actor, named("Sam")),
                    ]))
                    .comment(Some(Box::new(comment)))
                    .build(),
            )
        };
        directory.current_digest.insert((ACCOUNT, event.id), result);
        events.push(event);
    }
    let tenant = events[0].tenant_id.context("missing comment tenant")?;
    add_member(&mut directory, ACCOUNT, tenant, person, "Europe/Berlin");
    directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
    directory
        .digest_scopes
        .insert((ACCOUNT, tenant), current_org(tenant, "Acme"));
    seed_directory(db, Some(tenant), &directory).await?;
    let mut types = core_types();
    let mention = types
        .iter_mut()
        .find(|notice| notice.key == "comments.mentioned")
        .context("missing comment mention type")?;
    // The usual fixture projects types with no gated surfaces. The worker uses the unchanged catalog.
    mention.surface = None;
    queue_mail(db, types, &directory, clock, &events).await?;
    Ok((directory, tenant, core_types()))
}
