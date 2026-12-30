use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, ChangeConsumer, Event, EventWake, LogConsumerJob, LogHandler,
    RecordRef, applied_position,
};
use lorebay_jobs::{JobRunner, RunningJobs};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    AccountStop, Channel, CurrentNotification, DecisionFacts, DeliveryIntent, DeliveryState,
    EmailClass, EmailRule, EmailSettings, NotificationClass, NotificationConsumer,
    NotificationFacts, NotifierCapabilities, RELAY_COPY_TYPE_KEY, RelayCopy, RelayCopyJob,
    RenderedEmail, TypeRegistry, core_types, list_deliveries,
};
use lorebay_types::SystemClock;
use serde_json::json;
use url::Url;
use uuid::Uuid;

use super::delivery::{TEST_ADDRESS, declaration, delivery_when, email_consumer};
use super::helpers::{
    CapturingNotifier, TestClock, TestDatabase, append_positioned, named, run_worker,
    seed_tenant_people, until, with_database, worker_settings,
};
use super::pipeline::{Directory, commit_part, fan_out};

pub(super) const ACCOUNT: Uuid = Uuid::from_u128(2);
pub(super) const MARKER: Uuid = Uuid::from_u128(1);
pub(super) const PROMPT: &str = "test.decision";
const QUESTION: &str = "test.question_answer";

