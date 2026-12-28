use crate::request_reads::RequestReadExt;
use lorebay_core::{
    AcceptTaskInput, ActorChannel, Caller, DecisionTarget, NamedSpace, NotMeRead,
    NotMeRequestInput, PersonRequestError, PersonRequestTarget, ReturnTaskInput, SpaceRole,
    TaskEnding, TaskFinishInput, TaskInclude, TaskReason, TaskResultDraft, TaskResultInput,
    TaskTarget, TaskVerdictOutcome, TaskWrite, accept_task, delete_task, finish_task,
    list_task_outcomes, not_me_request, read_not_me_states, read_person_request,
    read_returned_failed, read_task, return_task,
};
use lorebay_messages::Message;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::helpers::{
    Fixture, SPACE, new_task, page, wait_for_events, with_postgres, with_sqlite,
};
use super::relays::setup;
use super::writes::{member, person};

const ACCEPT_WORDS: &str = "Accept the result, it covers everything.";
const RETURN_WORDS: &str = "Please send this back for another pass.";

#[tokio::test]
async fn returned_failed_keeps_superseded_returns_and_excludes_voided_returns() {
    with_sqlite(async |fixture, _| returned_history(fixture).await).await;
    with_postgres(returned_history).await;
}

async fn returned_history(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let moss = moss(fixture, &agent).await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Owner).await.unwrap();
    let accepted = finish_reviewed(&state, &agent, "Accepted after revision", true).await;
    let accepted_task = accepted.read.task.task_id.expose();
    relay_return(&state, &moss, accepted_task, 0, Some(RETURN_WORDS)).await;
    let input = AcceptTaskInput::builder()
        .version(1)
        .review_revision(1)
        .build();
    state
        .run_write(async |write| accept_task(write, &bob, task_target(accepted_task), input).await)
        .await
        .unwrap();

    let taken_back = finish_reviewed(&state, &agent, "Returned by mistake", true).await;
    let decision = relay_return(
        &state,
        &moss,
        taken_back.read.task.task_id.expose(),
        0,
        Some(RETURN_WORDS),
    )
    .await;
    void_decision(
        &state,
        &fixture.person,
        review_request_id(&taken_back),
        &decision.verdict.id,
    )
    .await;

    let space = NamedSpace {
        slug_or_id: Some(SPACE),
        id: None,
    };
    let figure = read_returned_failed(&state, &fixture.person, space, (Some("UTC"), page()))
        .await
        .unwrap();
    assert_eq!(figure.page.items.len(), 1, "expected one Unfiled series");
    let unfiled = &figure.page.items[0];
    assert!(unfiled.goal.is_none());
    assert_eq!(unfiled.periods[1].results_returned, 1);
    assert_eq!(unfiled.periods[0].results_returned, 0);
    let outcomes = list_task_outcomes(&state, &fixture.person, space, page())
        .await
        .unwrap();
    assert_eq!(outcomes.page.items.len(), 1);
    assert_eq!(&outcomes.page.items[0].task_id, accepted_task);
}

fn finish_input(headline: &str, review: bool) -> TaskFinishInput {
    TaskFinishInput::builder()
        .result(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some(headline.to_owned()))
                    .build(),
            )
            .unwrap(),
        )
        .review(review)
        .ending(TaskEnding::Done)
        .build()
}

fn task_target(task_id: &str) -> TaskTarget<'_> {
    TaskTarget {
        path_space: None,
        task_id,
    }
}

async fn finish_reviewed(
    state: &lorebay_core::LibraryState,
    maker: &Caller,
    title: &str,
    review: bool,
) -> TaskWrite {
    let created = new_task(state, maker, title).await;
    let id = created.task_id.expose().to_owned();
    let input = finish_input(&format!("{title} done"), review);
    state
        .run_write(async |write| finish_task(write, maker, task_target(&id), input).await)
        .await
        .unwrap()
}

async fn moss(fixture: &Fixture, sign_in: &Caller) -> Caller {
    let agent = fixture.agent_named(&fixture.person, "Moss").await;
    Caller {
        agent_sign_in_id: sign_in.agent_sign_in_id.clone(),
        channel: Some(ActorChannel::Mcp),
        ..agent
    }
}

