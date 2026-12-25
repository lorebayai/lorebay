use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Context;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AskHostRequest, AskQuestion, AskedRequest, Caller, FactsReader, HostRequestKind,
    HostRequestWords, HostTarget, KindDecision, KindOperation, LibraryState, NewKnowledgeEntry,
    NewSpace, NewTenant, OrgRole, PersonDetails, PersonRequestContent, PersonRequestError,
    PersonRequestSource, PersonRequestTarget, Position, REQUEST_REMINDER_DUE,
    REQUEST_REMINDERS_LEASE, RequestAnswer, RequestApproval, RequestForm, RequestKinds, SpaceRole,
    TenantDetails, TenantKind, add_person, add_request_reminders, add_space_member, answer_request,
    approve_request, approve_request_in_namespace, ask_approval, ask_question, ask_request,
    create_space_as_owner, create_tenant, delete_tenant, moment_facts, read_events,
    read_person_request, record_request_opening_if_needed, remove_person, submit_person_request,
    withdraw_person_request,
};
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, LeaseKey, ProcessRole, RunMode, RunnerSettings,
};
use lorebay_messages::message;
use lorebay_types::{Clock, Parts, unix_millis};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::events::{WAIT, eventually};
use super::super::helpers::{
    Fixture, Gates, OTHER_TENANT_ID, Pause, Records, SPACE, browser, change_space_member_role,
    messages, wait_for_events, with_postgres, with_sqlite,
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
    ) -> BoxFuture<'a, anyhow::Result<Uuid>> {
        Box::pin(async move { Ok(ask.sponsor) })
    }
}

