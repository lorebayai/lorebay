use chrono::{DateTime, Duration, Utc};
use lorebay_core::{
    ActorChannel, Caller, CancelTaskInput, Event, KnowledgeChanges, KnowledgeTarget, LibraryState,
    NewKnowledgeEntry, NotMeRead, PageOptions, PersonRequest, PersonRequestContent,
    PersonRequestError, PersonRequestSource, PersonRequestTarget, RequestAnswer, RequestApproval,
    RequestDecline, SpaceRole, TaskCancelCode, TaskCancelReason, TaskTarget, TaskTitle,
    VersionedKnowledgeTarget, WaitingRequestFilters, answer_request, approve_person_request,
    approve_request, cancel_task, change_agent_member_role, count_waiting_requests,
    create_knowledge_entry, decline_request, delete_knowledge_entry, delete_task,
    list_agent_waiting_requests, list_arrivals, list_person_requests, list_waiting_requests,
    not_me_request, read_knowledge_entry, read_not_me_states, read_person_request, read_task_by_id,
    record_proposal_views_if_needed, reject_person_request, rule_knowledge, submit_person_request,
    submit_person_requests,
};
use lorebay_http::PageSizes;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::catch_up::{flat_lines, index_feed};
use super::super::helpers::{
    Fixture, SPACE, change_space_member_role, wait_for_events, with_postgres, with_sqlite,
};
use super::relays::{decision, setup};
use super::{questions, writes};
use crate::knowledge::erase_proposal::erase_text;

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
    assert_expired_answer_in_feed(fixture, &relayed, &dana).await;
    settle(fixture, state, 1).await;
    let voided = events(fixture, "request.decision_voided", 1).await;
    assert_eq!(voided[0].occurred_at, deadline);
    let actor = voided[0].actor.as_ref().unwrap();
    assert_eq!(actor.person_id.to_string(), web.person_id);
}