pub(super) async fn copies(db: &TestDatabase, account: Uuid) -> Result<Vec<DeliveryIntent>> {
    Ok(list_deliveries(db.database.connection(), account)
        .await?
        .into_iter()
        .filter(|row| row.type_key == RELAY_COPY_TYPE_KEY)
        .collect())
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
        let mut types: Vec<_> = [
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
        types.extend(core_types());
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
}

#[tokio::test]
async fn relay_copy_leaves_out_decisions_from_before_restart() -> Result<()> {
    with_database(async |db| {
        let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
        let mut relay = RelayScenario::new(at, "UTC")?;
        let mut events = Vec::new();
        for (seconds, decision) in [(2, "Approved annual plans"), (0, "Answered budget review")] {
            let event = relay.event(PROMPT, at - TimeDelta::seconds(seconds), ACCOUNT);
            let facts = relay_facts("Orion", decision)?;
            relay.directory.current.insert((ACCOUNT, event.id), facts);
            events.push(event);
        }
        let addresses = &mut relay.directory.addresses;
        addresses.insert(ACCOUNT, TEST_ADDRESS.into());
        relay
            .directory
            .stops
            .write()
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .insert(ACCOUNT, AccountStop::Restarted { at });
        relay.apply(db, &events).await?;
        relay.tick(db, at, ACCOUNT, 1).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(relay.directory, relay.clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(Vec::new())?, settings).await?;
        let sent = delivery_when(db, ACCOUNT, |row| row.state == DeliveryState::Sent).await;
        jobs.stop().await;
        sent?;

        let emails = notifier.emails();
        let [email] = emails.as_slice() else {
            anyhow::bail!("expected one copy")
        };
        let text = &email.text;
        assert!(text.contains("Answered budget review"), "{text}");
        assert!(!text.contains("Approved annual plans"), "{text}");
        Ok(())
    })
    .await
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
        let single = ownership_offer(&relay, at);
        for (account, event, name, decision) in [
            (ACCOUNT, &first, "Juno", "Approved annual plans"),
            (ACCOUNT, &second, "Orion", "Answered budget review"),
            (MARKER, &single, "Orion", "Offer goal ownership"),
        ] {
            let mut facts = relay_facts(name, decision)?;
            if event.kind == "goal.offered"
                && let CurrentNotification::Ready(facts) = &mut facts
            {
                let decision = facts.decision.as_mut().context("missing decision")?;
                decision.decision = Some("offer_goal".into());
                decision.request_kind = "ownership".into();
                decision.target_key = Some("G-4".into());
                decision.target_title = Some("Partner onboarding".into());
            }
            relay.directory.current.insert((account, event.id), facts);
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

fn ownership_offer(relay: &RelayScenario, at: DateTime<Utc>) -> Event {
    let mut single = relay.event("goal.offered", at, MARKER);
    single.operation = "OfferGoal".into();
    single.actor = Some(
        Actor::builder()
            .kind(ActorKind::Agent)
            .person_id(relay.person(MARKER))
            .agent_id(Some(Uuid::now_v7()))
            .channel(ActorChannel::Mcp)
            .build(),
    );
    single.refs.space_id = Some(Uuid::from_u128(121));
    single.refs.record = Some(
        RecordRef::builder()
            .kind("goal")
            .id(Uuid::now_v7())
            .key(Some("G-4".into()))
            .build(),
    );
    single.metadata.extend([
        ("recorded_for".into(), json!(relay.person(MARKER))),
        ("request".into(), json!(Uuid::now_v7())),
        ("decision".into(), json!(Uuid::now_v7())),
    ]);
    single
}

fn assert_relay_copies(grouped: &RenderedEmail, single: &RenderedEmail) {
    assert!(grouped.subject.contains("Juno") && grouped.subject.contains("Orion"));
    assert!(grouped.subject.contains("Annual plans"));
    assert_relay_message(
        grouped,
        &["Approved annual plans", "Answered budget review"],
    );
    assert_relay_message(single, &["Offer goal ownership"]);
    assert!(single.text.contains("Your offer was recorded"));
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

#[tokio::test]
async fn acknowledged_goal_sends_copy_with_not_me_link() -> Result<()> {
    with_database(async |db| {
        let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
        let mut relay = RelayScenario::new(at, "UTC")?;
        let consumer = Arc::new(email_consumer(
            lorebay_notifications::core_types(),
            relay.directory.clone(),
            Arc::new(InProcessLiveBus::new(100)),
            relay.clock.clone(),
            vec![EmailClass::Transactional],
        )?);
        relay
            .directory
            .addresses
            .insert(ACCOUNT, TEST_ADDRESS.into());
        db.register(consumer.clone()).await?;
        let event = acknowledgment_event(&mut relay, at)?;
        seed_tenant_people(
            db,
            event.tenant_id.context("missing tenant")?,
            &event.recipients,
        )
        .await?;
        let appended = append_positioned(&db.database, &[event]).await?;
        let log_job = LogConsumerJob::new(
            consumer.clone(),
            EventWake::default(),
            Arc::new(SystemClock),
        )?;
        let log_jobs = JobRunner::start(db.runner_settings(), vec![Arc::new(log_job)]).await?;
        let reached = until(async || {
            Ok(applied_position(db.database.connection(), consumer.name())
                .await?
                .is_some_and(|position| position >= appended[0].position)
                .then_some(()))
        })
        .await;
        log_jobs.stop().await;
        reached?;
        relay.tick(db, at, ACCOUNT, 1).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(relay.directory, relay.clock, notifier.clone(), None)?;
        let jobs = run_worker(
            db,
            TypeRegistry::new(lorebay_notifications::core_types())?,
            settings,
        )
        .await?;
        let sent = delivery_when(db, ACCOUNT, |row| row.state == DeliveryState::Sent).await;
        jobs.stop().await;
        sent?;
        let emails = notifier.emails();
        let [email] = emails.as_slice() else {
            anyhow::bail!("expected acknowledgment copy")
        };
        assert_relay_message(email, &["acknowledgment"]);
        Ok(())
    })
    .await
}

fn acknowledgment_event(relay: &mut RelayScenario, at: DateTime<Utc>) -> Result<Event> {
    let mut event = relay.event("request.acknowledged", at, ACCOUNT);
    let mut current = relay_facts("Juno", "I have seen it and will reply by Friday.")?;
    let CurrentNotification::Ready(facts) = &mut current else {
        anyhow::bail!("missing facts")
    };
    let decision = facts
        .decision
        .as_deref_mut()
        .context("missing acknowledgment")?;
    decision.decision = Some("ack_goal".into());
    decision.request_kind = "blocked_goal".into();
    let actor = event.actor.as_mut().context("missing actor")?;
    actor.agent_id = decision.agent_id;
    actor.person_id = relay.person(ACCOUNT);
    actor.kind = ActorKind::Agent;
    actor.channel = ActorChannel::Mcp;
    event.refs.space_id = decision.space_id;
    event.refs.record = Some(
        RecordRef::builder()
            .kind("request")
            .id(Uuid::now_v7())
            .key(Some("R-12".into()))
            .build(),
    );
    event.metadata.insert(
        "recorded_for".into(),
        serde_json::json!(relay.person(ACCOUNT)),
    );
    event
        .metadata
        .insert("decision".into(), serde_json::json!(Uuid::now_v7()));
    relay.directory.current.insert((ACCOUNT, event.id), current);
    Ok(event)
}