#[tokio::test]
async fn add_request_reminders_records_once_for_space_and_spaceless_requests() {
    with_postgres(async |fixture| records_once(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| records_once(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn add_request_reminders_skips_resolved_withdrawn_and_expired_hold_requests() {
    with_postgres(async |fixture| skips_ineligible(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| skips_ineligible(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn add_request_reminders_uses_typical_wait_fallback_and_90_day_median() {
    with_postgres(async |fixture| typical_wait(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| typical_wait(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn add_request_reminders_emits_once_under_concurrent_runs() {
    with_postgres(async |fixture| concurrent_runs(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn add_request_reminders_skips_request_its_person_opened() {
    with_postgres(async |fixture| skips_opened(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| skips_opened(fixture).await.unwrap()).await;
}

#[expect(
    clippy::too_many_lines,
    reason = "single scenario verifies threshold, floor override, payload, moment facts, and idempotency"
)]
async fn records_once(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let unassigned_id = create_unassigned_proposal(fixture).await?;

    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);
    let custom_floor = clock_state(fixture, &clock, Some(Duration::from_secs(6 * 3600)));

    let task = fixture.task("Blocked question").await;
    let q_blocking = ask_q(
        &state,
        &fixture.agent,
        SPACE,
        json!({"to": bob.person_id, "question": "Which port?", "task_id": task.task_id, "wait": true}),
    )
    .await?;
    let q_plain = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Which color?"}),
    )
    .await?;
    let proposal = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "Guide".into(),
                        None,
                        "Summary".into(),
                        "Content".into(),
                    )?,
                    rationale: Some("Need review".into()),
                },
            )
            .await
        })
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
    let host_at = DateTime::<Utc>::from_timestamp_millis(unix_millis(clock.now())?).unwrap();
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
            .is_ok_and(|events| events.len() == 4)
    })
    .await;
    runner.stop().await;
    assert!(emitted, "expected 4 reminder_due events");

    let events = reminder_events(&fixture.database).await?;
    let expected_at = DateTime::<Utc>::from_timestamp_millis(unix_millis(clock.now())?).unwrap();
    let by_id: BTreeMap<String, _> = events
        .into_iter()
        .map(|event| (event.refs.record.as_ref().unwrap().id.to_string(), event))
        .collect();
    assert!(!by_id.contains_key(&unassigned_id));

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
        &by_id[&q_blocking.request.details.id],
        ExpectedReminder {
            space_id: Some(team_id.clone()),
            key: q_blocking.request.details.key.clone(),
            kind: "question",
            blocking: true,
            waiter: bob.person_id.clone(),
            asker_person: None,
            asker_agent: Some(fixture.agent.agent_id().unwrap().to_string()),
            asker_sponsor: Some(fixture.person.person_id.clone()),
            occurred_at: expected_at,
        },
        &["alice", "Team", "research"],
    )
    .await?;
    assert_reminder_event(
        fixture,
        &by_id[&q_plain.request.details.id],
        ExpectedReminder {
            space_id: Some(team_id.clone()),
            key: q_plain.request.details.key.clone(),
            kind: "question",
            blocking: false,
            waiter: bob.person_id.clone(),
            asker_person: Some(fixture.person.person_id.clone()),
            asker_agent: None,
            asker_sponsor: None,
            occurred_at: expected_at,
        },
        &["alice", "Team"],
    )
    .await?;
    assert_reminder_event(
        fixture,
        &by_id[&proposal.person_request.details.id],
        ExpectedReminder {
            space_id: Some(team_id),
            key: proposal.person_request.details.key.clone(),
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
    .await?;
    assert_reminder_event(
        fixture,
        &by_id[&host_req.request.details.id],
        ExpectedReminder {
            space_id: None,
            key: None,
            kind: "approval",
            blocking: true,
            waiter: bob.person_id.clone(),
            asker_person: Some(fixture.person.person_id.clone()),
            asker_agent: None,
            asker_sponsor: None,
            occurred_at: host_at,
        },
        &["alice", "Team"],
    )
    .await?;

    clock.advance(4 * 3600);
    run_reminders_cursor(&state).await?;
    assert_eq!(reminder_events(&fixture.database).await?.len(), 4);
    Ok(())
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

async fn skips_ineligible(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);

    let resolved = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Answered?"}),
    )
    .await?;
    let answer_input: RequestAnswer = serde_json::from_value(json!({"text": "Yes"})).unwrap();
    state
        .run_write(async |w| {
            answer_request(w, &bob, SPACE, &resolved.request.details.id, answer_input).await
        })
        .await?;

    let withdrawn = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Withdrawn?"}),
    )
    .await?;
    state
        .run_write(async |w| {
            withdraw_person_request(
                w,
                &fixture.person,
                PersonRequestTarget::Space {
                    space: SPACE,
                    request: &withdrawn.request.details.id,
                },
                None,
            )
            .await
        })
        .await?;

    let held = create_held_question(&state, &fixture.person, &bob).await?;
    super::questions::backdate(fixture, &held).await?;
    create_deleted_tenant_request(fixture, &state).await?;

    let control = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Still waiting?"}),
    )
    .await?;

    clock.advance(4 * 3600 + 1);
    run_reminders_cursor(&state).await?;

    let events = wait_for_reminder_events(&fixture.database, 1).await?;
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].refs.record.as_ref().unwrap().id.to_string(),
        control.request.details.id
    );
    Ok(())
}

async fn create_held_question(
    state: &LibraryState,
    asker: &Caller,
    bob: &Caller,
) -> anyhow::Result<String> {
    let held = ask_q(
        state,
        asker,
        SPACE,
        json!({"to": bob.person_id, "question": "Pick?", "options": [{"label": "A"}]}),
    )
    .await?;
    let opt =
        serde_json::to_value(held.request.details.words.as_ref().unwrap())?["options"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
    let web_bob = Caller {
        channel: Some(ActorChannel::Web),
        ..bob.clone()
    };
    let hold_input: RequestAnswer =
        serde_json::from_value(json!({"option": opt, "hold": true})).unwrap();
    state
        .run_write(async |w| {
            answer_request(w, &web_bob, SPACE, &held.request.details.id, hold_input).await
        })
        .await?;
    Ok(held.request.details.id)
}

#[expect(
    clippy::too_many_lines,
    reason = "single scenario walks <10 fallback, >=10 5h median, per-kind isolation, >90d window expiry, and spaceless scope"
)]
async fn typical_wait(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);

    for index in 0..9 {
        resolve_question_after(&state, (&fixture.person, &bob), &clock, 5 * 3600, index).await?;
    }
    for index in 0..2 {
        let q = ask_q(
            &state,
            &fixture.person,
            SPACE,
            json!({"to": bob.person_id, "question": format!("Withdrawn {index}")}),
        )
        .await?;
        clock.advance(5 * 3600);
        state
            .run_write(async |w| {
                withdraw_person_request(
                    w,
                    &fixture.person,
                    PersonRequestTarget::Space {
                        space: SPACE,
                        request: &q.request.details.id,
                    },
                    None,
                )
                .await
            })
            .await?;
    }

    let q_fallback = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Fallback check"}),
    )
    .await?;
    clock.advance(4 * 3600 + 1);
    run_reminders_cursor(&state).await?;
    let ids = wait_for_reminded_ids(&fixture.database, 1).await?;
    assert_eq!(ids, BTreeSet::from([q_fallback.request.details.id.clone()]));

    resolve_question_after(&state, (&fixture.person, &bob), &clock, 5 * 3600, 9).await?;
    for _ in 0..10 {
        let a = ask_a(&state, &fixture.agent, &bob).await?;
        clock.advance(3600);
        state
            .run_write(async |w| {
                approve_request(
                    w,
                    &browser(&bob),
                    SPACE,
                    &a.request.details.id,
                    RequestApproval::default(),
                )
                .await
            })
            .await?;
    }

    let q_median = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Median check"}),
    )
    .await?;
    let a_fast = ask_a(&state, &fixture.agent, &bob).await?;

    clock.advance(4 * 3600 + 1);
    run_reminders_cursor(&state).await?;
    let ids = wait_for_reminded_ids(&fixture.database, 2).await?;
    assert!(ids.contains(&a_fast.request.details.id));
    assert!(!ids.contains(&q_median.request.details.id));

    clock.advance(6 * 3600);
    run_reminders_cursor(&state).await?;
    let ids = wait_for_reminded_ids(&fixture.database, 3).await?;
    assert!(ids.contains(&q_median.request.details.id));

    clock.advance(91 * 86_400);
    let q_window = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Window expired check"}),
    )
    .await?;
    clock.advance(4 * 3600 + 1);
    run_reminders_cursor(&state).await?;
    let ids = wait_for_reminded_ids(&fixture.database, 4).await?;
    assert!(ids.contains(&q_window.request.details.id));

    for _ in 0..10 {
        let h = ask_host(&state, &fixture.person, &bob, None).await?;
        clock.advance(5 * 3600);
        state
            .run_write(async |w| {
                approve_request_in_namespace(
                    w,
                    &browser(&bob),
                    &h.request.details.id,
                    RequestApproval::default(),
                )
                .await
            })
            .await?;
    }

    let host_spaceless = ask_host(&state, &fixture.person, &bob, None).await?;
    let host_in_space = ask_host(&state, &fixture.person, &bob, Some(SPACE)).await?;
    clock.advance(4 * 3600 + 1);
    run_reminders_cursor(&state).await?;
    let ids = wait_for_reminded_ids(&fixture.database, 5).await?;
    assert!(ids.contains(&host_in_space.request.details.id));
    assert!(!ids.contains(&host_spaceless.request.details.id));

    clock.advance(6 * 3600);
    run_reminders_cursor(&state).await?;
    let ids = wait_for_reminded_ids(&fixture.database, 6).await?;
    assert!(ids.contains(&host_spaceless.request.details.id));
    Ok(())
}

