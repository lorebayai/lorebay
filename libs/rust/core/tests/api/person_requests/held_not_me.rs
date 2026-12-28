use std::sync::Arc;

use chrono::{DateTime, Duration, Timelike, Utc};
use lorebay_core::{
    ActorChannel, AgentListFactsRequest, AgentListItemFacts, AskQuestion, AskedRequest, Caller,
    CancelTaskInput, CreatedTask, Event, KnowledgeChanges, KnowledgeTarget, LibraryState,
    NewCheckpoint, NewKnowledgeEntry, NotMeRead, OfferTask, PageArgument, PageOptions,
    PersonRequest, PersonRequestContent, PersonRequestError, PersonRequestSource,
    PersonRequestStatus, PersonRequestTarget, RequestAnswer, RequestApproval, RequestDecline,
    ReturnTaskInput, SpaceError, SpaceRole, TaskCancelCode, TaskCancelReason, TaskChanges,
    TaskEnding, TaskFinishInput, TaskOutlineContent, TaskOutlineInput, TaskReason, TaskResultDraft,
    TaskResultInput, TaskState, TaskTarget, TaskTitle, VersionedKnowledgeTarget,
    WaitingRequestFilters, add_checkpoint, answer_request, approval_words, approve_person_request,
    approve_request, archive_space, ask_question, cancel_task, change_agent_member_role,
    change_quiet_flags, change_task, claim_task, count_waiting_requests, create_knowledge_entry,
    decline_request, delete_knowledge_entry, delete_task, finish_task, list_agent_waiting_requests,
    list_arrivals, list_waiting_requests, load_agent_list_facts, not_me_request, offer_task,
    read_knowledge_entry, read_not_me_states, read_person_request, read_submitted_person_requests,
    read_task_by_id, read_task_outline, record_request_pickup, reject_person_request, return_task,
    rule_knowledge, submit_person_request, submit_person_requests, withdraw_person_request,
};
use lorebay_http::PageSizes;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::helpers::{
    Fixture, Gates, SPACE, change_space_member_role, new_task, wait_for_events, with_postgres,
    with_sqlite,
};
use super::control_changes::{self, ask_on, assert_resolved};
use super::relays::{decision, relay_state, setup};
use super::{questions, writes};
use crate::agent_file_stores::support::FixedClock;

const QUOTE: &str = "Go East.";

struct Relayed {
    state: LibraryState,
    agent: Caller,
    web: Caller,
    id: String,
    decision: Uuid,
}

fn web(person: &Caller) -> Caller {
    Caller {
        channel: Some(ActorChannel::Web),
        ..person.clone()
    }
}

async fn member(fixture: &Fixture, name: &str, role: SpaceRole) -> Caller {
    let caller = writes::person(fixture, name).await.unwrap();
    writes::member(fixture, name, role).await.unwrap();
    web(&caller)
}

async fn relay_answer(state: &LibraryState, agent: &Caller, id: &str) {
    let input = RequestAnswer {
        text: Some("East".into()),
        quote: Some(QUOTE.into()),
        ..RequestAnswer::default()
    };
    state
        .run_write(async |write| answer_request(write, agent, SPACE, id, input).await)
        .await
        .unwrap();
}

async fn relayed_answer(fixture: &Fixture, blocking: bool) -> Relayed {
    let (state, agent) = setup(fixture).await;
    let web = web(&fixture.person);
    let asked = if blocking {
        questions::hold_question(fixture, &web).await
    } else {
        let body = json!({"question":"Which way?"});
        questions::question(fixture, &fixture.agent, &web, body).await
    };
    let id = asked.unwrap().request.details.id.clone();
    relay_answer(&state, &agent, &id).await;
    let decision = decision(fixture, &id).await;
    Relayed {
        state,
        agent,
        web,
        id,
        decision,
    }
}

async fn not_me(
    state: &LibraryState,
    caller: &Caller,
    id: &str,
    input: Value,
) -> Result<PersonRequest, PersonRequestError> {
    let input = serde_json::from_value(input).unwrap();
    state
        .run_write(async |write| {
            not_me_request(write, caller, PersonRequestTarget::Id(id), input).await
        })
        .await
        .map(|decided| decided.request)
}

async fn hold(relayed: &Relayed) {
    let input = json!({"decision":relayed.decision,"hold":true});
    not_me(&relayed.state, &relayed.web, &relayed.id, input)
        .await
        .unwrap();
}

async fn read(state: &LibraryState, caller: &Caller, id: &str) -> Value {
    let request = read_person_request(state, caller, SPACE, id).await.unwrap();
    serde_json::to_value(request).unwrap()
}

/// Waits for them: Postgres can show a commit late while other tests write.
async fn events(fixture: &Fixture, kind: &str, count: usize) -> Vec<Event> {
    let matches = |event: &Event| event.kind == kind;
    let recorded: Vec<_> = wait_for_events(&fixture.database, count, matches)
        .await
        .unwrap()
        .into_iter()
        .filter(matches)
        .collect();
    assert_eq!(recorded.len(), count);
    recorded
}

/// Runs the hold job until it has recorded `voided` decisions in all.
async fn settle(fixture: &Fixture, state: &LibraryState, voided: usize) {
    let jobs = questions::settlement_job_with(fixture, state.clone())
        .await
        .unwrap();
    wait_for_events(&fixture.database, voided, |event| {
        event.kind == "request.decision_voided"
    })
    .await
    .unwrap();
    jobs.stop().await;
}

async fn not_me_state(fixture: &Fixture, id: &str, decision: Uuid) -> Option<String> {
    let target = lorebay_core::DecisionTarget::Request {
        request_id: Uuid::parse_str(id).unwrap(),
        decision_id: decision,
    };
    let tenant = Uuid::parse_str(&fixture.person.tenant_id).unwrap();
    let reader = Uuid::parse_str(fixture.person.person_id()).unwrap();
    let settings = fixture.state.settings();
    let states = read_not_me_states(&fixture.database, tenant, reader, &[target], settings)
        .await
        .unwrap();
    match &states[&target] {
        NotMeRead::State(state) => Some(state.state.clone()),
        _ => None,
    }
}

#[tokio::test]
async fn held_not_me_counts_down_then_voids_at_its_deadline() {
    with_sqlite(async |fixture, _| counts_down(fixture).await).await;
    with_postgres(counts_down).await;
}

async fn counts_down(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    let dana = member(fixture, "dana", SpaceRole::Owner).await;
    hold(&relayed).await;
    let held = read(state, web, id).await;
    assert_eq!(held["hold"]["kind"], "not_me");
    assert_eq!(held["hold"]["decision"], json!(relayed.decision));
    assert_eq!(held["hold"]["state"], "held");
    assert_eq!(held["resolution"]["not_me"]["state"], "held");
    for other in [&dana, &relayed.agent] {
        let seen = read(state, other, id).await;
        assert_eq!(seen["state"], "resolved");
        assert_eq!(seen["hold"], Value::Null);
        assert_eq!(seen["resolution"]["not_me"], Value::Null);
    }
    let recorded = events(fixture, "request.held", 1).await;
    assert!(recorded[0].recipients.is_empty());
    let deadline = questions::backdate(fixture, id).await.unwrap();
    assert_reopened_for_sam(fixture, &relayed).await;
    settle(fixture, state, 1).await;
    let voided = events(fixture, "request.decision_voided", 1).await;
    assert_eq!(voided[0].occurred_at, deadline);
    let actor = voided[0].actor.as_ref().unwrap();
    assert_eq!(actor.person_id.to_string(), web.person_id);
}

async fn assert_reopened_for_sam(fixture: &Fixture, relayed: &Relayed) {
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    let current = read(state, web, id).await;
    assert_eq!(current["state"], "open");
    assert_eq!(current["waits_on"]["id"], json!(web.person_id));
    assert_eq!(current["decided_by"], Value::Null);
    assert_eq!(current["decided_at"], Value::Null);
    let counts = count_waiting_requests(state, web).await.unwrap();
    assert_eq!(counts.values().sum::<u64>(), 1);
    let options = PageOptions::new(None, None, PageSizes::default()).unwrap();
    let filters = WaitingRequestFilters::default();
    let mine = list_waiting_requests(state, web, options, filters, None)
        .await
        .unwrap();
    assert!(serde_json::to_string(&mine).unwrap().contains(id.as_str()));
    let options = PageOptions::new(None, None, PageSizes::default()).unwrap();
    let filters = WaitingRequestFilters::default();
    let agents = list_agent_waiting_requests(state, &fixture.agent, options, filters)
        .await
        .unwrap();
    assert!(
        serde_json::to_string(&agents)
            .unwrap()
            .contains(id.as_str())
    );
}