async fn relay_accept(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    task_id: &str,
    quote: Option<&str>,
) -> TaskVerdictOutcome {
    let input = AcceptTaskInput::builder()
        .version(1)
        .quote(quote.map(str::to_owned))
        .build();
    state
        .run_write(async |write| accept_task(write, caller, task_target(task_id), input).await)
        .await
        .unwrap()
}

async fn relay_return(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    task_id: &str,
    review_revision: i64,
    quote: Option<&str>,
) -> TaskVerdictOutcome {
    let input = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Needs another pass.".to_owned()).unwrap())
        .review_revision(review_revision)
        .quote(quote.map(str::to_owned))
        .build();
    state
        .run_write(async |write| return_task(write, caller, task_target(task_id), input).await)
        .await
        .unwrap()
}

async fn void_decision(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    request_id: &str,
    decision: &str,
) {
    let err = state
        .run_write(async |write| {
            not_me_request(
                write,
                caller,
                PersonRequestTarget::Id(request_id),
                NotMeRequestInput {
                    decision: Some(decision.to_owned()),
                    quote: None,
                    hold: None,
                    undo: None,
                    confirm: None,
                    preview: None,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(
        matches!(err, PersonRequestError::ConfirmRequired { .. }),
        "expected confirm preview, got {err:?}"
    );
    let PersonRequestError::ConfirmRequired { preview, .. } = err else {
        return;
    };
    state
        .run_write(async |write| {
            not_me_request(
                write,
                caller,
                PersonRequestTarget::Id(request_id),
                NotMeRequestInput {
                    decision: Some(decision.to_owned()),
                    quote: None,
                    hold: None,
                    undo: None,
                    confirm: Some(true),
                    preview: Some(preview.iter().map(Message::english).collect()),
                },
            )
            .await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn relayed_verdict_events_record_relay_and_recipients() {
    with_sqlite(async |fixture, _| verdict_events(fixture).await).await;
    with_postgres(verdict_events).await;
}

async fn verdict_events(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let moss = moss(fixture, &agent).await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Owner).await.unwrap();
    let bob_agent = fixture.agent_named(&bob, "Bob worker").await;

    let same = finish_reviewed(&state, &agent, "Same sponsor", true).await;
    let same_v = relay_accept(
        &state,
        &moss,
        same.read.task.task_id.expose(),
        Some(ACCEPT_WORDS),
    )
    .await;
    let other = finish_reviewed(&state, &bob_agent, "Other sponsor", true).await;
    let other_v = relay_return(
        &state,
        &moss,
        other.read.task.task_id.expose(),
        0,
        Some(RETURN_WORDS),
    )
    .await;
    let direct = finish_reviewed(&state, &agent, "Direct verdict", true).await;
    let direct_v = relay_accept(&state, &bob, direct.read.task.task_id.expose(), None).await;

    let events = wait_for_events(&fixture.database, 1, |e| {
        e.kind == "task.accepted" && e.metadata.get("decision") == Some(&json!(direct_v.verdict.id))
    })
    .await
    .unwrap();
    let ana = Uuid::parse_str(fixture.person.person_id()).unwrap();
    let bob_id = Uuid::parse_str(bob.person_id()).unwrap();
    assert_relayed_event(
        &events,
        &moss,
        &same,
        (&same_v.verdict.id, &[ana], ACCEPT_WORDS),
    );
    assert_relayed_event(
        &events,
        &moss,
        &other,
        (&other_v.verdict.id, &[bob_id, ana], RETURN_WORDS),
    );
    let direct_ev = events
        .iter()
        .find(|e| {
            e.kind == "task.accepted"
                && e.metadata.get("decision") == Some(&json!(direct_v.verdict.id))
        })
        .unwrap();
    assert_eq!(direct_ev.recipients, vec![ana]);
    assert!(direct_ev.metadata.get("relay_agent").is_none());
    assert!(direct_ev.metadata.get("relay_sign_in").is_none());
}

fn assert_relayed_event(
    events: &[lorebay_core::Event],
    moss: &Caller,
    task: &TaskWrite,
    (decision, expected_recipients, quote): (&str, &[Uuid], &str),
) {
    let ev = events
        .iter()
        .find(|e| {
            matches!(e.kind.as_str(), "task.accepted" | "task.returned")
                && e.metadata.get("decision") == Some(&json!(decision))
        })
        .unwrap();
    let req_id = review_request_id(task);
    let mut expected = expected_recipients.to_vec();
    expected.sort();
    assert_eq!(ev.recipients, expected);
    assert_eq!(ev.metadata["request"], json!(req_id));
    assert_eq!(ev.metadata["relay_agent"], json!(moss.agent_id().unwrap()));
    assert_eq!(
        ev.metadata["relay_sign_in"],
        json!(moss.agent_sign_in_id.as_deref().unwrap())
    );
    assert!(!serde_json::to_string(ev).unwrap().contains(quote));
}

#[tokio::test]
async fn voided_verdict_events_carry_real_after_and_waits_on() {
    with_sqlite(async |fixture, _| void_events(fixture).await).await;
    with_postgres(void_events).await;
}

async fn void_events(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let moss = moss(fixture, &agent).await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Owner).await.unwrap();

    let reopened = finish_reviewed(&state, &agent, "Reopened request", true).await;
    let reopened_v = relay_accept(
        &state,
        &moss,
        reopened.read.task.task_id.expose(),
        Some(ACCEPT_WORDS),
    )
    .await;
    void_decision(
        &state,
        &fixture.person,
        review_request_id(&reopened),
        &reopened_v.verdict.id,
    )
    .await;

    let standing = finish_reviewed(&state, &agent, "Standing return", true).await;
    let standing_v = relay_accept(
        &state,
        &moss,
        standing.read.task.task_id.expose(),
        Some(ACCEPT_WORDS),
    )
    .await;
    relay_return(&state, &bob, standing.read.task.task_id.expose(), 1, None).await;
    void_decision(
        &state,
        &fixture.person,
        review_request_id(&standing),
        &standing_v.verdict.id,
    )
    .await;

    let events = wait_for_events(&fixture.database, 1, |e| {
        e.kind == "request.decision_voided"
            && e.metadata.get("decision") == Some(&json!(standing_v.verdict.id))
    })
    .await
    .unwrap();
    assert_void_event(
        &events,
        &reopened_v.verdict.id,
        "pending",
        json!(fixture.person.person_id()),
    );
    assert_void_event(&events, &standing_v.verdict.id, "resolved", Value::Null);
}

fn review_request_id(task: &TaskWrite) -> &str {
    &task
        .read
        .task
        .review_request
        .as_ref()
        .unwrap()
        .expect_full()
        .id
}

fn assert_void_event(
    events: &[lorebay_core::Event],
    decision: &str,
    after: &str,
    waits_on_after: Value,
) {
    let ev = events
        .iter()
        .find(|e| {
            e.kind == "request.decision_voided"
                && e.metadata.get("decision") == Some(&json!(decision))
        })
        .unwrap();
    let states = ev.states.as_ref().unwrap();
    assert_eq!(states.before.as_deref(), Some("resolved"));
    assert_eq!(states.after.as_deref(), Some(after));
    assert_eq!(ev.metadata["waits_on_after"], waits_on_after);
}

#[tokio::test]
async fn read_not_me_states_answers_relayed_verdict_targets() {
    with_sqlite(async |fixture, _| verdict_states(fixture).await).await;
    with_postgres(verdict_states).await;
}

async fn verdict_states(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let moss = moss(fixture, &agent).await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Owner).await.unwrap();

    let avail = finish_reviewed(&state, &agent, "Available relay", true).await;
    let avail_v = relay_accept(
        &state,
        &moss,
        avail.read.task.task_id.expose(),
        Some(ACCEPT_WORDS),
    )
    .await;
    let voided = finish_reviewed(&state, &agent, "Voided relay", true).await;
    let voided_v = relay_accept(
        &state,
        &moss,
        voided.read.task.task_id.expose(),
        Some(ACCEPT_WORDS),
    )
    .await;
    let voided_req = review_request_id(&voided);
    void_decision(&state, &fixture.person, voided_req, &voided_v.verdict.id).await;
    let direct = finish_reviewed(&state, &agent, "Direct verdict", true).await;
    let direct_v = relay_accept(
        &state,
        &fixture.person,
        direct.read.task.task_id.expose(),
        None,
    )
    .await;

    let avail_target = decision_target(&avail, &avail_v.verdict.id);
    let voided_target = decision_target(&voided, &voided_v.verdict.id);
    let direct_target = decision_target(&direct, &direct_v.verdict.id);
    let missing = DecisionTarget::Request {
        request_id: Uuid::parse_str(review_request_id(&avail)).unwrap(),
        decision_id: Uuid::now_v7(),
    };
    assert_verdict_states(
        fixture,
        &bob,
        [avail_target, voided_target, direct_target, missing],
    )
    .await;
}

fn decision_target(task: &TaskWrite, decision: &str) -> DecisionTarget {
    DecisionTarget::Request {
        request_id: Uuid::parse_str(review_request_id(task)).unwrap(),
        decision_id: Uuid::parse_str(decision).unwrap(),
    }
}

async fn assert_verdict_states(fixture: &Fixture, bob: &Caller, targets: [DecisionTarget; 4]) {
    let tenant = Uuid::parse_str(&fixture.person.tenant_id).unwrap();
    let ana = Uuid::parse_str(fixture.person.person_id()).unwrap();
    let settings = fixture.state.settings();
    let states = read_not_me_states(&fixture.database, tenant, ana, &targets, settings)
        .await
        .unwrap();
    assert!(
        matches!(states[&targets[0]], NotMeRead::State(_)),
        "{states:?}"
    );
    if let NotMeRead::State(state) = &states[&targets[0]] {
        assert_eq!(state.state, "available");
        assert_eq!(state.mode.as_deref(), Some("preview"));
    }
    assert!(
        matches!(states[&targets[1]], NotMeRead::State(_)),
        "{states:?}"
    );
    if let NotMeRead::State(state) = &states[&targets[1]] {
        assert_eq!(state.state, "voided");
        assert_eq!(
            state.voided_by.as_ref().map(|p| p.id.as_str()),
            Some(fixture.person.person_id())
        );
    }
    assert!(matches!(states[&targets[2]], NotMeRead::Hidden));
    assert!(matches!(states[&targets[3]], NotMeRead::NotFound));
    let bob_states = read_not_me_states(
        &fixture.database,
        tenant,
        Uuid::parse_str(bob.person_id()).unwrap(),
        &targets[..1],
        settings,
    )
    .await
    .unwrap();
    assert!(matches!(bob_states[&targets[0]], NotMeRead::Hidden));
}

#[tokio::test]
async fn delete_task_removes_relayed_verdict_relays_with_and_without_request() {
    with_sqlite(async |fixture, _| delete_relayed_tasks(fixture).await).await;
    with_postgres(delete_relayed_tasks).await;
}

async fn delete_relayed_tasks(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let moss = moss(fixture, &agent).await;
    person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Owner).await.unwrap();

    let with_req = finish_reviewed(&state, &agent, "Relayed with request", true).await;
    relay_accept(
        &state,
        &moss,
        with_req.read.task.task_id.expose(),
        Some(ACCEPT_WORDS),
    )
    .await;
    let with_req_id = with_req.read.task.task_id.expose().to_owned();
    let req_id = review_request_id(&with_req);

    let without_req = finish_reviewed(&state, &agent, "Relayed without request", false).await;
    relay_return(
        &state,
        &moss,
        without_req.read.task.task_id.expose(),
        0,
        Some(RETURN_WORDS),
    )
    .await;
    let without_req_id = without_req.read.task.task_id.expose().to_owned();

    for id in [&with_req_id, &without_req_id] {
        state
            .run_write(async |write| delete_task(write, &fixture.person, task_target(id)).await)
            .await
            .unwrap();
        let err = read_task(
            &state,
            &fixture.person,
            SPACE,
            id,
            Some(TaskInclude::Outline(super::super::helpers::page())),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code(), "task.not_found");
    }
    let req_err = read_person_request(&state, &fixture.person, SPACE, req_id)
        .await
        .unwrap_err();
    assert_eq!(req_err.code(), "person_request.not_found");
}