async fn concurrent_runs(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = clock_state(fixture, &clock, None);
    let q = ask_q(
        &state,
        &fixture.person,
        SPACE,
        json!({"to": bob.person_id, "question": "Concurrent?"}),
    )
    .await?;

    clock.advance(4 * 3600 + 1);
    let held = Pause::default();
    let records_first = Records::default();
    let records_second = Records::default();
    let first = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        before_commit: Some(held.gate()),
        records: Some(records_first),
        ..Gates::default()
    });
    let second = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        records: Some(records_second),
        ..Gates::default()
    });

    let runner1 = tokio::spawn(async move {
        first
            .run_write(async |w| add_request_reminders(w, None).await)
            .await
    });
    held.reached().await;

    let skipped = second
        .run_write(async |w| add_request_reminders(w, None).await)
        .await?;
    assert_eq!(skipped, None);

    held.release();
    let first_id = runner1.await??;
    assert_eq!(
        first_id.map(|id| id.to_string()),
        Some(q.request.details.id)
    );

    let after_commit = state
        .run_write(async |w| add_request_reminders(w, None).await)
        .await?;
    assert_eq!(after_commit, None);
    assert_eq!(
        wait_for_reminder_events(&fixture.database, 1).await?.len(),
        1
    );
    Ok(())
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