#[tokio::test]
async fn approve_request_leaves_holder_events_unmarked_when_it_takes_back_not_me() {
    with_postgres(async |fixture| takes_back(fixture).await).await;
    with_sqlite(async |fixture, _| takes_back(fixture).await).await;
}

async fn takes_back(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let lee = member(fixture, "lee", SpaceRole::Contributor).await;
    let relayer = Caller {
        agent_sign_in_id: agent.agent_sign_in_id.clone(),
        channel: Some(ActorChannel::Mcp),
        ..fixture.agent_named(&lee, "Lee agent").await
    };
    let body = json!({"question":"Which way?"});
    let asked = questions::question(fixture, &fixture.agent, &lee, body).await;
    let id = asked.unwrap().request.details.id;
    relay_answer(&state, &relayer, &id).await;
    let held = json!({"decision":decision(fixture, &id).await,"hold":true});
    not_me(&state, &lee, &id, held).await.unwrap();
    let removal = ("remove_member", json!({"member":"lee"}));
    let asked = ask_on(&state, &fixture.agent, SPACE, removal).await;
    let approval = asked.unwrap().request.details.id;

    let outcome = control_changes::approve(&state, &web(&fixture.person), &approval).await;
    assert_resolved(&outcome.unwrap());
    let taken_back = events(fixture, "request.hold_taken_back", 1).await;
    let metadata = &taken_back[0].metadata;
    let marked = metadata.contains_key("request") || metadata.contains_key("asked_by");
    assert!(!marked, "{metadata:?}");
}

#[tokio::test]
async fn immediate_not_me_voids_while_held_not_me_counts_down() {
    with_sqlite(async |fixture, _| immediate_over_held(fixture).await).await;
    with_postgres(immediate_over_held).await;
}

async fn immediate_over_held(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    hold(&relayed).await;
    let again = json!({"decision":relayed.decision,"hold":true});
    let error = not_me(state, web, id, again).await.unwrap_err();
    assert_eq!(error.code(), "validation.failed");
    let input = json!({"decision":relayed.decision});
    let voided = not_me(state, web, id, input).await.unwrap();
    assert_eq!(voided.details.status, PersonRequestStatus::Pending);
    events(fixture, "request.decision_voided", 1).await;
    assert_taken_back(fixture, 1, &relayed).await;
}

#[tokio::test]
async fn held_not_me_on_blocking_question_puts_task_back_to_waiting_at_deadline() {
    with_sqlite(async |fixture, _| blocks_again(fixture).await).await;
    with_postgres(blocks_again).await;
}

async fn blocks_again(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, true).await;
    let asked = read(&relayed.state, &relayed.web, &relayed.id).await;
    let task_id = asked["task"]["task_id"].as_str().unwrap();
    let task = async || {
        read_task_by_id(&fixture.state, &fixture.agent, task_id, None)
            .await
            .unwrap()
            .task
    };
    assert_eq!(task().await.state.as_str(), "working");
    hold(&relayed).await;
    let deadline = questions::backdate(fixture, &relayed.id).await.unwrap();
    assert_eq!(task().await.state.as_str(), "waiting");
    settle(fixture, &relayed.state, 1).await;
    let waiting = task().await;
    assert_eq!(waiting.state.as_str(), "waiting");
    assert_eq!(waiting.state_changed_at, deadline.timestamp_millis());
    assert_eq!(
        waiting.state_changed_by.as_deref(),
        asked["resolution"]["by"]["name"].as_str()
    );
}

#[tokio::test]
async fn reopened_question_does_not_displace_the_longer_wait() {
    with_sqlite(async |fixture, _| longest_wait(fixture).await).await;
    with_postgres(longest_wait).await;
}

async fn longest_wait(fixture: &Fixture) {
    fixture.space().await;
    let reviewer = member(fixture, "dana", SpaceRole::Contributor).await;
    let reader = member(fixture, "lee", SpaceRole::Contributor).await;
    let now = Utc::now();
    let (state, relay) = relay_state(
        fixture,
        Gates {
            clock: Some(Arc::new(FixedClock((now - Duration::minutes(3)).into()))),
            ..Gates::default()
        },
    );
    let ask = async |state: &LibraryState, to: &Caller, title: &str| {
        let task = new_task(state, &fixture.agent, title).await;
        let input: AskQuestion = serde_json::from_value(json!({
            "task_id": task.task_id, "wait": true, "question": "Ready for review?", "to": to.person_id
        })).unwrap();
        let asked = state
            .run_write(async |w| ask_question(w, &fixture.agent, SPACE, input).await)
            .await
            .unwrap();
        (task.key, asked.request.details.id)
    };
    let (_, id) = ask(&state, &fixture.person, "Review the ledger").await;
    relay_answer(&state, &relay, &id).await;
    let relayed = Relayed {
        state,
        agent: relay,
        web: web(&fixture.person),
        decision: decision(fixture, &id).await,
        id,
    };
    let state = fixture.state_with(Gates {
        clock: Some(Arc::new(FixedClock((now - Duration::minutes(2)).into()))),
        ..Gates::default()
    });
    let (longer, _) = ask(&state, &reviewer, "Review the report").await;
    hold(&relayed).await;
    questions::set_pick_deadline(fixture, &relayed.id, now - Duration::minutes(1))
        .await
        .unwrap();

    let status = roster_facts(fixture, &reader).await;
    assert_eq!(status.waiting_on_id.as_deref(), Some(reviewer.person_id()));
    assert_eq!(status.tasks.current.as_ref().unwrap().key, longer);
}

async fn roster_facts(fixture: &Fixture, reader: &Caller) -> AgentListItemFacts {
    let agent = fixture.agent.agent_id().unwrap();
    let request = AgentListFactsRequest {
        agent_ids: vec![agent],
        ..Default::default()
    };
    let (_, mut facts) = load_agent_list_facts(&fixture.state, reader, async |_, _| {
        Ok::<_, anyhow::Error>(((), request))
    })
    .await
    .unwrap();
    facts.agents.remove(&agent).unwrap()
}

#[tokio::test]
async fn held_pick_gap_restarts_wait_before_and_after_settlement() {
    let scenario =
        async |fixture: &Fixture| wait_across_pick(fixture, PickOrder::BeforeReopening).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
    with_postgres(scenario).await;
}

#[tokio::test]
async fn held_pick_overlap_keeps_wait_start_before_and_after_settlement() {
    let scenario =
        async |fixture: &Fixture| wait_across_pick(fixture, PickOrder::AfterReopening).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
    with_postgres(scenario).await;
}

enum PickOrder {
    AfterReopening,
    BeforeReopening,
}

async fn ask_blocking(
    state: &LibraryState,
    asker: &Caller,
    reader: &Caller,
    task: &CreatedTask,
) -> AskedRequest {
    let input = serde_json::from_value::<AskQuestion>(json!({
        "task_id": task.task_id, "wait": true, "to": reader.person_id,
        "question": "Which direction?", "options": [{"label": "East"}, {"label": "West"}]
    }))
    .unwrap();
    state
        .run_write(async |w| ask_question(w, asker, SPACE, input).await)
        .await
        .unwrap()
}

