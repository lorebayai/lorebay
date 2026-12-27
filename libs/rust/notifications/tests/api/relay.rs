use std::collections::BTreeMap;
use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{Event, LogHandler};
use lorebay_jobs::{JobRunner, RunningJobs};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    AccountStop, Channel, CurrentNotification, DecisionFacts, DeliveryIntent, DeliveryState,
    EmailClass, EmailRule, EmailSettings, NotificationClass, NotificationConsumer,
    NotificationFacts, NotifierCapabilities, RELAY_COPY_TYPE_KEY, RelayCopy, RelayCopyJob,
    RenderedEmail, TypeRegistry, list_deliveries,
};
use url::Url;
use uuid::Uuid;

use super::delivery::{TEST_ADDRESS, declaration, delivery_when, email_consumer};
use super::helpers::{
    CapturingNotifier, TestClock, TestDatabase, append_positioned, named, run_worker,
    seed_tenant_people, until, with_database, worker_settings,
};
use super::pipeline::{Directory, commit_part, fan_out};
use super::retention::{sweep, sweep_ages};

pub(super) const ACCOUNT: Uuid = Uuid::from_u128(2);
pub(super) const MARKER: Uuid = Uuid::from_u128(1);
pub(super) const PROMPT: &str = "test.decision";
const QUESTION: &str = "test.question_answer";

