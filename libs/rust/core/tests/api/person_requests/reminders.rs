use lorebay_types::Clock;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Context;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AskHostRequest, AskHostTarget, AskQuestion, AskedRequest, Caller, FactsReader,
    HostRequestKind, HostRequestWords, KindDecision, KindOperation, LibraryState,
    NewKnowledgeEntry, NewSpace, PersonRequestContent, PersonRequestError, PersonRequestSource,
    Position, REQUEST_REMINDER_DUE, REQUEST_REMINDERS_LEASE, RequestForm, RequestKinds, SpaceRole,
    add_request_reminders, add_space_member, ask_question, ask_request, create_space_as_owner,
    moment_facts, read_events, read_person_request, record_request_opening_if_needed,
    remove_person, submit_person_request,
};
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, LeaseKey, ProcessRole, RunMode, RunnerSettings,
};
use lorebay_messages::message;
use lorebay_types::{Parts, unix_millis};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::events::{WAIT, eventually};
use super::super::helpers::{
    Fixture, Gates, SPACE, change_space_member_role, messages, wait_for_events, with_postgres,
    with_sqlite,
};
use super::super::task_claims::StepClock;
use super::writes::{member, person};
use crate::space_hold::hold_for_review;

struct ReminderHostKind;

impl HostRequestKind for ReminderHostKind {
    fn name(&self) -> &'static str {
        "ref.vendor_check"
    }

    fn form(&self) -> RequestForm {
        RequestForm::Approval
    }

    fn blocking(&self) -> bool {
        true
    }

    fn decisions(&self) -> Vec<KindDecision> {
        vec![KindDecision {
            operation: KindOperation::Approve,
            label: message!(messages, "test-allow-vendor"),
            required_parts: Vec::new(),
        }]
    }

    fn check<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _decision: &'a lorebay_core::KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<lorebay_core::Refusal>>> {
        Box::pin(async { Ok(None) })
    }

    fn effect<'a>(
        &'a self,
        _write: &'a mut lorebay_core::Write<'_>,
        _decision: &'a lorebay_core::KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn route<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        ask: &'a lorebay_core::RouteAsk,
    ) -> BoxFuture<'a, anyhow::Result<Option<Uuid>>> {
        Box::pin(async move { Ok(Some(ask.sponsor)) })
    }
}