async fn wait_across_pick(fixture: &Fixture, order: PickOrder) {
    fixture.space().await;
    let bob = member(fixture, "bob", SpaceRole::Contributor).await;
    let reader = member(fixture, "lee", SpaceRole::Contributor).await;
    let now = Utc::now();
    let start = now - Duration::minutes(4);
    let (state, agent) = relay_state(fixture, fixed_at(start));
    let task = new_task(&state, &fixture.agent, "Choose a route").await;
    let picked = ask_blocking(&state, &fixture.agent, &bob, &task).await;
    let asked = ask_blocking(&state, &fixture.agent, &fixture.person, &task).await;
    let id = asked.request.details.id;
    relay_answer(&state, &agent, &id).await;
    let relayed = Relayed {
        state,
        agent,
        web: web(&fixture.person),
        decision: decision(fixture, &id).await,
        id,
    };
    hold(&relayed).await;
    let words = serde_json::to_value(picked.request.details.words.unwrap()).unwrap();
    let picked_id = picked.request.details.id;
    questions::answer(
        fixture,
        &bob,
        &picked_id,
        json!({
            "option": words["options"][0]["id"], "hold": true
        }),
    )
    .await
    .unwrap();
    let later = fixture.state_with(fixed_at(now - Duration::minutes(3)));
    let comparison = new_task(&later, &fixture.agent, "Review the report").await;
    ask_blocking(&later, &fixture.agent, &bob, &comparison).await;

    let reopened = now - Duration::minutes(2);
    let (pick, expected_key, expected_start) = match order {
        PickOrder::BeforeReopening => (reopened - Duration::seconds(1), &comparison.key, reopened),
        PickOrder::AfterReopening => (reopened + Duration::seconds(1), &task.key, start),
    };
    questions::set_pick_deadline(fixture, &picked_id, pick)
        .await
        .unwrap();
    questions::set_pick_deadline(fixture, &relayed.id, reopened)
        .await
        .unwrap();
    let status = roster_facts(fixture, &reader).await;
    assert_eq!(&status.tasks.current.unwrap().key, expected_key);
    settle_pick_and_void(fixture, &relayed.state).await;
    assert_eq!(
        fixture.read(&task).await.task.state_changed_at,
        expected_start.timestamp_millis()
    );
}

async fn settle_pick_and_void(fixture: &Fixture, state: &LibraryState) {
    let jobs = questions::settlement_job_with(fixture, state.clone())
        .await
        .unwrap();
    events(fixture, "request.resolved", 2).await;
    events(fixture, "request.decision_voided", 1).await;
    jobs.stop().await;
}

fn fixed_at(at: DateTime<Utc>) -> Gates {
    Gates {
        clock: Some(Arc::new(FixedClock(at.into()))),
        ..Gates::default()
    }
}

#[tokio::test]
async fn agent_write_settles_due_not_me_as_holder_at_deadline() {
    with_sqlite(async |fixture, _| task_moves_first(fixture, TaskWriter::Agent).await).await;
    with_postgres(async |fixture| task_moves_first(fixture, TaskWriter::Agent).await).await;
    with_sqlite(async |fixture, _| {
        planned_claim_waits_from_claim(fixture, TaskWriter::Agent).await
    })
    .await;
    with_postgres(async |fixture| planned_claim_waits_from_claim(fixture, TaskWriter::Agent).await)
        .await;
}

#[tokio::test]
async fn task_job_settles_due_not_me_as_holder_at_deadline() {
    with_sqlite(async |fixture, _| task_moves_first(fixture, TaskWriter::Job).await).await;
    with_postgres(async |fixture| task_moves_first(fixture, TaskWriter::Job).await).await;
    with_sqlite(async |fixture, _| planned_claim_waits_from_claim(fixture, TaskWriter::Job).await)
        .await;
    with_postgres(async |fixture| planned_claim_waits_from_claim(fixture, TaskWriter::Job).await)
        .await;
}

#[derive(Clone, Copy)]
enum TaskWriter {
    Agent,
    Job,
}

async fn planned_claim_waits_from_claim(fixture: &Fixture, writer: TaskWriter) {
    let relayed = relayed_answer(fixture, true).await;
    let asked = read(&relayed.state, &relayed.web, &relayed.id).await;
    let task_id = asked["task"]["task_id"].as_str().unwrap();
    hold(&relayed).await;
    let sam = member(fixture, "sam", SpaceRole::Contributor).await;
    let offer = OfferTask::builder()
        .task_id(lorebay_types::Secret::from(task_id.to_owned()))
        .to(sam.person_id.clone())
        .note(None)
        .build();
    relayed
        .state
        .run_write(async |w| offer_task(w, &fixture.agent, SPACE, offer).await)
        .await
        .unwrap();
    let deadline = questions::backdate(fixture, &relayed.id).await.unwrap();
    if matches!(writer, TaskWriter::Job) {
        relayed
            .state
            .run_write(async |write| change_quiet_flags(write, None).await)
            .await
            .unwrap();
        let planned = read_task_by_id(&fixture.state, &fixture.agent, task_id, None)
            .await
            .unwrap()
            .task;
        assert_eq!(planned.state, TaskState::Planned);
    }
    let claimed = relayed
        .state
        .run_write(async |w| {
            let target = TaskTarget {
                path_space: None,
                task_id,
            };
            claim_task(w, &fixture.agent, target).await
        })
        .await
        .unwrap();
    assert_eq!(claimed.task.state, TaskState::Waiting);
    assert!(
        claimed.task.state_changed_at > deadline.timestamp_millis(),
        "expected wait to date from claim, not deadline {}",
        deadline.timestamp_millis()
    );
    let voided = events(fixture, "request.decision_voided", 1).await;
    assert_eq!(voided[0].occurred_at, deadline);
}

async fn task_moves_first(fixture: &Fixture, writer: TaskWriter) {
    let relayed = relayed_answer(fixture, true).await;
    let asked = read(&relayed.state, &relayed.web, &relayed.id).await;
    let task_id = asked["task"]["task_id"].as_str().unwrap();
    hold(&relayed).await;
    let deadline = questions::backdate(fixture, &relayed.id).await.unwrap();
    let moved = match writer {
        TaskWriter::Agent => checkpoint(&relayed.state, &fixture.agent, task_id).await,
        TaskWriter::Job => relayed
            .state
            .run_write(async |write| change_quiet_flags(write, None).await)
            .await
            .map(drop),
    };
    moved.unwrap();
    let waiting = read_task_by_id(&fixture.state, &fixture.agent, task_id, None)
        .await
        .unwrap()
        .task;
    assert_eq!(waiting.state_changed_at, deadline.timestamp_millis());
    assert_eq!(
        waiting.state_changed_by.as_deref(),
        asked["resolution"]["by"]["name"].as_str()
    );
    events(fixture, "request.decision_voided", 1).await;
}

async fn checkpoint(state: &LibraryState, agent: &Caller, task_id: &str) -> anyhow::Result<()> {
    let target = TaskTarget {
        path_space: None,
        task_id,
    };
    let checkpoint = NewCheckpoint {
        spend: None,
        headline: "Still here".to_owned().try_into()?,
        body: None,
        steps: None,
        result: None,
    };
    state
        .run_write(async |write| add_checkpoint(write, agent, target, checkpoint).await)
        .await?;
    Ok(())
}

#[tokio::test]
async fn not_me_clears_pickup_so_next_answer_records_its_own() {
    with_sqlite(async |fixture, _| pickup_after_not_me(fixture).await).await;
    with_postgres(pickup_after_not_me).await;
}

async fn pickup_after_not_me(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    let pick_up = async || {
        state
            .run_write(async |write| record_request_pickup(write, &fixture.agent, id).await)
            .await
            .unwrap()
    };
    assert!(pick_up().await.is_some());
    let input = json!({"decision":relayed.decision});
    not_me(state, web, id, input).await.unwrap();
    let receipts = read(state, web, id).await["receipts"].clone();
    assert_eq!(receipts["picked_up_at"], Value::Null);
    let input = RequestAnswer {
        text: Some("East".into()),
        ..RequestAnswer::default()
    };
    state
        .run_write(async |write| answer_request(write, web, SPACE, id, input).await)
        .await
        .unwrap();
    let answered = read(state, web, id).await;
    assert_eq!(answered["receipts"]["picked_up_at"], Value::Null);
    assert!(pick_up().await.is_some());
}

#[tokio::test]
async fn deleted_task_keeps_not_me_closed_on_its_relayed_question() {
    with_sqlite(async |fixture, _| not_me_after_deleted_task(fixture).await).await;
    with_postgres(not_me_after_deleted_task).await;
}