async fn wait_for_reminded_ids(
    db: &sea_orm::DatabaseConnection,
    minimum: usize,
) -> anyhow::Result<BTreeSet<String>> {
    Ok(wait_for_reminder_events(db, minimum)
        .await?
        .into_iter()
        .map(|event| event.refs.record.unwrap().id.to_string())
        .collect())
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

async fn create_deleted_tenant_request(
    fixture: &Fixture,
    state: &LibraryState,
) -> anyhow::Result<()> {
    let eve = other_tenant_caller(Some(OrgRole::Admin));
    let frank = other_tenant_caller(None);
    state
        .run_write(async |w| {
            create_tenant(
                w,
                Some(&eve),
                NewTenant::builder()
                    .kind(TenantKind::Org)
                    .creator_account_id(None)
                    .id(OTHER_TENANT_ID.to_owned())
                    .details(TenantDetails::new(
                        "Other".into(),
                        "other-org".to_owned().try_into()?,
                    )?)
                    .creator_person_id(eve.person_id.clone())
                    .build(),
            )
            .await
        })
        .await?;
    add_other_tenant_person(state, &eve.person_id, "eve", "Eve").await?;
    add_other_tenant_person(state, &frank.person_id, "frank", "Frank").await?;
    ask_host(state, &eve, &frank, None).await?;
    state
        .run_write(async |w| {
            delete_tenant(w, None, OTHER_TENANT_ID, TenantKind::Org, &fixture.registry).await
        })
        .await?;
    Ok(())
}

fn other_tenant_caller(org_role: Option<OrgRole>) -> Caller {
    Caller::builder()
        .person_id(Uuid::now_v7().to_string())
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_id(OTHER_TENANT_ID.to_owned())
        .tenant_kind(TenantKind::Org)
        .org_role(org_role)
        .build()
}

async fn add_other_tenant_person(
    state: &LibraryState,
    person_id: &str,
    username: &str,
    name: &str,
) -> anyhow::Result<()> {
    state
        .run_write(async |w| {
            add_person(
                w,
                OTHER_TENANT_ID,
                TenantKind::Org,
                person_id,
                PersonDetails::new(username.to_owned(), name.to_owned())?,
            )
            .await
        })
        .await?;
    Ok(())
}

async fn resolve_question_after(
    state: &LibraryState,
    (asker, to): (&Caller, &Caller),
    clock: &StepClock,
    wait_seconds: u64,
    index: usize,
) -> anyhow::Result<()> {
    let asked = ask_q(
        state,
        asker,
        SPACE,
        json!({"to": to.person_id, "question": format!("Q {index}")}),
    )
    .await?;
    clock.advance(wait_seconds);
    let input: RequestAnswer = serde_json::from_value(json!({"text": "Done"})).unwrap();
    state
        .run_write(async |w| answer_request(w, to, SPACE, &asked.request.details.id, input).await)
        .await?;
    Ok(())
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

async fn ask_a(
    state: &LibraryState,
    asker: &Caller,
    to: &Caller,
) -> Result<AskedRequest, PersonRequestError> {
    let input = serde_json::from_value(json!({"to": to.person_id, "action": "Deploy"})).unwrap();
    state
        .run_write(async |w| ask_approval(w, asker, SPACE, input).await)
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
        target: Some(HostTarget {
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
