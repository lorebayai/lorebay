use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, ChangeConsumer, Event, EventWake, LogConsumerJob, LogHandler,
    OfferedGoal, RecordRef, applied_position,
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

    async fn send(self, db: &TestDatabase, account: Uuid) -> Result<RenderedEmail> {
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(self.directory, self.clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let sent = delivery_when(db, account, |row| row.state == DeliveryState::Sent).await;
        jobs.stop().await;
        sent?;
        notifier.emails().pop().context("missing copy")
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
async fn relay_copy_links_take_back_only_for_what_can_be_taken_back() -> Result<()> {
    with_database(async |db| {
        let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
        let mut relay = RelayScenario::new(at, "UTC")?;
        relay
            .directory
            .addresses
            .insert(ACCOUNT, TEST_ADDRESS.into());
        let mut events = Vec::new();
        let mut ids = Vec::new();
        for (agent, can_not_me) in [("Juno", true), ("Orion", false)] {
            let event = relay.event(PROMPT, at - TimeDelta::seconds(1), ACCOUNT);
            let mut facts = relay_facts(agent, "Approved annual plans")?;
            let decision = decision_of(&mut facts)?;
            decision.can_not_me = can_not_me;
            ids.push(decision.decision_id.context("missing decision")?);
            relay.directory.current.insert((ACCOUNT, event.id), facts);
            events.push(event);
        }
        relay.apply(db, &events).await?;
        relay.tick(db, at, ACCOUNT, 1).await?;

        let email = relay.send(db, ACCOUNT).await?;

        let text = &email.text;
        assert!(text.contains(&format!("not-me={}", ids[0])), "{text}");
        assert!(!text.contains(&ids[1].to_string()), "{text}");
        assert!(email.unsubscribe.is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn relay_copy_of_declined_question_says_dismissed() -> Result<()> {
    with_database(async |db| {
        let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
        let mut relay = RelayScenario::new(at, "UTC")?;
        relay
            .directory
            .addresses
            .insert(ACCOUNT, TEST_ADDRESS.into());
        let event = relay.event(PROMPT, at - TimeDelta::seconds(1), ACCOUNT);
        let mut facts = relay_facts("Juno", "dismissed")?;
        decision_of(&mut facts)?.decision = Some("decline_request".into());
        relay.directory.current.insert((ACCOUNT, event.id), facts);
        relay.apply(db, &[event]).await?;
        relay.tick(db, at, ACCOUNT, 1).await?;

        let email = relay.send(db, ACCOUNT).await?;

        let text = &email.text;
        assert!(text.contains("Dismissed"), "{text}");
        assert!(!text.contains("Declined"), "{text}");
        assert!(!text.contains("dismissed\u{201d}"), "{text}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn relay_copy_of_offered_goal_names_the_person_and_counts_checks() -> Result<()> {
    with_database(async |db| {
        let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
        let mut relay = RelayScenario::new(at, "UTC")?;
        relay
            .directory
            .addresses
            .insert(MARKER, TEST_ADDRESS.into());
        let event = ownership_offer(&relay, at);
        let mut current = relay_facts("Orion", "Offer goal ownership")?;
        let person = Uuid::now_v7();
        let decision = decision_of(&mut current)?;
        decision.decision = Some("offer_goal".into());
        decision.request_kind = "ownership".into();
        decision.target_title = Some("Partner onboarding".into());
        decision.offered_goal = Some(
            OfferedGoal::builder()
                .person_id(person)
                .link(None)
                .checks_passed(3)
                .checks_total(6)
                .build(),
        );
        if let CurrentNotification::Ready(facts) = &mut current {
            facts.names.insert(person, named("Priya"));
        }
        relay.directory.current.insert((MARKER, event.id), current);
        relay.apply(db, &[event]).await?;
        relay.tick(db, at, MARKER, 1).await?;

        let email = relay.send(db, MARKER).await?;

        let subject = &email.subject;
        assert!(subject.contains("Priya"), "{subject}");
        assert!(subject.contains("Partner onboarding"), "{subject}");
        assert!(email.text.contains("3 of 6"), "{}", email.text);
        Ok(())
    })
    .await
}

const LONG_ANSWER: &str =
    "Refund it in full, but only after the customer has sent the damaged unit back";

/// The text of one copy that covers `decisions` answers longer than the large line.
async fn copy_of_long_answers(db: &TestDatabase, decisions: usize) -> Result<String> {
    let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
    let mut relay = RelayScenario::new(at, "UTC")?;
    relay
        .directory
        .addresses
        .insert(ACCOUNT, TEST_ADDRESS.into());
    let mut events = Vec::new();
    for _ in 0..decisions {
        let event = relay.event(PROMPT, at - TimeDelta::seconds(1), ACCOUNT);
        let facts = relay_facts("Juno", LONG_ANSWER)?;
        relay.directory.current.insert((ACCOUNT, event.id), facts);
        events.push(event);
    }
    relay.apply(db, &events).await?;
    relay.tick(db, at, ACCOUNT, 1).await?;
    Ok(relay.send(db, ACCOUNT).await?.text)
}

#[tokio::test]
async fn relay_copy_quotes_whole_answer_when_large_line_cuts_it() -> Result<()> {
    with_database(async |db| {
        let text = copy_of_long_answers(db, 1).await?;

        assert!(text.contains(LONG_ANSWER), "{text}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn relay_copy_lists_own_words_past_large_line_when_it_covers_several() -> Result<()> {
    with_database(async |db| {
        let text = copy_of_long_answers(db, 2).await?;

        assert!(text.contains(LONG_ANSWER), "{text}");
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

fn decision_of(current: &mut CurrentNotification) -> Result<&mut DecisionFacts> {
    let CurrentNotification::Ready(facts) = current else {
        anyhow::bail!("missing facts")
    };
    facts.decision.as_deref_mut().context("missing decision")
}

pub(super) fn relay_facts(agent: &str, decision: &str) -> Result<CurrentNotification> {
    let agent_id = Uuid::now_v7();
    let space_id = Uuid::from_u128(121);
    let url = format!("https://lorebay.example.com/team/decisions/{agent_id}").parse::<Url>()?;
    let decision = DecisionFacts::builder()
        .agent_id(Some(agent_id))
        .decision_id(Some(Uuid::now_v7()))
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

        let email = relay.send(db, ACCOUNT).await?;

        assert!(email.text.contains("not-me="), "{}", email.text);
        Ok(())
    })
    .await
}

fn acknowledgment_event(relay: &mut RelayScenario, at: DateTime<Utc>) -> Result<Event> {
    let mut event = relay.event("request.acknowledged", at, ACCOUNT);
    let mut current = relay_facts("Juno", "I have seen it and will reply by Friday.")?;
    let decision = decision_of(&mut current)?;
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

#[tokio::test]
async fn relay_formats_two_and_three_agents_and_missing_org_name() -> Result<()> {
    for (agents, expected) in [
        (
            &["Juno", "Orion"][..],
            "Juno and Orion recorded these for you",
        ),
        (
            &["Juno", "Orion", "Vega"][..],
            "Juno and 2 others recorded these for you",
        ),
    ] {
        let email = send_relay_without_org(agents).await?;
        assert!(email.text.contains(expected), "{}", email.text);
        assert!(email.text.contains("Your organization"), "{}", email.text);
    }
    Ok(())
}

async fn send_relay_without_org(agents: &[&str]) -> Result<RenderedEmail> {
    let mut out = None;
    with_database(async |db| {
        let at = super::helpers::AT.parse::<DateTime<Utc>>()?;
        let mut relay = RelayScenario::new(at, "UTC")?;
        relay
            .directory
            .addresses
            .insert(ACCOUNT, TEST_ADDRESS.into());
        let mut events = Vec::new();
        for (offset, agent) in agents.iter().enumerate() {
            let mut event = relay.event(PROMPT, at + TimeDelta::minutes(offset as i64), ACCOUNT);
            let mut current = relay_facts(agent, "Looks good.")?;
            if let CurrentNotification::Ready(facts) = &mut current
                && let Some(tenant) = event.tenant_id
            {
                // Remove org name so the card header uses the fallback.
                facts.names.remove(&tenant);
            }
            event
                .metadata
                .insert("recorded_for".into(), json!(relay.person(ACCOUNT)));
            event
                .metadata
                .insert("decision".into(), json!(Uuid::now_v7()));
            relay.directory.current.insert((ACCOUNT, event.id), current);
            events.push(event);
        }
        relay.apply(db, &events).await?;
        relay.tick(db, at, ACCOUNT, 1).await?;
        out = Some(relay.send(db, ACCOUNT).await?);
        Ok(())
    })
    .await?;
    out.context("missing relay email")
}