async fn not_me_after_deleted_task(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, true).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    let asked = read(state, web, id).await;
    let target = TaskTarget {
        path_space: None,
        task_id: asked["task"]["task_id"].as_str().unwrap(),
    };
    let reason = TaskCancelReason::Agent {
        code: TaskCancelCode::Stopped,
        words: "Stopped".to_owned().try_into().unwrap(),
        of: None,
    };
    let cancel = CancelTaskInput {
        reason,
        side_effects: None,
        confirm: true,
    };
    state
        .run_write(async |write| cancel_task(write, &fixture.agent, target, cancel).await)
        .await
        .unwrap();
    state
        .run_write(async |write| delete_task(write, web, target).await)
        .await
        .unwrap();
    let current = read(state, web, id).await;
    assert_eq!(current["resolution"]["not_me"], Value::Null);
    let input = json!({"decision":relayed.decision});
    let error = not_me(state, web, id, input).await.unwrap_err();
    assert_eq!(error.code(), "person_request.not_found");
}

/// Finishes the relayed Question's task and returns its ID.
async fn finish_asking_task(fixture: &Fixture, relayed: &Relayed) -> String {
    let asked = read(&relayed.state, &relayed.web, &relayed.id).await;
    let task_id = asked["task"]["task_id"].as_str().unwrap().to_owned();
    let result = TaskResultDraft::builder().headline(Some("Done".to_owned()));
    let done = TaskFinishInput {
        spend: None,
        title: None,
        result: Some(TaskResultInput::try_new(result.build()).unwrap()),
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    };
    relayed
        .state
        .run_write(async |write| finish_task(write, &fixture.agent, asking(&task_id), done).await)
        .await
        .unwrap();
    task_id
}

fn asking(task_id: &str) -> TaskTarget<'_> {
    TaskTarget {
        path_space: None,
        task_id,
    }
}

#[tokio::test]
async fn held_not_me_closes_request_at_deadline_when_its_task_finished() {
    with_sqlite(async |fixture, _| due_after_finish(fixture).await).await;
    with_postgres(due_after_finish).await;
}

async fn due_after_finish(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, true).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    assert_eq!(taken_back(fixture, state, None).await, []);
    hold(&relayed).await;
    let task_id = finish_asking_task(fixture, &relayed).await;
    questions::backdate(fixture, id).await.unwrap();
    assert_eq!(read(state, web, id).await["state"], "withdrawn");
    settle(fixture, state, 1).await;
    assert_eq!(read(state, web, id).await["state"], "withdrawn");
    let struck = not_me_state(fixture, id, relayed.decision).await;
    assert_eq!(struck.as_deref(), Some("voided"));
    assert_eq!(taken_back(fixture, state, None).await.len(), 1);
    let task = read_task_by_id(&fixture.state, &fixture.agent, &task_id, None).await;
    assert_eq!(task.unwrap().task.state, TaskState::Done);
}

#[tokio::test]
async fn not_me_after_task_finished_closes_request_for_its_person_alone() {
    with_sqlite(async |fixture, _| not_me_after_finish(fixture).await).await;
    with_postgres(not_me_after_finish).await;
}

async fn not_me_after_finish(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, true).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    let dana = member(fixture, "dana", SpaceRole::Owner).await;
    finish_asking_task(fixture, &relayed).await;
    let input = json!({"decision":relayed.decision});
    let error = not_me(state, &dana, id, input.clone()).await.unwrap_err();
    assert_eq!(error.code(), "person_request.not_found");
    let closed = not_me(state, web, id, input).await.unwrap();
    assert_eq!(closed.details.status, PersonRequestStatus::Withdrawn);
}

#[tokio::test]
async fn held_not_me_undo_after_task_finished_keeps_answer() {
    with_sqlite(async |fixture, _| undo_after_finish(fixture).await).await;
    with_postgres(undo_after_finish).await;
}

async fn undo_after_finish(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, true).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    hold(&relayed).await;
    finish_asking_task(fixture, &relayed).await;
    let input = json!({"decision":relayed.decision,"undo":true});
    not_me(state, web, id, input).await.unwrap();
    assert_eq!(read(state, web, id).await["state"], "resolved");
    let kept = not_me_state(fixture, id, relayed.decision).await;
    assert_eq!(kept.as_deref(), Some("available"));
}

/// What leaves nobody waiting for the held Not me's answer.
#[derive(Clone, Copy)]
enum Left {
    AgentViewer,
    ReturnedAndClaimed,
}

#[tokio::test]
async fn held_not_me_closes_request_when_asking_agent_became_viewer() {
    with_sqlite(async |fixture, _| closes_after(fixture, Left::AgentViewer).await).await;
    with_postgres(async |fixture| closes_after(fixture, Left::AgentViewer).await).await;
}

#[tokio::test]
async fn held_not_me_closes_request_when_its_returned_task_was_claimed_again() {
    with_sqlite(async |fixture, _| closes_after(fixture, Left::ReturnedAndClaimed).await).await;
    with_postgres(async |fixture| closes_after(fixture, Left::ReturnedAndClaimed).await).await;
}

async fn closes_after(fixture: &Fixture, left: Left) {
    let relayed = relayed_answer(fixture, matches!(left, Left::ReturnedAndClaimed)).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    hold(&relayed).await;
    match left {
        Left::AgentViewer => {
            let agent = fixture.agent.agent().unwrap();
            let role = SpaceRole::Viewer;
            change_agent_member_role(state, &fixture.person, SPACE, agent, "alice", role)
                .await
                .unwrap();
        }
        Left::ReturnedAndClaimed => return_and_claim(fixture, &relayed).await,
    }
    questions::backdate(fixture, id).await.unwrap();
    if matches!(left, Left::ReturnedAndClaimed) {
        assert_eq!(
            asking_task_state(fixture, &relayed).await,
            TaskState::Working
        );
    }
    settle(fixture, state, 1).await;
    assert_eq!(read(state, web, id).await["state"], "withdrawn");
}

async fn asking_task_state(fixture: &Fixture, relayed: &Relayed) -> TaskState {
    let asked = read(&relayed.state, &relayed.web, &relayed.id).await;
    let task_id = asked["task"]["task_id"].as_str().unwrap();
    let task = read_task_by_id(&fixture.state, &fixture.agent, task_id, None).await;
    task.unwrap().task.state
}