async fn assert_expired_answer_in_feed(fixture: &Fixture, relayed: &Relayed, reader: &Caller) {
    use lorebay_core::{FeedFilters, FeedPosition, list_feed};
    let request = relayed.id.parse::<Uuid>().unwrap();
    index_feed(fixture, 2, |record| record.id == request).await;
    let feed = list_feed(
        &relayed.state,
        reader,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    assert!(
        feed.items
            .iter()
            .flat_map(|card| flat_lines(&card.lines))
            .any(|line| {
                line.kind == "answer"
                    && line
                        .text
                        .contains("Relayed words “Go East.” · taken back by")
            })
    );
}

async fn assert_reopened_for_sam(fixture: &Fixture, relayed: &Relayed) {
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    let current = read(state, web, id).await;
    assert_eq!(current["state"], "open");
    assert_eq!(current["waits_on"]["id"], json!(web.person_id));
    assert_eq!(current["decided_by"], Value::Null);
    assert_eq!(current["decided_at"], Value::Null);
    assert_eq!(
        current["taken_back_decisions"][0]["id"],
        relayed.decision.to_string()
    );
    assert_eq!(
        current["taken_back_decisions"][0]["outcome"],
        "Relayed words “Go East.”"
    );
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

#[tokio::test]
async fn held_not_me_closes_request_when_asking_agent_became_viewer() {
    with_sqlite(async |fixture, _| closes_after_demotion(fixture).await).await;
    with_postgres(async |fixture| closes_after_demotion(fixture).await).await;
}

async fn closes_after_demotion(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    hold(&relayed).await;
    let agent = fixture.agent.agent().unwrap();
    change_agent_member_role(
        state,
        &fixture.person,
        SPACE,
        agent,
        "alice",
        SpaceRole::Viewer,
    )
    .await
    .unwrap();
    questions::backdate(fixture, id).await.unwrap();
    settle(fixture, state, 1).await;
    assert_eq!(read(state, web, id).await["state"], "withdrawn");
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
    let first_hold = read(state, web, id).await["resolution"]["not_me"]["hold"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let input = json!({"decision":relayed.decision,"undo":true,"held":first_hold});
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

async fn assert_undo_too_late(relayed: &Relayed, held: &str, receipt: String) {
    let input = json!({"decision":relayed.decision,"undo":true,"held":held});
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
    let first_hold = read(state, web, id).await["resolution"]["not_me"]["hold"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let input = json!({"decision":relayed.decision,"undo":true,"held":first_hold});
    let undone = not_me(state, web, id, input).await.unwrap();
    assert_eq!(undone.details.hold.as_ref().unwrap().state, "taken_back");
    events(fixture, "request.hold_taken_back", 1).await;
    let state_of = async || not_me_state(fixture, id, relayed.decision).await;
    assert_eq!(state_of().await.as_deref(), Some("available"));
    hold(&relayed).await;
    let second_hold = read(state, web, id).await["resolution"]["not_me"]["hold"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let deadline = questions::backdate(fixture, id).await.unwrap();
    let person = &answered["resolution"]["by"]["name"];
    let receipt = undo_receipt(&answered, "answer", deadline, person);
    assert_undo_too_late(&relayed, &second_hold, receipt).await;
    assert_eq!(state_of().await.as_deref(), Some("voided"));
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

fn statuses(request: &Value) -> Vec<&str> {
    request["proposals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|proposal| proposal["status"].as_str().unwrap())
        .collect()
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

#[tokio::test]
async fn automatic_views_count_proposals_reopened_by_due_not_me() {
    with_sqlite(async |fixture, _| views_after_due_void(fixture).await).await;
    with_postgres(views_after_due_void).await;
}

async fn views_after_due_void(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let single = propose(&relayed.state, &relayed.agent, creation("Single")).await;
    let pair = propose_pair(&relayed, &relayed.agent).await;
    for request in [single, pair] {
        let declined = declined(fixture, &relayed, &request).await;
        hold(&declined).await;
        questions::backdate(fixture, &declined.id).await.unwrap();
        let mut current = read_person_request(&declined.state, &declined.web, SPACE, &declined.id)
            .await
            .unwrap();
        assert!(
            current
                .details
                .proposals
                .iter()
                .all(|p| p.viewed == Some(false))
        );
        record_proposal_views_if_needed(&declined.state, &declined.web, &mut current)
            .await
            .unwrap();
        assert!(
            current
                .details
                .proposals
                .iter()
                .all(|p| p.viewed == Some(true))
        );
        let saved = read(&declined.state, &declined.web, &declined.id).await;
        assert!(
            saved["proposals"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| p["viewed"] == true)
        );
    }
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

#[tokio::test]
async fn erased_base_version_takes_back_held_decline_without_reopening() {
    with_sqlite(async |f, _| erased_decline(f).await).await;
    with_postgres(erased_decline).await;
}

async fn erased_decline(f: &Fixture) {
    let relayed = relayed_answer(f, false).await;
    let owner = member(f, "dana", SpaceRole::Owner).await;
    let target = guide(f, "Guide").await;
    let proposal = propose(&relayed.state, &relayed.agent, change_of(target)).await;
    let declined = declined(f, &relayed, &proposal).await;
    hold(&declined).await;
    let target = KnowledgeTarget::from_reference("Guide".into()).unwrap();
    let changes = KnowledgeChanges::new(
        None,
        lorebay_core::DisplayNameChange::Keep,
        None,
        Some("Current".into()),
        None,
    )
    .unwrap();
    declined
        .state
        .run_write(async |w| {
            lorebay_core::change_knowledge_entry(
                w,
                &owner,
                SPACE,
                VersionedKnowledgeTarget::new(target.clone(), 1).unwrap(),
                changes,
            )
            .await
        })
        .await
        .unwrap();
    declined
        .state
        .run_write(async |w| {
            lorebay_core::erase_knowledge(
                w,
                &owner,
                SPACE,
                lorebay_core::EraseKnowledgeInput {
                    target: Some(target),
                    proposal: None,
                    version: Some(1),
                    confirm: true,
                    name: Some("Guide".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    questions::backdate(f, &declined.id).await.unwrap();
    let kept = read(&declined.state, &declined.web, &declined.id).await;
    assert_eq!(statuses(&kept), ["rejected"]);
    post_erase_decline_not_me(f, &relayed, &owner).await;
}

async fn post_erase_decline_not_me(f: &Fixture, relayed: &Relayed, owner: &Caller) {
    let target = KnowledgeTarget::from_reference("Guide".into()).unwrap();
    let changes = KnowledgeChanges::new(
        None,
        lorebay_core::DisplayNameChange::Keep,
        None,
        Some("Third".into()),
        None,
    )
    .unwrap();
    let v2 = VersionedKnowledgeTarget::new(target.clone(), 2).unwrap();
    relayed
        .state
        .run_write(async |w| {
            lorebay_core::change_knowledge_entry(w, owner, SPACE, v2, changes).await
        })
        .await
        .unwrap();
    let v3 = VersionedKnowledgeTarget::new(target.clone(), 3).unwrap();
    let proposal = propose(&relayed.state, &relayed.agent, change_of(v3)).await;
    let second = declined(f, relayed, &proposal).await;
    assert!(not_me_state(f, &second.id, second.decision).await.is_some());
    let erase_v3 = lorebay_core::EraseKnowledgeInput {
        target: Some(target),
        proposal: None,
        version: Some(3),
        confirm: true,
        name: Some("Guide".into()),
    };
    second
        .state
        .run_write(async |w| lorebay_core::erase_knowledge(w, owner, SPACE, erase_v3).await)
        .await
        .unwrap();
    assert_eq!(not_me_state(f, &second.id, second.decision).await, None);
    let after = read(&second.state, &second.web, &second.id).await;
    assert_eq!(statuses(&after), ["rejected"]);
    assert_eq!(after["resolution"]["not_me"], Value::Null);
    for input in [
        json!({"decision": second.decision}),
        json!({"decision": second.decision, "hold": true}),
    ] {
        let error = not_me(&second.state, &second.web, &second.id, input)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "person_request.not_found");
    }
    assert_eq!(
        statuses(&read(&second.state, &second.web, &second.id).await),
        ["rejected"]
    );
    let page = PageOptions::new(None, None, PageSizes::default()).unwrap();
    let filters = lorebay_core::PersonRequestFilters::new(None, None).unwrap();
    let listed = list_person_requests(&second.state, &second.web, SPACE, page, filters)
        .await
        .unwrap();
    assert!(listed.items.iter().any(|item| item.id == second.id));
}

#[tokio::test]
async fn erase_proposal_takes_back_counting_not_me_and_refuses_due_reopening() {
    for due in [false, true] {
        with_sqlite(async |f, _| erase_held_proposal(f, due).await).await;
        with_postgres(async |f| erase_held_proposal(f, due).await).await;
    }
}

async fn erase_held_proposal(f: &Fixture, due: bool) {
    let relay = relayed_answer(f, false).await;
    let owner = member(f, "dana", SpaceRole::Owner).await;
    let request = propose(&relay.state, &relay.agent, creation("Private guide")).await;
    let declined = declined(f, &relay, &request).await;
    hold(&declined).await;
    if due {
        questions::backdate(f, &declined.id).await.unwrap();
    } else {
        questions::set_pick_deadline(f, &declined.id, Utc::now() + Duration::days(365))
            .await
            .unwrap();
    }
    let child = &request.details.proposals[0];
    let erased = erase_text(&f.state, &owner, (&child.id, &child.proposed_title)).await;
    if due {
        assert_eq!(erased.unwrap_err().code(), "knowledge.proposal_open");
        let after = read(&relay.state, &relay.web, &declined.id).await;
        assert_eq!(after["proposals"][0]["status"], "pending");
        assert_eq!(
            after["proposals"][0]["proposed_title"],
            child.proposed_title
        );
        assert!(after["proposals"][0].get("erased").is_none());
    } else {
        erased.unwrap();
        questions::backdate(f, &declined.id).await.unwrap();
        let after = read(&relay.state, &relay.web, &declined.id).await;
        assert_eq!(after["proposals"][0]["status"], "rejected");
        assert!(after["proposals"][0]["erased"].is_object());
        assert!(after["resolution"].get("not_me").is_none_or(Value::is_null));
        assert_eq!(not_me_state(f, &declined.id, declined.decision).await, None);
        let input = json!({"decision":declined.decision,"hold":true});
        let error = not_me(&relay.state, &relay.web, &declined.id, input)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "person_request.not_found");
        let refused = read(&relay.state, &relay.web, &declined.id).await;
        assert_eq!(refused["proposals"], after["proposals"]);
        assert_eq!(refused["resolution"], after["resolution"]);
    }
}

#[tokio::test]
async fn answer_during_due_not_me_refuses_erased_question() {
    with_sqlite(async |fixture, _| answer_during_due_not_me(fixture).await).await;
    with_postgres(answer_during_due_not_me).await;
}

async fn answer_during_due_not_me(fixture: &Fixture) {
    let relayed = relayed_answer(fixture, false).await;
    let (state, web, id) = (&relayed.state, &relayed.web, &relayed.id);
    super::relays::erase_question_field(fixture, state, id, "prompt").await;
    hold(&relayed).await;
    questions::backdate(fixture, id).await.unwrap();
    let error = state
        .run_write(async |write| {
            answer_request(
                write,
                web,
                SPACE,
                id,
                RequestAnswer {
                    text: Some("West".into()),
                    ..Default::default()
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.words_removed");
    let current = read(state, web, id).await;
    assert_eq!(current["state"], "open");
    assert!(current["resolution"].is_null(), "{current}");
    assert_eq!(
        not_me_state(fixture, id, relayed.decision).await.as_deref(),
        Some("voided")
    );
}