#[tokio::test]
async fn add_request_reminders_respects_threshold_floor_and_space_hold() {
    with_postgres(async |fixture| reminders_threshold_and_hold(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| reminders_threshold_and_hold(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn add_request_reminders_job_emits_blocking_question_and_skips_unassigned() {
    with_postgres(async |fixture| reminders_job_blocking_question(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| reminders_job_blocking_question(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn add_request_reminders_records_plain_question_event() {
    with_postgres(async |fixture| reminders_plain_question(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| reminders_plain_question(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn add_request_reminders_records_proposal_event() {
    with_postgres(async |fixture| reminders_proposal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| reminders_proposal(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn add_request_reminders_records_spaceless_host_event() {
    with_postgres(async |fixture| reminders_spaceless_host(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| reminders_spaceless_host(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn add_request_reminders_skips_request_its_person_opened() {
    with_postgres(async |fixture| skips_opened(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| skips_opened(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn restore_release_skips_prior_reminder_and_sends_later_one() {
    with_postgres(async |fixture| skips_prior_reminder_after_release(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| skips_prior_reminder_after_release(fixture).await.unwrap())
        .await;
}

async fn skips_prior_reminder_after_release(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);
    let before = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Before release?"}),
    )
    .await?;
    clock.advance(2 * 3600);
    let after = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "After release?"}),
    )
    .await?;
    clock.advance(2 * 3600 + 60);
    let released = DateTime::<Utc>::from(clock.now()).fixed_offset();
    fixture
        .runtime
        .write(async |tx| {
            tx.execute(
                Query::update()
                    .table(Alias::new("restore_state"))
                    .value(Alias::new("released_at"), released),
            )
            .await
        })
        .await?;
    clock.advance(3 * 3600);
    run_reminders_cursor(&state).await?;
    let events = wait_for_reminder_events(&fixture.database, 1).await?;
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].refs.record.as_ref().unwrap().id.to_string(),
        after.request.details.id
    );
    let before_id = Uuid::parse_str(&before.request.details.id)?;
    let reminded: Option<DateTime<chrono::FixedOffset>> = fixture
        .database
        .query_one(
            Query::select()
                .column(Alias::new("reminded_at"))
                .from(Alias::new("space_person_request"))
                .and_where(Expr::col(Alias::new("id")).eq(before_id)),
        )
        .await?
        .context("missing before request")?
        .try_get_by_index(0)?;
    assert!(reminded.is_some());
    Ok(())
}

async fn reminders_threshold_and_hold(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);
    let custom_floor = clock_state(fixture, &clock, Some(Duration::from_secs(6 * 3600)));
    let q_plain = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Which color?"}),
    )
    .await?;
    let host_req = ask_host(&state, &fixture.person, &bob, None).await?;

    clock.advance(4 * 3600 - 30);
    run_reminders_cursor(&state).await?;
    assert!(reminder_events(&fixture.database).await?.is_empty());

    let scope = lorebay_core::SpaceHoldScope::Tenant;
    hold_for_review(&state, &fixture.person.tenant_id, scope).await?;
    clock.advance(40);
    run_reminders_cursor(&custom_floor).await?;
    assert!(reminder_events(&fixture.database).await?.is_empty());
    run_reminders_cursor(&state).await?;
    let events = wait_for_reminder_events(&fixture.database, 1).await?;
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].refs.record.as_ref().unwrap().id.to_string(),
        host_req.request.details.id
    );
    lorebay_core::change_space_hold(&state, &fixture.person.tenant_id, scope, None).await?;
    run_reminders_cursor(&state).await?;
    assert_eq!(reminder_events(&fixture.database).await?.len(), 1);
    clock.advance(40);
    run_reminders_cursor(&state).await?;
    let events = wait_for_reminder_events(&fixture.database, 2).await?;
    assert_eq!(events.len(), 2);
    assert!(
        events
            .iter()
            .any(|e| e.refs.record.as_ref().unwrap().id.to_string() == q_plain.request.details.id)
    );
    clock.advance(4 * 3600);
    run_reminders_cursor(&state).await?;
    assert_eq!(reminder_events(&fixture.database).await?.len(), 2);
    Ok(())
}

async fn reminders_job_blocking_question(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let unassigned_id = create_unassigned_proposal(fixture).await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);
    let task = fixture.task("Blocked question").await;
    let q_blocking = ask_q(
        &state,
        &fixture.agent,
        SPACE,
        json!({"to": bob.person_id, "question": "Which port?", "task_id": task.task_id, "wait": true}),
    )
    .await?;
    clock.advance(4 * 3600 + 10);

    let jobs = lorebay_core::jobs();
    let job = jobs
        .iter()
        .find(|job| job.key() == "core.add_request_reminders")
        .context("core registers core.add_request_reminders")?;
    assert_eq!(job.role(), ProcessRole::Work);
    assert_eq!(job.mode(), RunMode::Leased(REQUEST_REMINDERS_LEASE));
    assert_eq!(REQUEST_REMINDERS_LEASE, LeaseKey::new(16));

    let runner = start_core_jobs(fixture, &state, jobs).await?;
    let emitted = eventually(WAIT, async || {
        reminder_events(&fixture.database)
            .await
            .is_ok_and(|events| events.len() == 1)
    })
    .await;
    runner.stop().await;
    assert!(emitted, "expected 1 reminder_due event");

    let events = reminder_events(&fixture.database).await?;
    assert!(!events.iter().any(|e| {
        e.refs.record.as_ref().map(|r| r.id.to_string()) == Some(unassigned_id.clone())
    }));
    let team_id = lorebay_core::read_space(&state, &fixture.person, SPACE)
        .await?
        .id;
    let expected_at = DateTime::<Utc>::from_timestamp_millis(unix_millis(clock.now())?).unwrap();
    assert_reminder_event(
        fixture,
        &events[0],
        ExpectedReminder {
            space_id: Some(team_id),
            key: q_blocking.request.details.key.clone(),
            kind: "question",
            blocking: true,
            waiter: bob.person_id,
            asker_person: None,
            asker_agent: Some(fixture.agent.agent_id().unwrap().to_string()),
            asker_sponsor: Some(fixture.person.person_id.clone()),
            occurred_at: expected_at,
        },
        &["alice", "Team", "research"],
    )
    .await
}

async fn reminders_plain_question(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);
    let q_plain = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Which color?"}),
    )
    .await?;
    clock.advance(4 * 3600 + 10);
    run_reminders_cursor(&state).await?;
    let events = wait_for_reminder_events(&fixture.database, 1).await?;
    let expected_at = DateTime::<Utc>::from_timestamp_millis(unix_millis(clock.now())?).unwrap();
    let team_id = lorebay_core::read_space(&state, &fixture.person, SPACE)
        .await?
        .id;
    assert_eq!(
        events[0].refs.record.as_ref().unwrap().id.to_string(),
        q_plain.request.details.id
    );
    assert_reminder_event(
        fixture,
        &events[0],
        ExpectedReminder {
            space_id: Some(team_id),
            key: q_plain.request.details.key,
            kind: "question",
            blocking: false,
            waiter: bob.person_id,
            asker_person: Some(fixture.person.person_id.clone()),
            asker_agent: None,
            asker_sponsor: None,
            occurred_at: expected_at,
        },
        &["alice", "Team"],
    )
    .await
}

async fn reminders_proposal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);
    let proposal = fixture
        .state
        .run_write(async |write| {
            let entry =
                NewKnowledgeEntry::new("Guide".into(), None, "Summary".into(), "Content".into())?;
            let content = PersonRequestContent::Create {
                entry,
                rationale: Some("Need review".into()),
            };
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                content,
            )
            .await
        })
        .await?;
    clock.advance(4 * 3600 + 10);
    run_reminders_cursor(&state).await?;
    let events = wait_for_reminder_events(&fixture.database, 1).await?;
    let expected_at = DateTime::<Utc>::from_timestamp_millis(unix_millis(clock.now())?).unwrap();
    let team_id = lorebay_core::read_space(&state, &fixture.person, SPACE)
        .await?
        .id;
    let proposal_waiter = proposal
        .person_request
        .details
        .waits_on
        .as_ref()
        .unwrap()
        .id
        .clone();
    assert_reminder_event(
        fixture,
        &events[0],
        ExpectedReminder {
            space_id: Some(team_id),
            key: proposal.person_request.details.key,
            kind: "proposal",
            blocking: false,
            waiter: proposal_waiter,
            asker_person: None,
            asker_agent: Some(fixture.agent.agent_id().unwrap().to_string()),
            asker_sponsor: Some(fixture.person.person_id.clone()),
            occurred_at: expected_at,
        },
        &["alice", "Team", "research"],
    )
    .await
}

async fn reminders_spaceless_host(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);
    let host_req = ask_host(&state, &fixture.person, &bob, None).await?;
    clock.advance(4 * 3600 + 10);
    run_reminders_cursor(&state).await?;
    let events = wait_for_reminder_events(&fixture.database, 1).await?;
    let expected_at = DateTime::<Utc>::from_timestamp_millis(unix_millis(clock.now())?).unwrap();
    assert_eq!(
        events[0].refs.record.as_ref().unwrap().id.to_string(),
        host_req.request.details.id
    );
    assert_reminder_event(
        fixture,
        &events[0],
        ExpectedReminder {
            space_id: None,
            key: None,
            kind: "approval",
            blocking: true,
            waiter: bob.person_id,
            asker_person: Some(fixture.person.person_id.clone()),
            asker_agent: None,
            asker_sponsor: None,
            occurred_at: expected_at,
        },
        &["alice", "Team"],
    )
    .await
}

async fn skips_opened(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let mut bob = person(fixture, "bob").await?;
    bob.channel = Some(ActorChannel::Cli);
    member(fixture, "bob", SpaceRole::Admin).await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);
    let asked = ask_q(
        &state,
        &fixture.agent,
        SPACE,
        json!({"to": bob.person_id, "question": "Which port?"}),
    )
    .await?;
    let id = &asked.request.details.id;
    let read = read_person_request(&state, &bob, SPACE, id).await?;
    record_request_opening_if_needed(&state, &bob, &read, None).await?;

    clock.advance(5 * 3600);
    run_reminders_cursor(&state).await?;
    assert!(reminder_events(&fixture.database).await?.is_empty());

    change_space_member_role(&state, &fixture.person, SPACE, "bob", SpaceRole::Viewer).await?;
    // It left bob, so it waits on them unopened should it come back.
    assert_eq!(stored_openings(&fixture.database).await?, 0);
    run_reminders_cursor(&state).await?;
    let reminders = wait_for_reminder_events(&fixture.database, 1).await?;
    let new_waiter = Uuid::parse_str(&fixture.person.person_id)?;
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0].recipients, [new_waiter]);
    Ok(())
}

pub(super) async fn stored_openings(database: &DatabaseConnection) -> anyhow::Result<usize> {
    let opened = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("space_person_request"))
        .and_where(Expr::col(Alias::new("opened_by")).is_not_null())
        .to_owned();
    Ok(database.query_all(&opened).await?.len())
}

fn clock_state(
    fixture: &Fixture,
    clock: &Arc<StepClock>,
    request_reminder: Option<Duration>,
) -> LibraryState {
    fixture.state_with(Gates {
        clock: Some(clock.clone()),
        request_reminder,
        request_kinds: RequestKinds::from(vec![
            Arc::new(ReminderHostKind) as Arc<dyn HostRequestKind>
        ]),
        ..Gates::default()
    })
}

pub(super) async fn run_reminders_cursor(state: &LibraryState) -> anyhow::Result<()> {
    let mut after = None;
    loop {
        after = state
            .run_write(async |w| add_request_reminders(w, after).await)
            .await?;
        if after.is_none() {
            break;
        }
    }
    Ok(())
}

async fn start_core_jobs(
    fixture: &Fixture,
    state: &LibraryState,
    jobs: Vec<Arc<dyn lorebay_jobs::Job>>,
) -> anyhow::Result<lorebay_jobs::RunningJobs> {
    let mut parts = Parts::default();
    parts.insert(state.clone());
    parts.insert(lorebay_core::Settings::default());
    let settings = RunnerSettings::builder()
        .parts(Arc::new(parts))
        .database(fixture.runtime.clone())
        .leases(Arc::new(InProcessLeases::default()) as Arc<dyn JobLeases>)
        .roles(vec![ProcessRole::Work])
        .build();
    Ok(JobRunner::start(settings, jobs).await?)
}

async fn reminder_events(
    db: &sea_orm::DatabaseConnection,
) -> anyhow::Result<Vec<lorebay_core::Event>> {
    Ok(read_events(db, Position::START, 1_000)
        .await?
        .into_iter()
        .filter(|event| event.kind == REQUEST_REMINDER_DUE.name)
        .collect())
}

async fn wait_for_reminder_events(
    db: &sea_orm::DatabaseConnection,
    minimum: usize,
) -> anyhow::Result<Vec<lorebay_core::Event>> {
    Ok(
        wait_for_events(db, minimum, |event| event.kind == REQUEST_REMINDER_DUE.name)
            .await?
            .into_iter()
            .filter(|event| event.kind == REQUEST_REMINDER_DUE.name)
            .collect(),
    )
}

struct ExpectedReminder {
    space_id: Option<String>,
    key: Option<String>,
    kind: &'static str,
    blocking: bool,
    waiter: String,
    asker_person: Option<String>,
    asker_agent: Option<String>,
    asker_sponsor: Option<String>,
    occurred_at: DateTime<Utc>,
}

async fn assert_reminder_event(
    fixture: &Fixture,
    event: &lorebay_core::Event,
    expected: ExpectedReminder,
    expected_names: &[&str],
) -> anyhow::Result<()> {
    assert_eq!(event.operation, "AddRequestReminders");
    assert_eq!(event.schema_version, 1);
    assert!(event.actor.is_none());
    assert!(event.states.is_none());
    assert_eq!(event.occurred_at, expected.occurred_at);
    assert_eq!(
        event.refs.space_id.map(|id| id.to_string()),
        expected.space_id
    );
    assert_eq!(
        event.refs.record.as_ref().and_then(|r| r.key.clone()),
        expected.key
    );
    let waiter_id = Uuid::parse_str(&expected.waiter)?;
    assert_eq!(event.recipients, vec![waiter_id]);
    assert_eq!(event.metadata.get("kind"), Some(&json!(expected.kind)));
    assert_eq!(
        event.metadata.get("blocking"),
        Some(&json!(expected.blocking))
    );
    assert_eq!(
        event.metadata.get("asker"),
        Some(&json!(expected.asker_person))
    );
    assert_eq!(
        event.metadata.get("asker_agent"),
        Some(&json!(expected.asker_agent))
    );
    assert_eq!(
        event.metadata.get("asker_sponsor"),
        Some(&json!(expected.asker_sponsor))
    );
    assert_eq!(
        event.metadata.get("waits_on_before"),
        Some(&json!(expected.waiter))
    );
    assert_eq!(
        event.metadata.get("waits_on_after"),
        Some(&json!(expected.waiter))
    );
    assert!(!event.metadata.contains_key("before"));
    assert!(!event.metadata.contains_key("after"));
    assert!(!event.metadata.contains_key("prompt"));

    assert_reminder_facts(fixture, event.id, waiter_id, expected_names).await
}

async fn assert_reminder_facts(
    fixture: &Fixture,
    event_id: Uuid,
    waiter_id: Uuid,
    expected_names: &[&str],
) -> anyhow::Result<()> {
    let facts = moment_facts(
        &fixture.database,
        &FactsReader::Recipient {
            account_id: waiter_id,
            person_ids: vec![waiter_id],
        },
        &[event_id],
    )
    .await?;
    let kept: BTreeSet<&str> = facts
        .get(&event_id)
        .context("kept moment facts")?
        .values()
        .map(String::as_str)
        .collect();
    for name in expected_names {
        assert!(kept.contains(name), "missing kept name {name} in {kept:?}");
    }
    Ok(())
}

async fn create_unassigned_proposal(fixture: &Fixture) -> anyhow::Result<String> {
    let charlie = person(fixture, "charlie").await?;
    let dave = person(fixture, "dave").await?;
    let space = create_space_as_owner(
        &fixture.state,
        &charlie,
        NewSpace::new("Ownerless".into(), None)?,
    )
    .await?;
    add_space_member(
        &fixture.state,
        &charlie,
        &space.slug,
        "dave",
        SpaceRole::Contributor,
    )
    .await?;
    fixture
        .state
        .run_write(async |w| remove_person(w, &fixture.person.tenant_id, &charlie.person_id).await)
        .await?;
    let submitted = fixture
        .state
        .run_write(async |w| {
            submit_person_request(
                w,
                &dave,
                PersonRequestSource::Space(&space.slug),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "Ownerless guide".into(),
                        None,
                        "Summary".into(),
                        "Content".into(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await?;
    assert!(submitted.person_request.details.waits_on.is_none());
    Ok(submitted.person_request.details.id)
}

async fn ask_q(
    state: &LibraryState,
    asker: &Caller,
    space: &str,
    body: Value,
) -> Result<AskedRequest, PersonRequestError> {
    let input: AskQuestion = serde_json::from_value(body).unwrap();
    state
        .run_write(async |w| ask_question(w, asker, space, input).await)
        .await
}

async fn ask_host(
    state: &LibraryState,
    asker: &Caller,
    to: &Caller,
    space: Option<&str>,
) -> Result<AskedRequest, PersonRequestError> {
    let input = AskHostRequest {
        kind: "ref.vendor_check".into(),
        space: space.map(str::to_owned),
        to: to.person_id.clone(),
        target: Some(AskHostTarget {
            kind: "vendor".into(),
            id: "vendor-42".into(),
            title: "Vendor 42".into(),
        }),
        words: HostRequestWords::Approval {
            action: "Use vendor".into(),
            values: Vec::new(),
            meanwhile: None,
        },
        task_id: None,
        blocking: None,
    };
    state
        .run_write(async |w| ask_request(w, asker, input).await)
        .await
}