async fn return_and_claim(fixture: &Fixture, relayed: &Relayed) {
    let task_id = finish_asking_task(fixture, relayed).await;
    let input = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Needs another pass.".to_owned()).unwrap())
        .review_revision(0)
        .quote(None)
        .build();
    let state = &relayed.state;
    state
        .run_write(async |write| return_task(write, &relayed.web, asking(&task_id), input).await)
        .await
        .unwrap();
    state
        .run_write(async |write| claim_task(write, &fixture.agent, asking(&task_id)).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn held_not_me_on_superseded_answer_leaves_its_task_working() {
    with_sqlite(async |fixture, _| superseded_while_held(fixture).await).await;
    with_postgres(superseded_while_held).await;
}

async fn superseded_while_held(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, true).await;
    let asked = read(&relayed.state, &relayed.web, &relayed.id).await;
    let task_id = asked["task"]["task_id"].as_str().unwrap();
    save_draft(fixture, task_id, "First").await;
    hold(&relayed).await;
    save_draft(fixture, task_id, "Revised").await;
    questions::backdate(fixture, &relayed.id).await.unwrap();
    assert_eq!(
        asking_task_state(fixture, &relayed).await,
        TaskState::Working
    );
}

async fn save_draft(fixture: &Fixture, task_id: &str, headline: &str) {
    let draft = TaskResultDraft::builder().headline(Some(headline.to_owned()));
    let changes = TaskChanges {
        title: None,
        state: None,
        result: Some(TaskResultInput::try_new(draft.build()).unwrap()),
        goal: None,
    };
    fixture
        .state
        .run_write(async |write| change_task(write, &fixture.agent, asking(task_id), changes).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn held_not_me_stays_shown_after_its_task_is_deleted() {
    with_sqlite(async |fixture, _| shown_after_deletion(fixture).await).await;
    with_postgres(shown_after_deletion).await;
}

async fn shown_after_deletion(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, true).await;
    hold(&relayed).await;
    let task_id = finish_asking_task(fixture, &relayed).await;
    relayed
        .state
        .run_write(async |write| delete_task(write, &relayed.web, asking(&task_id)).await)
        .await
        .unwrap();
    let shown = not_me_state(fixture, &relayed.id, relayed.decision).await;
    assert_eq!(shown.as_deref(), Some("held"));
}

#[tokio::test]
async fn held_not_me_counts_at_once_when_its_holder_becomes_viewer() {
    with_sqlite(async |fixture, _| demoted_while_held(fixture).await).await;
    with_postgres(demoted_while_held).await;
}

async fn demoted_while_held(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    hold(&relayed).await;
    let dana = member(fixture, "dana", SpaceRole::Owner).await;
    set_role(fixture, &dana, SpaceRole::Viewer).await;
    let request = read(&relayed.state, &relayed.web, &relayed.id).await;
    assert_eq!(request["state"], "withdrawn");
}

#[tokio::test]
async fn space_archive_preview_counts_request_a_held_not_me_reopens() {
    with_sqlite(async |fixture, _| previewed_while_held(fixture).await).await;
    with_postgres(previewed_while_held).await;
}

async fn previewed_while_held(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    hold(&relayed).await;
    let refused = archive_space(&fixture.state, &fixture.person, SPACE, false).await;
    let withdrawn = match refused {
        Err(SpaceError::ArchiveConfirm(preview)) => Some(preview.requests_withdrawn),
        _ => None,
    };
    assert_eq!(withdrawn, Some(1));
}

#[tokio::test]
async fn space_archive_counts_held_not_me_before_its_deadline() {
    with_sqlite(async |fixture, _| archived_while_held(fixture).await).await;
    with_postgres(archived_while_held).await;
}

async fn archived_while_held(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    hold(&relayed).await;
    archive_space(&fixture.state, &fixture.person, SPACE, true)
        .await
        .unwrap();
    events(fixture, "request.decision_voided", 1).await;
}

#[tokio::test]
async fn arrival_omits_reason_of_decline_voided_by_due_not_me() {
    with_sqlite(async |fixture, _| due_decline_arrival(fixture).await).await;
    with_postgres(due_decline_arrival).await;
}

async fn due_decline_arrival(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let request = propose(&relayed.state, &fixture.agent, creation("Declined guide")).await;
    // Opens the asking agent's session cursor before the decision queues its arrival.
    list_arrivals(&fixture.state, &fixture.agent, None)
        .await
        .unwrap();
    let proposal = &request.details.proposals[0];
    let text = Some("Outdated already".into());
    let mut rejection =
        lorebay_core::PersonRequestRejection::new(proposal.hash.clone(), None, None, text).unwrap();
    rejection.quote = Some(QUOTE.into());
    relayed
        .state
        .run_write(async |write| {
            reject_person_request(write, &relayed.agent, SPACE, &proposal.id, rejection).await
        })
        .await
        .unwrap();
    let id = request.details.id.clone();
    let input = json!({"decision":decision(fixture, &id).await,"hold":true});
    not_me(&relayed.state, &relayed.web, &id, input)
        .await
        .unwrap();
    questions::backdate(fixture, &id).await.unwrap();
    let arrivals = list_arrivals(&fixture.state, &fixture.agent, None)
        .await
        .unwrap();
    let words: Vec<_> = arrivals
        .items
        .iter()
        .filter(|item| item.request_id.as_ref() == Some(&id))
        .filter_map(|item| item.words.as_deref())
        .collect();
    assert!(matches!(words[..], [one] if one.contains(" declined by ")));
    assert!(!words[0].contains("Outdated already"), "{}", words[0]);
    // A keyed resend of the submission answers from this read.
    let ids = [Uuid::parse_str(&proposal.id).unwrap()];
    let replayed = read_submitted_person_requests(&fixture.state, &fixture.agent, &ids)
        .await
        .unwrap();
    let replayed = &replayed[0].person_request;
    assert_eq!(replayed.details.status, PersonRequestStatus::Pending);
    assert_eq!(
        (replayed.decided_by.as_deref(), replayed.decided_at),
        (None, None)
    );
}

#[tokio::test]
async fn held_not_me_tells_the_asking_agent_only_once_it_takes_effect() {
    with_sqlite(async |fixture, _| told_when_voided(fixture).await).await;
    with_postgres(told_when_voided).await;
}

async fn told_when_voided(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    assert_eq!(taken_back(fixture, state, None).await, []);
    hold(&relayed).await;
    assert_eq!(taken_back(fixture, state, None).await, []);
    let input = json!({"decision":relayed.decision,"undo":true});
    not_me(state, web, id, input).await.unwrap();
    assert_eq!(taken_back(fixture, state, None).await, []);
    let answered = read(state, web, id).await;
    hold(&relayed).await;
    questions::backdate(fixture, id).await.unwrap();
    settle(fixture, state, 1).await;
    let key = answered["key"].as_str().unwrap();
    let actor = answered["resolution"]["by"]["name"].as_str().unwrap();
    let told = taken_back(fixture, state, None).await;
    let prefix = format!("{key}'s answer was taken back by {actor} (Not me) · open in Lorebay: ");
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].1.starts_with(&prefix), "{told:?}");
    assert!(told[0].1.ends_with(&format!("/requests/{key}")), "{told:?}");
    let seen = Some(told[0].0.as_str());
    assert_eq!(taken_back(fixture, state, seen).await, []);
}

/// The asking agent's arrivals that a decision was taken back, as IDs and words.
async fn taken_back(
    fixture: &Fixture,
    state: &LibraryState,
    seen: Option<&str>,
) -> Vec<(String, String)> {
    let arrivals = list_arrivals(state, &fixture.agent, seen).await.unwrap();
    arrivals
        .items
        .into_iter()
        .filter(|item| item.kind == "not_me")
        .map(|item| (item.id, item.words.unwrap_or_default()))
        .collect()
}

fn undo_receipt(request: &Value, noun: &str, deadline: DateTime<Utc>, person: &Value) -> String {
    format!(
        "Nothing new was recorded. {} took back {}'s {noun} (Not me) on the web at {}.",
        person.as_str().unwrap(),
        request["key"].as_str().unwrap(),
        deadline.format("%-I:%M %p")
    )
}

async fn assert_undo_too_late(relayed: &Relayed, receipt: String) {
    let input = json!({"decision":relayed.decision,"undo":true});
    let error = not_me(&relayed.state, &relayed.web, &relayed.id, input)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.already_decided");
    assert_eq!(error.to_string(), receipt);
}

#[tokio::test]
async fn held_not_me_undo_before_deadline_keeps_decision_and_after_is_refused() {
    with_sqlite(async |fixture, _| undo_around_deadline(fixture).await).await;
    with_postgres(undo_around_deadline).await;
}

async fn undo_around_deadline(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    let answered = read(state, web, id).await;
    hold(&relayed).await;
    let input = json!({"decision":relayed.decision,"undo":true});
    let undone = not_me(state, web, id, input).await.unwrap();
    assert_eq!(undone.details.hold.as_ref().unwrap().state, "taken_back");
    events(fixture, "request.hold_taken_back", 1).await;
    let state_of = async || not_me_state(fixture, id, relayed.decision).await;
    assert_eq!(state_of().await.as_deref(), Some("available"));
    hold(&relayed).await;
    let deadline = questions::backdate(fixture, id).await.unwrap();
    let person = &answered["resolution"]["by"]["name"];
    let receipt = undo_receipt(&answered, "answer", deadline, person);
    assert_undo_too_late(&relayed, receipt).await;
    assert_eq!(state_of().await.as_deref(), Some("voided"));
}

#[tokio::test]
async fn held_not_me_undo_after_job_settled_is_refused_with_receipt() {
    with_sqlite(async |fixture, _| undo_after_job(fixture).await).await;
    with_postgres(undo_after_job).await;
}