#[tokio::test]
async fn relay_copy_waits_for_midnight_and_flushes_held_answers_on_prompt() -> Result<()> {
    with_database(async |db| {
        let at = "2026-03-08T03:00:00Z".parse::<DateTime<Utc>>()?;
        let relay = RelayScenario::new(at, "America/Havana")?;
        relay.decide(db, QUESTION, at, ACCOUNT).await?;
        relay.tick(db, at, ACCOUNT, 1).await?;

        let held = at + TimeDelta::minutes(1);
        relay.decide(db, QUESTION, held, ACCOUNT).await?;
        relay.mark_tick(db, held, 1).await?;
        assert_eq!(
            copies(db, ACCOUNT).await?.len(),
            1,
            "A second answer waits while today's copy is already owed"
        );

        let prompt = at + TimeDelta::minutes(3);
        relay.decide(db, PROMPT, prompt, ACCOUNT).await?;
        relay.tick(db, prompt, ACCOUNT, 2).await?;
        let rows = copies(db, ACCOUNT).await?;
        assert_window(&rows[1], relay.person(ACCOUNT), held, prompt)?;

        let next_held = at + TimeDelta::minutes(4);
        relay.decide(db, QUESTION, next_held, ACCOUNT).await?;
        relay
            .mark_tick(db, "2026-03-08T04:59:59Z".parse()?, 2)
            .await?;
        assert_eq!(
            copies(db, ACCOUNT).await?,
            rows,
            "The prompt includes earlier held answers and leaves later answers waiting"
        );

        let midnight = "2026-03-08T05:00:00Z".parse::<DateTime<Utc>>()?;
        relay
            .tick(db, midnight + TimeDelta::seconds(12), ACCOUNT, 3)
            .await?;
        let rows = copies(db, ACCOUNT).await?;
        assert_window(&rows[2], relay.person(ACCOUNT), next_held, midnight)?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn relay_copy_prompts_first_answer_after_midnight_flush() -> Result<()> {
    with_database(async |db| {
        let day = "2026-12-03T19:00:00Z".parse::<DateTime<Utc>>()?;
        let relay = RelayScenario::new(day, "Europe/Berlin")?;
        relay.decide(db, QUESTION, day, ACCOUNT).await?;
        relay.tick(db, day, ACCOUNT, 1).await?;

        let held = day + TimeDelta::minutes(1);
        relay.decide(db, QUESTION, held, ACCOUNT).await?;
        let midnight = "2026-12-03T23:00:00Z".parse::<DateTime<Utc>>()?;
        relay.tick(db, midnight, ACCOUNT, 2).await?;
        let rows = copies(db, ACCOUNT).await?;
        assert_window(&rows[1], relay.person(ACCOUNT), held, midnight)?;

        let answer = midnight + TimeDelta::minutes(1);
        relay.decide(db, QUESTION, answer, ACCOUNT).await?;
        relay.mark_tick(db, answer, 1).await?;
        let rows = copies(db, ACCOUNT).await?;
        assert_eq!(
            rows.len(),
            3,
            "The midnight copy covers the prior day, so the first new answer prompts its own copy"
        );
        assert_window(&rows[2], relay.person(ACCOUNT), answer, answer)?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn relay_copy_keeps_large_partitions_together_across_restart() -> Result<()> {
    with_database(async |db| {
        let at = "2026-12-04T10:00:00Z".parse::<DateTime<Utc>>()?;
        let relay = RelayScenario::new(at, "Europe/Berlin")?;
        let decisions = (0..1_025)
            .map(|_| relay.event(PROMPT, at, ACCOUNT))
            .collect::<Vec<_>>();
        relay.apply(db, &decisions).await?;
        let first = at + TimeDelta::seconds(15);
        relay.tick(db, first, ACCOUNT, 1).await?;
        let initial = copies(db, ACCOUNT).await?;
        assert_eq!(initial.len(), 1, "A large partition owes one copy");
        assert_window(&initial[0], relay.person(ACCOUNT), at, first)?;

        relay.mark_tick(db, first, 1).await?;
        assert_eq!(
            copies(db, ACCOUNT).await?,
            initial,
            "A replacement job finds no outstanding tail from that partition"
        );

        relay.decide(db, PROMPT, at, ACCOUNT).await?;
        relay
            .tick(db, first + TimeDelta::seconds(15), ACCOUNT, 2)
            .await?;
        let final_rows = copies(db, ACCOUNT).await?;
        assert_eq!(final_rows[0], initial[0]);
        assert_ne!(
            final_rows[1].source_key, initial[0].source_key,
            "A later capture of a different decision at the same time starts its own window"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn retention_keeps_held_relay_and_expires_slots_seven_days_after_release() -> Result<()> {
    with_database(async |db| {
        let prior_date = (Utc::now() - TimeDelta::days(10)).date_naive();
        let start = prior_date
            .and_hms_opt(12, 0, 0)
            .context("missing relay start")?
            .and_utc();
        let relay = RelayScenario::new(start, "UTC")?;
        relay.decide(db, QUESTION, start, ACCOUNT).await?;
        relay.tick(db, start, ACCOUNT, 1).await?;
        relay
            .decide(db, QUESTION, start + TimeDelta::minutes(1), ACCOUNT)
            .await?;
        sweep_ages(db).await?;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let end = start + TimeDelta::days(7);
        sweep(db, bus.clone(), end, None).await?;
        assert_eq!(
            copies(db, ACCOUNT).await?.len(),
            1,
            "A slot intent remains through the end of its seven-day hold"
        );
        sweep(db, bus, end + TimeDelta::seconds(1), None).await?;
        assert!(
            copies(db, ACCOUNT).await?.is_empty(),
            "The slot ages out seven days after its release"
        );

        let midnight = start + TimeDelta::hours(12);
        relay.tick(db, midnight, ACCOUNT, 1).await?;
        let rows = copies(db, ACCOUNT).await?;
        assert_eq!(
            rows.len(),
            1,
            "The old unassigned answer survives generic retention"
        );
        assert_window(
            &rows[0],
            relay.person(ACCOUNT),
            start + TimeDelta::minutes(1),
            midnight,
        )?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn relay_copy_defers_today_answers_while_releasing_overdue_answers() -> Result<()> {
    with_database(async |db| {
        let yesterday = "2026-12-03T11:00:00Z".parse::<DateTime<Utc>>()?;
        let earlier = yesterday - TimeDelta::days(1);
        let today = yesterday + TimeDelta::days(1);
        let relay = RelayScenario::new(earlier, "Europe/Berlin")?;
        for (index, day) in [earlier, yesterday, today].into_iter().enumerate() {
            relay.decide(db, QUESTION, day, ACCOUNT).await?;
            relay.tick(db, day, ACCOUNT, index + 1).await?;
        }

        let expired = earlier + TimeDelta::minutes(1);
        let overdue = yesterday + TimeDelta::minutes(1);
        let newer = today + TimeDelta::minutes(1);
        for held in [expired, overdue, newer] {
            relay.decide(db, QUESTION, held, ACCOUNT).await?;
        }
        relay.set_zone(ACCOUNT, "Missing/Zone")?;
        relay.mark_tick(db, newer, 1).await?;
        assert_eq!(
            copies(db, ACCOUNT).await?.len(),
            3,
            "An invalid zone leaves held decisions outstanding"
        );

        relay.set_zone(ACCOUNT, "Europe/Berlin")?;
        relay.mark_tick(db, newer, 2).await?;
        let midnight = "2026-12-02T23:00:00Z".parse::<DateTime<Utc>>()?;
        let rows = copies(db, ACCOUNT).await?;
        assert_eq!(rows.len(), 5, "Each overdue day has its own copy");
        assert_window(&rows[3], relay.person(ACCOUNT), expired, midnight)?;
        assert_window(
            &rows[4],
            relay.person(ACCOUNT),
            overdue,
            midnight + TimeDelta::days(1),
        )?;
        assert_expired_copy(db, &relay, rows[3].id).await?;

        let next_midnight = midnight + TimeDelta::days(2);
        relay.tick(db, next_midnight, ACCOUNT, 6).await?;
        let rows = copies(db, ACCOUNT).await?;
        assert_window(&rows[5], relay.person(ACCOUNT), newer, next_midnight)?;
        Ok(())
    })
    .await
}

async fn assert_expired_copy(db: &TestDatabase, relay: &RelayScenario, id: Uuid) -> Result<()> {
    let notifier = Arc::new(CapturingNotifier::default());
    let settings = worker_settings(relay.directory.clone(), relay.clock.clone(), notifier, None)?;
    let jobs = run_worker(db, TypeRegistry::new(Vec::new())?, settings).await?;
    let settled = delivery_when(db, ACCOUNT, |row| {
        row.id == id && row.state != DeliveryState::Pending
    })
    .await;
    jobs.stop().await;
    let row = settled?;
    assert_eq!(
        (row.state, row.attempts, row.reason.as_deref()),
        (DeliveryState::Failed, 0, Some("expired")),
        "An overdue copy expires without attempting to send after its original deadline"
    );
    Ok(())
}

pub(super) async fn copies(db: &TestDatabase, account: Uuid) -> Result<Vec<DeliveryIntent>> {
    Ok(list_deliveries(db.database.connection(), account)
        .await?
        .into_iter()
        .filter(|row| row.type_key == RELAY_COPY_TYPE_KEY)
        .collect())
}

fn assert_window(
    copy: &DeliveryIntent,
    person: Uuid,
    start: DateTime<Utc>,
    slot: DateTime<Utc>,
) -> Result<()> {
    let prefix = format!("relay:{person}:{}", start.timestamp_micros());
    assert!(
        copy.source_key.starts_with(&prefix),
        "The earliest covered decision anchors the window"
    );
    assert_eq!(
        copy.next_attempt_at, slot,
        "The due time comes from the actual release slot"
    );
    assert_eq!(copy.state, DeliveryState::Pending);
    assert_eq!(
        (copy.class, copy.lane, copy.purpose.as_str()),
        (EmailClass::Transactional, 0, "relay_copy")
    );
    Ok(())
}

pub(super) struct RelayScenario {
    clock: Arc<TestClock>,
    consumer: NotificationConsumer,
    directory: Directory,
    template: Event,
}

impl RelayScenario {
    pub(super) fn new(at: DateTime<Utc>, zone: &str) -> Result<Self> {
        let (template, directory) = fan_out(2)?;
        directory
            .zones
            .write()
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .extend([(ACCOUNT, zone.into()), (MARKER, zone.into())]);
        let types = [
            (PROMPT, RelayCopy::On),
            (QUESTION, RelayCopy::QuestionAnswer),
        ]
        .into_iter()
        .map(|(key, classification)| {
            let mut notice = declaration(
                key,
                NotificationClass::Activity { category: None },
                EmailRule::Never,
            );
            notice.relay_copy = classification;
            notice
        })
        .collect();
        let clock = Arc::new(TestClock::new(at));
        let consumer = email_consumer(
            types,
            directory.clone(),
            Arc::new(InProcessLiveBus::new(100)),
            clock.clone(),
            vec![EmailClass::Transactional],
        )?;
        Ok(Self {
            clock,
            consumer,
            directory,
            template,
        })
    }

    pub(super) fn person(&self, account: Uuid) -> Uuid {
        let index = 10_002 - account.as_u128();
        Uuid::from_u128(index)
    }

    pub(super) fn event(&self, kind: &str, at: DateTime<Utc>, account: Uuid) -> Event {
        let mut event = self.template.clone();
        event.id = Uuid::now_v7();
        event.kind = kind.into();
        event.occurred_at = at;
        event.recipients = vec![self.person(account)];
        event
    }

    fn set_zone(&self, account: Uuid, zone: &str) -> Result<()> {
        self.directory
            .zones
            .write()
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .insert(account, zone.into());
        Ok(())
    }

    pub(super) async fn apply(&self, db: &TestDatabase, events: &[Event]) -> Result<()> {
        let mut by_tenant: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
        for event in events {
            if let Some(tenant) = event.tenant_id {
                by_tenant
                    .entry(tenant)
                    .or_default()
                    .extend(event.recipients.iter().copied());
            }
        }
        for (tenant, people) in by_tenant {
            seed_tenant_people(db, tenant, &people).await?;
        }
        let events = append_positioned(&db.database, events).await?;
        let parts = self.consumer.read(&db.database, &events).await?;
        for event in &events {
            commit_part(&db.database, &self.consumer, event, &parts, None).await?;
        }
        Ok(())
    }

    pub(super) async fn decide(
        &self,
        db: &TestDatabase,
        kind: &str,
        at: DateTime<Utc>,
        account: Uuid,
    ) -> Result<()> {
        let event = self.event(kind, at, account);
        self.apply(db, from_ref(&event)).await
    }

    async fn start(&self, db: &TestDatabase, at: DateTime<Utc>) -> Result<RunningJobs> {
        self.clock.set(at);
        let notifier = NotifierCapabilities {
            channels: vec![Channel::Email],
            classes: vec![EmailClass::Transactional],
        };
        let job = RelayCopyJob::new(
            Arc::new(self.directory.clone()),
            self.clock.clone(),
            EmailSettings::default(),
            notifier,
        );
        Ok(JobRunner::start(db.runner_settings(), vec![Arc::new(job)]).await?)
    }

    pub(super) async fn tick(
        &self,
        db: &TestDatabase,
        at: DateTime<Utc>,
        account: Uuid,
        count: usize,
    ) -> Result<()> {
        let jobs = self.start(db, at).await?;
        let reached =
            until(async || Ok((copies(db, account).await?.len() >= count).then_some(()))).await;
        jobs.stop().await;
        reached.context("A relay tick must enqueue the eligible copy")
    }

    async fn mark_tick(&self, db: &TestDatabase, at: DateTime<Utc>, count: usize) -> Result<()> {
        self.decide(db, PROMPT, at, MARKER).await?;
        self.tick(db, at, MARKER, count).await
    }
}

#[tokio::test]
async fn relay_copy_gathers_decisions_into_one_email() -> Result<()> {
    with_database(async |db| {
        let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
        let mut relay = RelayScenario::new(at, "UTC")?;
        for account in [ACCOUNT, MARKER] {
            relay
                .directory
                .addresses
                .insert(account, TEST_ADDRESS.into());
        }
        let first = relay.event(PROMPT, at - TimeDelta::seconds(2), ACCOUNT);
        let second = relay.event(PROMPT, at - TimeDelta::seconds(1), ACCOUNT);
        let single = relay.event(PROMPT, at, MARKER);
        for (account, event, name, decision) in [
            (ACCOUNT, &first, "Juno", "Approved annual plans"),
            (ACCOUNT, &second, "Orion", "Answered budget review"),
            (MARKER, &single, "Orion", "Approved travel plans"),
        ] {
            relay
                .directory
                .current
                .insert((account, event.id), relay_facts(name, decision)?);
        }
        relay.apply(db, &[first, second, single]).await?;
        relay.tick(db, at, MARKER, 1).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(relay.directory, relay.clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(Vec::new())?, settings).await?;
        let sent = async {
            for account in [ACCOUNT, MARKER] {
                delivery_when(db, account, |row| row.state == DeliveryState::Sent).await?;
                assert_eq!(copies(db, account).await?.len(), 1);
            }
            Ok::<_, anyhow::Error>(())
        }
        .await;
        jobs.stop().await;
        sent?;
        let emails = notifier.emails();
        assert_eq!(emails.len(), 2, "Each scheduled copy sends one email");
        let grouped = emails
            .iter()
            .find(|email| email.subject.contains("2 decisions"))
            .context("missing grouped copy")?;
        let single = emails
            .iter()
            .find(|email| email.subject.contains("1 decision"))
            .context("missing single-decision copy")?;
        assert_relay_copies(grouped, single);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn goal_proposal_copies_name_decisions_without_repeating_words() -> Result<()> {
    for (operation, noun, words) in [
        ("approve_goal", "approval", "Approved"),
        ("decline_goal", "decline", "Declined"),
    ] {
        with_database(async |db| {
            let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
            let mut relay = RelayScenario::new(at, "UTC")?;
            relay
                .directory
                .addresses
                .insert(ACCOUNT, TEST_ADDRESS.into());
            let event = relay.event(PROMPT, at, ACCOUNT);
            let mut current = relay_facts("Juno", words)?;
            if let CurrentNotification::Ready(facts) = &mut current {
                let decision = facts.decision.as_mut().context("decision")?;
                decision.decision = Some(operation.into());
                decision.request_kind = "goal_proposal".into();
                decision.target_key = Some("G-1".into());
                decision.target_title = Some("Launch plan".into());
            }
            relay.directory.current.insert((ACCOUNT, event.id), current);
            relay.apply(db, from_ref(&event)).await?;
            relay.tick(db, at, ACCOUNT, 1).await?;
            let notifier = Arc::new(CapturingNotifier::default());
            let settings = worker_settings(relay.directory, relay.clock, notifier.clone(), None)?;
            let jobs = run_worker(db, TypeRegistry::new(Vec::new())?, settings).await?;
            let sent = delivery_when(db, ACCOUNT, |row| row.state == DeliveryState::Sent).await;
            jobs.stop().await;
            sent?;
            let emails = notifier.emails();
            let [email] = emails.as_slice() else {
                anyhow::bail!("expected one copy");
            };
            assert!(
                email.text.contains(&format!("Your {noun} was recorded.")),
                "{}",
                email.text
            );
            assert!(email.text.contains("G-1") && email.text.contains("Not you?"));
            assert!(!email.text.contains("Your words:"), "{}", email.text);
            Ok(())
        })
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn irreversible_relay_copy_omits_not_me_footer() -> Result<()> {
    with_database(async |db| {
        let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
        let mut relay = RelayScenario::new(at, "UTC")?;
        relay
            .directory
            .addresses
            .insert(ACCOUNT, TEST_ADDRESS.into());
        let event = relay.event(PROMPT, at, ACCOUNT);
        let mut current = relay_facts("Juno", "Accept the refund batch")?;
        if let CurrentNotification::Ready(facts) = &mut current {
            let decision = facts.decision.as_mut().context("decision")?;
            decision.can_not_me = false;
            decision.decision = Some("accept_task".into());
            decision.request_kind.clear();
        }
        relay.directory.current.insert((ACCOUNT, event.id), current);
        relay.apply(db, from_ref(&event)).await?;
        relay.tick(db, at, ACCOUNT, 1).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(relay.directory, relay.clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(Vec::new())?, settings).await?;
        let sent = delivery_when(db, ACCOUNT, |row| row.state == DeliveryState::Sent).await;
        jobs.stop().await;
        sent?;
        let emails = notifier.emails();
        let [email] = emails.as_slice() else {
            anyhow::bail!("expected one copy");
        };
        assert!(email.text.contains("Lorebay always sends this copy."));
        assert!(!email.text.contains("Not you?") && !email.html.contains("Not you?"));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn relay_copy_leaves_out_decisions_from_before_restart() -> Result<()> {
    with_database(async |db| {
        let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
        let relay = restarted_relay(db, at).await?;
        relay.tick(db, at, MARKER, 1).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(relay.directory, relay.clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(Vec::new())?, settings).await?;
        let settled = async {
            delivery_when(db, ACCOUNT, |row| row.state == DeliveryState::Sent).await?;
            delivery_when(db, MARKER, |row| row.state != DeliveryState::Pending).await
        }
        .await;
        jobs.stop().await;

        let old_only = settled?;
        assert_eq!(
            (old_only.state, old_only.reason.as_deref()),
            (DeliveryState::Skipped, Some("account_stopped"))
        );
        let emails = notifier.emails();
        let [email] = emails.as_slice() else {
            anyhow::bail!("expected one copy")
        };
        assert!(
            email.text.contains("Answered budget review"),
            "{}",
            email.text
        );
        assert!(
            !email.text.contains("Approved annual plans"),
            "{}",
            email.text
        );
        Ok(())
    })
    .await
}

/// Both accounts restart at `at`: one has a decision on each side of it, one only an older one.
async fn restarted_relay(db: &TestDatabase, at: DateTime<Utc>) -> Result<RelayScenario> {
    let mut relay = RelayScenario::new(at, "UTC")?;
    let decisions = [
        (ACCOUNT, 2, "Approved annual plans"),
        (ACCOUNT, 0, "Answered budget review"),
        (MARKER, 1, "Approved travel plans"),
    ];
    let mut events = Vec::new();
    for (account, seconds, decision) in decisions {
        let event = relay.event(PROMPT, at - TimeDelta::seconds(seconds), account);
        let facts = relay_facts("Orion", decision)?;
        relay.directory.current.insert((account, event.id), facts);
        relay
            .directory
            .addresses
            .insert(account, TEST_ADDRESS.into());
        relay
            .directory
            .stops
            .write()
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .insert(account, AccountStop::Restarted { at });
        events.push(event);
    }
    relay.apply(db, &events).await?;
    Ok(relay)
}

fn assert_relay_copies(grouped: &RenderedEmail, single: &RenderedEmail) {
    assert!(grouped.subject.contains("Juno") && grouped.subject.contains("Orion"));
    assert!(grouped.subject.contains("Annual plans"));
    assert_relay_message(
        grouped,
        &["Approved annual plans", "Answered budget review"],
    );
    assert_relay_message(single, &["Approved travel plans"]);
    assert!(grouped.text.contains("by Juno (Claude)"));
    assert!(
        single.text.contains("by Orion (Claude)"),
        "every entry names the provenance with its time"
    );
}

fn assert_relay_message(email: &RenderedEmail, decisions: &[&str]) {
    for text in decisions.iter().copied().chain([
        "Not you? Open it and choose Not me.",
        "Lorebay always sends this copy.",
    ]) {
        assert!(email.text.contains(text) && email.html.contains(text));
    }
    let count = decisions.len();
    assert_eq!(
        email
            .text
            .matches("Open in Lorebay: https://lorebay.example.com/team/decisions/")
            .count(),
        count
    );
    assert_eq!(
        email
            .html
            .matches("href=\"https://lorebay.example.com/team/decisions/")
            .count(),
        count
    );
    assert_eq!(
        email.html.matches("bgcolor=\"#1f6f78\"").count(),
        usize::from(count == 1)
    );
    assert_eq!(
        email
            .html
            .matches("style=\"color: #1f6f78; text-decoration: underline\"")
            .count(),
        if count == 1 { 0 } else { count }
    );
    assert!(email.unsubscribe.is_none());
}

pub(super) fn relay_facts(agent: &str, decision: &str) -> Result<CurrentNotification> {
    let agent_id = Uuid::now_v7();
    let space_id = Uuid::from_u128(121);
    let url = format!("https://lorebay.example.com/team/decisions/{agent_id}").parse::<Url>()?;
    let decision = DecisionFacts::builder()
        .agent_id(Some(agent_id))
        .space_id(Some(space_id))
        .decider_id(None)
        .decision(Some("answer_request".into()))
        .request_kind("question")
        .target_key(Some("T-41".into()))
        .target_title(Some("Refunds batch 3".into()))
        .words(Some(decision.into()))
        .decided_at(Some(super::helpers::AT.parse()?))
        .link(Some(url))
        .vendor_name(Some("Claude".into()))
        .can_not_me(true)
        .build();
    Ok(CurrentNotification::Ready(NotificationFacts {
        comment: None,
        names: [(agent_id, named(agent)), (space_id, named("Annual plans"))]
            .into_iter()
            .collect(),
        decision: Some(Box::new(decision)),
        ..NotificationFacts::default()
    }))
}