async fn undo_after_job(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    let answered = read(state, web, id).await;
    let person = answered["resolution"]["by"]["name"].clone();
    hold(&relayed).await;
    let deadline = questions::backdate(fixture, id).await.unwrap();
    settle(fixture, state, 1).await;
    let recorded = questions::request_events(fixture).await.unwrap().len();
    let receipt = undo_receipt(&answered, "answer", deadline, &person);
    assert_undo_too_late(&relayed, receipt).await;
    let current = read(state, web, id).await;
    assert_eq!(current["state"], "open");
    assert_eq!(current["waits_on"]["id"], json!(web.person_id));
    assert_eq!(
        questions::request_events(fixture).await.unwrap().len(),
        recorded
    );
    let declined = relayed_decline(fixture, &relayed).await;
    let asked = read(state, web, &declined.id).await;
    hold(&declined).await;
    let deadline = questions::backdate(fixture, &declined.id).await.unwrap();
    settle(fixture, state, 2).await;
    let receipt = undo_receipt(&asked, "decline", deadline, &person);
    assert_undo_too_late(&declined, receipt).await;
}

fn creation(name: &str) -> PersonRequestContent {
    writes::create(name).unwrap()
}

async fn propose(
    state: &LibraryState,
    agent: &Caller,
    content: PersonRequestContent,
) -> PersonRequest {
    state
        .run_write(async |write| {
            submit_person_request(write, agent, PersonRequestSource::Space(SPACE), content).await
        })
        .await
        .unwrap()
        .person_request
}

async fn decline_proposal(
    state: &LibraryState,
    agent: &Caller,
    request: &PersonRequest,
    index: usize,
) {
    let proposal = &request.details.proposals[index];
    let mut rejection =
        lorebay_core::PersonRequestRejection::new(proposal.hash.clone(), None, None, None).unwrap();
    rejection.quote = Some("Not this one.".into());
    state
        .run_write(async |write| {
            reject_person_request(write, agent, SPACE, &proposal.id, rejection).await
        })
        .await
        .unwrap();
}

async fn relayed_decline(fixture: &Fixture, relayed: &Relayed) -> Relayed {
    let request = propose(&relayed.state, &relayed.agent, creation("Declined guide")).await;
    declined(fixture, relayed, &request).await
}

async fn declined(fixture: &Fixture, relayed: &Relayed, request: &PersonRequest) -> Relayed {
    decline_proposal(&relayed.state, &relayed.agent, request, 0).await;
    let id = request.details.id.clone();
    Relayed {
        state: relayed.state.clone(),
        agent: relayed.agent.clone(),
        web: relayed.web.clone(),
        decision: decision(fixture, &id).await,
        id,
    }
}

#[tokio::test]
async fn approve_request_stays_browser_only_when_held_not_me_is_due() {
    with_postgres(async |fixture| approves_after_not_me(fixture).await).await;
    with_sqlite(async |fixture, _| approves_after_not_me(fixture).await).await;
}

#[tokio::test]
async fn approval_words_says_where_to_approve_when_held_not_me_is_due() {
    with_postgres(async |fixture| words_after_not_me(fixture).await).await;
    with_sqlite(async |fixture, _| words_after_not_me(fixture).await).await;
}

async fn words_after_not_me(fixture: &Fixture) {
    let (state, agent, _, id) = due_not_me_approval(fixture).await;
    let request = read_person_request(&state, &agent, SPACE, &id)
        .await
        .unwrap();
    let words = approval_words(&state, &agent, &request).await.unwrap();
    assert!(words.is_some());
}

async fn due_not_me_approval(fixture: &Fixture) -> (LibraryState, Caller, Caller, String) {
    let (state, agent) = setup(fixture).await;
    let web = web(&fixture.person);
    let asked = questions::approval(fixture, &fixture.agent, &web, None)
        .await
        .unwrap();
    let id = asked.request.details.id;
    let relayed = RequestDecline {
        reason: Some("Not today".into()),
        quote: Some("No.".into()),
        ..RequestDecline::default()
    };
    state
        .run_write(async |write| decline_request(write, &agent, SPACE, &id, relayed).await)
        .await
        .unwrap();
    let input = json!({"decision":decision(fixture, &id).await,"hold":true});
    not_me(&state, &web, &id, input).await.unwrap();
    questions::backdate(fixture, &id).await.unwrap();
    (state, agent, web, id)
}

/// A due Not me reopens its decided request inside the approving call itself.
async fn approves_after_not_me(fixture: &Fixture) {
    let (state, agent, web, id) = due_not_me_approval(fixture).await;
    let command_line = Caller {
        channel: Some(ActorChannel::Cli),
        ..fixture.person.clone()
    };
    for caller in [&command_line, &agent] {
        let input = RequestApproval::default();
        let error = state
            .run_write(async |write| approve_request(write, caller, SPACE, &id, input).await)
            .await
            .unwrap_err();
        assert!(matches!(
            error.code(),
            "caller.browser_only" | "request.relay_not_allowed"
        ));
    }
    settle(fixture, &state, 1).await;
    assert_eq!(read(&state, &web, &id).await["status"], "pending");
}

#[tokio::test]
async fn held_not_me_settles_once_when_settlers_race() {
    with_sqlite(async |fixture, _| settlers_race(fixture).await).await;
    with_postgres(settlers_race).await;
}

async fn settlers_race(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    let dana = member(fixture, "dana", SpaceRole::Owner).await;
    hold(&relayed).await;
    questions::backdate(fixture, id).await.unwrap();
    let answer = async |caller: &Caller, text: &str| {
        let input = RequestAnswer {
            text: Some(text.into()),
            ..RequestAnswer::default()
        };
        state
            .run_write(async |write| answer_request(write, caller, SPACE, id, input).await)
            .await
    };
    let error = answer(&dana, "North").await.unwrap_err();
    assert_eq!(error.code(), "request.not_decider");
    let jobs = || questions::settlement_job_with(fixture, state.clone());
    let (first, second, sam) = tokio::join!(jobs(), jobs(), answer(web, "West"));
    sam.unwrap();
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == "request.decision_voided"
    })
    .await
    .unwrap();
    first.unwrap().stop().await;
    second.unwrap().stop().await;
    events(fixture, "request.decision_voided", 1).await;
}

fn statuses(request: &Value) -> Vec<&str> {
    request["proposals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|proposal| proposal["status"].as_str().unwrap())
        .collect()
}

async fn submit_batch(fixture: &Fixture, state: &LibraryState, agent: &Caller) -> PersonRequest {
    let task = fixture.task("Batch task").await;
    let contents = ["First", "Second", "Third", "Fourth"].map(creation).into();
    state
        .run_write(async |write| {
            let source = PersonRequestSource::Task(super::super::helpers::target(&task));
            submit_person_requests(write, agent, source, contents).await
        })
        .await
        .unwrap()
        .swap_remove(0)
        .person_request
}

async fn approve(state: &LibraryState, caller: &Caller, request: &PersonRequest, index: usize) {
    let proposal = &request.details.proposals[index];
    state
        .run_write(async |write| {
            let words = (proposal.hash.clone(), None);
            approve_person_request(write, caller, SPACE, &proposal.id, words).await
        })
        .await
        .unwrap();
}

async fn withdraw(relayed: &Relayed, proposal: Option<&str>) {
    let target = PersonRequestTarget::Id(&relayed.id);
    relayed
        .state
        .run_write(async |write| {
            withdraw_person_request(write, &relayed.agent, target, proposal).await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn held_not_me_on_batch_survives_partial_withdrawal_and_counts_at_whole() {
    with_sqlite(async |fixture, _| batch_hold(fixture).await).await;
    with_postgres(batch_hold).await;
}

async fn batch_hold(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let batch = submit_batch(fixture, &state, &agent).await;
    decline_proposal(&state, &agent, &batch, 0).await;
    let first = decision(fixture, &batch.details.id).await;
    decline_proposal(&state, &agent, &batch, 1).await;
    let second = decision_of(fixture, &batch.details.id, first).await;
    let dana = member(fixture, "dana", SpaceRole::Owner).await;
    let mut relayed = Relayed {
        state,
        agent,
        web: web(&fixture.person),
        id: batch.details.id.clone(),
        decision: first,
    };
    hold(&relayed).await;
    let input = json!({"decision":second,"hold":true});
    let error = not_me(&relayed.state, &relayed.web, &relayed.id, input)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "validation.failed");
    questions::backdate(fixture, &relayed.id).await.unwrap();
    let due = read(&relayed.state, &relayed.web, &relayed.id).await;
    assert_eq!(statuses(&due)[0], "pending");
    let options = PageOptions::new(None, None, PageSizes::default()).unwrap();
    let filters = WaitingRequestFilters::default();
    let listed = list_waiting_requests(&relayed.state, &relayed.web, options, filters, None)
        .await
        .unwrap();
    let listed = serde_json::to_value(listed).unwrap();
    assert_eq!(statuses(&listed["items"][0])[0], "pending");
    approve(&relayed.state, &dana, &batch, 2).await;
    let current = read(&relayed.state, &relayed.web, &relayed.id).await;
    assert_eq!(
        statuses(&current),
        ["pending", "rejected", "approved", "pending"]
    );
    relayed.decision = second;
    assert_withdrawals_settle_hold(fixture, &relayed, &batch.details.proposals[3].id).await;
}

async fn assert_withdrawals_settle_hold(fixture: &Fixture, relayed: &Relayed, proposal: &str) {
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    hold(relayed).await;
    withdraw(relayed, Some(proposal)).await;
    assert_eq!(read(state, web, id).await["hold"]["state"], "held");
    withdraw(relayed, None).await;
    let struck = not_me_state(fixture, id, relayed.decision).await;
    assert_eq!(struck.as_deref(), Some("voided"));
}

async fn decision_of(fixture: &Fixture, id: &str, first: Uuid) -> Uuid {
    wait_for_events(&fixture.database, 2, |event| {
        event.kind == "knowledge.declined"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id.to_string() == id)
    })
    .await
    .unwrap()
    .into_iter()
    .filter(|event| event.kind == "knowledge.declined")
    .map(|event| serde_json::from_value(event.metadata["decision"].clone()).unwrap())
    .find(|decision| *decision != first)
    .unwrap()
}

async fn guide(fixture: &Fixture, path: &str) -> VersionedKnowledgeTarget {
    let input = NewKnowledgeEntry::new(path.into(), None, "Summary".into(), "Content".into());
    let input = input.unwrap();
    fixture
        .state
        .run_write(async |write| create_knowledge_entry(write, &fixture.person, SPACE, input).await)
        .await
        .unwrap();
    let target = KnowledgeTarget::from_reference(path.into()).unwrap();
    VersionedKnowledgeTarget::new(target, 1).unwrap()
}

fn change_of(target: VersionedKnowledgeTarget) -> PersonRequestContent {
    let content = Some("Changed".to_owned());
    let keep = lorebay_core::DisplayNameChange::Keep;
    PersonRequestContent::Change {
        target,
        changes: KnowledgeChanges::new(None, keep, None, content, None).unwrap(),
        rationale: Some("Improve the guide".into()),
    }
}

#[tokio::test]
async fn held_not_me_on_create_decline_reopens_entry_for_next_decision_and_deletion_stales_it() {
    with_sqlite(async |fixture, _| entry_follows_due_void(fixture).await).await;
    with_postgres(entry_follows_due_void).await;
}

async fn entry_follows_due_void(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let dana = member(fixture, "dana", SpaceRole::Owner).await;
    let request = propose(&relayed.state, &relayed.agent, creation("Created guide")).await;
    let created = declined(fixture, &relayed, &request).await;
    hold(&created).await;
    questions::backdate(fixture, &created.id).await.unwrap();
    approve(&created.state, &dana, &request, 0).await;
    let path = KnowledgeTarget::from_reference("Created guide".into()).unwrap();
    let entry = read_knowledge_entry(&created.state, &dana, SPACE, path)
        .await
        .unwrap();
    assert_eq!(entry.content.as_deref(), Some("Content"));
    let existing = guide(fixture, "Changed guide").await;
    let request = propose(&relayed.state, &relayed.agent, change_of(existing)).await;
    let changed = declined(fixture, &relayed, &request).await;
    hold(&changed).await;
    questions::backdate(fixture, &changed.id).await.unwrap();
    let path = KnowledgeTarget::from_reference("Changed guide".into()).unwrap();
    let current = read_knowledge_entry(&fixture.state, &dana, SPACE, path)
        .await
        .unwrap();
    let target = KnowledgeTarget::from_reference(current.id).unwrap();
    let target = VersionedKnowledgeTarget::new(target, 1).unwrap();
    changed
        .state
        .run_write(async |write| delete_knowledge_entry(write, &dana, SPACE, target).await)
        .await
        .unwrap();
    let current = read(&changed.state, &changed.web, &changed.id).await;
    assert_eq!(statuses(&current), ["stale"]);
}

#[tokio::test]
async fn task_outline_since_leaves_out_held_not_me_and_its_undo() {
    with_sqlite(async |fixture, _| outline_omits_hold(fixture).await).await;
    with_postgres(outline_omits_hold).await;
}

async fn outline_omits_hold(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, true).await;
    let asked = read(&relayed.state, &relayed.web, &relayed.id).await;
    let key = asked["from_task_key"].as_str().unwrap();
    let dana = member(fixture, "dana", SpaceRole::Owner).await;
    // A reader's own pending agent request is re-sent when a request event counts.
    let body = json!({"question":"And you?","task_id":asked["task"]["task_id"]});
    questions::question(fixture, &fixture.agent, &dana, body)
        .await
        .unwrap();
    events(fixture, "request.created", 2).await;
    let outline = async |reader: &Caller, since: Option<String>| {
        let since = since.map(PageArgument::Text);
        let input = TaskOutlineInput::builder().since(since).build();
        read_task_outline(&fixture.state, reader, SPACE, key, input)
            .await
            .unwrap()
    };
    let readers = [&dana, &fixture.agent];
    let mut saved = Vec::new();
    for reader in readers {
        saved.push(outline(reader, None).await.revision);
    }
    hold(&relayed).await;
    let undo = json!({"decision":relayed.decision,"undo":true});
    not_me(&relayed.state, &relayed.web, &relayed.id, undo)
        .await
        .unwrap();
    events(fixture, "request.held", 1).await;
    events(fixture, "request.hold_taken_back", 1).await;
    for (reader, revision) in readers.into_iter().zip(saved) {
        let page = outline(reader, Some(revision)).await;
        assert!(page.header.is_none() && page.objects.is_empty(), "{page:?}");
    }
}

#[tokio::test]
async fn task_outline_shows_due_not_me_request_as_undecided() {
    with_sqlite(async |fixture, _| outline_after_deadline(fixture).await).await;
    with_postgres(outline_after_deadline).await;
}

async fn outline_after_deadline(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, true).await;
    let asked = read(&relayed.state, &relayed.web, &relayed.id).await;
    let key = asked["from_task_key"].as_str().unwrap();
    hold(&relayed).await;
    questions::backdate(fixture, &relayed.id).await.unwrap();
    let input = TaskOutlineInput::builder().build();
    let page = read_task_outline(&fixture.state, &relayed.web, SPACE, key, input)
        .await
        .unwrap();
    let decided = |object: &lorebay_core::TaskOutlineObject| {
        matches!(object.content, TaskOutlineContent::Outcome(_))
    };
    assert!(!page.objects.iter().any(decided), "{:?}", page.objects);
    let waits = page.header.unwrap().waits;
    assert_eq!((&waits[0].decided_by, waits[0].decided_at), (&None, None));
}

/// Two Blocking Questions on one task; a settling Not me on one must not leave the other stale.
async fn two_blocking_questions(fixture: &Fixture) -> (Relayed, Caller, [String; 2]) {
    let (state, agent) = setup(fixture).await;
    let dana = member(fixture, "dana", SpaceRole::Owner).await;
    let web = web(&fixture.person);
    let harbor = fixture.agent_named(&dana, "Harbor").await;
    let task = new_task(&fixture.state, &harbor, "Choose route").await;
    let mut ids = [String::new(), String::new()];
    for id in &mut ids {
        let body = json!({"question":"Which way?","options":[{"label":"East"},{"label":"West"}],
            "task_id":task.task_id,"wait":true});
        let asked = questions::question(fixture, &harbor, &web, body).await;
        *id = asked.unwrap().request.details.id.clone();
    }
    let relayed = Relayed {
        state,
        agent,
        web,
        id: String::new(),
        decision: Uuid::nil(),
    };
    (relayed, dana, ids)
}

async fn answered_and_held(fixture: &Fixture, relayed: &mut Relayed, id: &str) {
    relay_answer(&relayed.state, &relayed.agent, id).await;
    relayed.id = id.to_owned();
    relayed.decision = decision(fixture, id).await;
    hold(relayed).await;
}

#[tokio::test]
async fn role_drop_settles_each_due_not_me_of_shared_task_once() {
    with_sqlite(async |fixture, _| role_drop_over_shared_task(fixture).await).await;
    with_postgres(role_drop_over_shared_task).await;
}

async fn role_drop_over_shared_task(fixture: &Fixture) {
    let (mut relayed, dana, [open, answered]) = two_blocking_questions(fixture).await;
    answered_and_held(fixture, &mut relayed, &answered).await;
    questions::backdate(fixture, &answered).await.unwrap();
    set_role(fixture, &dana, SpaceRole::Viewer).await;
    events(fixture, "request.decision_voided", 1).await;
    for id in [open, answered] {
        let current = read(&relayed.state, &dana, &id).await;
        assert_eq!(current["waits_on"]["id"], json!(dana.person_id));
    }
}

#[tokio::test]
async fn space_archive_settles_each_due_not_me_of_shared_task_once() {
    with_sqlite(async |fixture, _| archive_over_shared_task(fixture).await).await;
    with_postgres(archive_over_shared_task).await;
}

async fn archive_over_shared_task(fixture: &Fixture) {
    let (mut relayed, _, ids) = two_blocking_questions(fixture).await;
    for id in &ids {
        answered_and_held(fixture, &mut relayed, id).await;
    }
    // Both counts end only now, so no earlier write settles one.
    for id in &ids {
        questions::backdate(fixture, id).await.unwrap();
    }
    archive_space(&fixture.state, &fixture.person, SPACE, true)
        .await
        .unwrap();
    events(fixture, "request.decision_voided", 2).await;
    for id in &ids {
        let current = read(&relayed.state, &fixture.person, id).await;
        assert_eq!(current["state"], "withdrawn");
    }
}

#[tokio::test]
async fn task_job_settles_due_not_me_holds_of_one_task_in_deadline_order() {
    with_sqlite(async |fixture, _| deadline_order(fixture, Settler::TaskJob).await).await;
    with_postgres(async |fixture| deadline_order(fixture, Settler::TaskJob).await).await;
}

#[tokio::test]
async fn space_archive_settles_due_not_me_holds_of_one_task_in_deadline_order() {
    with_sqlite(async |fixture, _| deadline_order(fixture, Settler::Archive).await).await;
    with_postgres(async |fixture| deadline_order(fixture, Settler::Archive).await).await;
}

enum Settler {
    Archive,
    TaskJob,
}

async fn deadline_order(fixture: &Fixture, settler: Settler) {
    let (mut relayed, _, ids) = two_blocking_questions(fixture).await;
    for id in &ids {
        answered_and_held(fixture, &mut relayed, id).await;
    }
    // The request with the larger ID falls due first.
    let first = (Utc::now() - Duration::seconds(20))
        .with_nanosecond(0)
        .unwrap();
    for (id, deadline) in [(&ids[0], first + Duration::seconds(5)), (&ids[1], first)] {
        questions::set_pick_deadline(fixture, id, deadline)
            .await
            .unwrap();
    }
    match settler {
        Settler::Archive => archive_space(&fixture.state, &fixture.person, SPACE, true)
            .await
            .map(drop)
            .unwrap(),
        Settler::TaskJob => relayed
            .state
            .run_write(async |write| change_quiet_flags(write, None).await)
            .await
            .map(drop)
            .unwrap(),
    }
    events(fixture, "request.decision_voided", 2).await;
    // Asking, answering both and the first hold to fall due each moved the task.
    let moves = events(fixture, "task.changed", 3).await;
    assert_eq!(moves[2].occurred_at, first);
}

#[tokio::test]
async fn held_not_me_taken_back_when_holder_may_no_longer_decide() {
    with_sqlite(async |fixture, _| holder_loses_say(fixture).await).await;
    with_postgres(holder_loses_say).await;
}

async fn holder_loses_say(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let dana = member(fixture, "dana", SpaceRole::Owner).await;
    let harbor = fixture.agent_named(&dana, "Harbor").await;
    let existing = guide(fixture, "Ruled guide").await;
    set_role(fixture, &dana, SpaceRole::Contributor).await;
    let sam = Relayed {
        state,
        agent,
        web: web(&fixture.person),
        id: String::new(),
        decision: Uuid::nil(),
    };
    let request = propose(&sam.state, &harbor, change_of(existing.clone())).await;
    let ruled = declined(fixture, &sam, &request).await;
    hold(&ruled).await;
    mark_rule(fixture, &dana, existing).await;
    assert_taken_back(fixture, 1, &ruled).await;
    let current = read(&ruled.state, &ruled.web, &ruled.id).await;
    assert_eq!(current["resolution"]["not_me"]["state"], "available");
    assert_eq!(current["resolution"]["not_me"]["hold"], Value::Null);
    assert_eq!(current["hold"]["state"], "taken_back");
    let batch = propose_pair(&ruled, &harbor).await;
    let waiting = declined(fixture, &sam, &batch).await;
    hold(&waiting).await;
    set_role(fixture, &dana, SpaceRole::Viewer).await;
    assert_taken_back(fixture, 2, &waiting).await;
    questions::backdate(fixture, &waiting.id).await.unwrap();
    run_job_past_sentinel(fixture, &waiting.state, (&harbor, &dana)).await;
    assert_eq!(
        read(&ruled.state, &dana, &ruled.id).await["state"],
        "resolved"
    );
    let current = read(&waiting.state, &dana, &waiting.id).await;
    assert_eq!(statuses(&current), ["rejected", "pending"]);
    assert_eq!(current["waits_on"]["id"], json!(dana.person_id));
}

/// Whoever's write takes a held Not me back, its holder alone is told, once.
async fn assert_taken_back(fixture: &Fixture, count: usize, holder: &Relayed) {
    let recorded = events(fixture, "request.hold_taken_back", count).await;
    let actor = recorded[count - 1].actor.as_ref().unwrap();
    assert_eq!(actor.person_id.to_string(), holder.web.person_id);
}

async fn set_role(fixture: &Fixture, owner: &Caller, role: SpaceRole) {
    change_space_member_role(&fixture.state, owner, SPACE, "alice", role)
        .await
        .unwrap();
}

async fn mark_rule(fixture: &Fixture, owner: &Caller, target: VersionedKnowledgeTarget) {
    fixture
        .state
        .run_write(async |write| rule_knowledge(write, owner, SPACE, target, true).await)
        .await
        .unwrap();
}

async fn propose_pair(relayed: &Relayed, agent: &Caller) -> PersonRequest {
    let contents = ["Left", "Right"].map(creation).into();
    let task = relayed
        .state
        .run_write(async |write| {
            let title: TaskTitle = "Pair task".to_owned().try_into().unwrap();
            lorebay_core::create_task(write, agent, SPACE, title).await
        })
        .await
        .unwrap();
    relayed
        .state
        .run_write(async |write| {
            let source = PersonRequestSource::Task(super::super::helpers::target(&task));
            submit_person_requests(write, agent, source, contents).await
        })
        .await
        .unwrap()
        .swap_remove(0)
        .person_request
}

/// Runs the hold job until it settles a later-deadline pick, so earlier due holds were seen.
async fn run_job_past_sentinel(
    fixture: &Fixture,
    state: &LibraryState,
    (asker, holder): (&Caller, &Caller),
) {
    let body = json!({"question":"Which desk?", "options":[{"label":"Desk"}]});
    let asked = questions::question(fixture, asker, holder, body)
        .await
        .unwrap();
    let id = asked.request.details.id.clone();
    let words = serde_json::to_value(&asked.request).unwrap();
    let input = json!({"option":words["words"]["options"][0]["id"],"hold":true});
    questions::answer(fixture, holder, &id, input)
        .await
        .unwrap();
    questions::backdate(fixture, &id).await.unwrap();
    let jobs = questions::settlement_job_with(fixture, state.clone())
        .await
        .unwrap();
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == "request.resolved"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id.to_string() == id)
    })
    .await
    .unwrap();
    jobs.stop().await;
}
