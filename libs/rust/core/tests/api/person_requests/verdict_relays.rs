use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use lorebay_core::{
    AcceptTaskInput, ActorChannel, Caller, DecisionTarget, NotMeRead, NotMeRequestInput,
    PersonRequestError, PersonRequestTarget, ReturnTaskInput, SpaceRole, TaskEnding,
    TaskFinishInput, TaskInclude, TaskReason, TaskResultDraft, TaskResultInput, TaskTarget,
    TaskVerdictOutcome, TaskWrite, accept_task, delete_task, finish_task, not_me_request,
    read_not_me_states, read_person_request, read_standing_task_acceptances, read_task,
    return_task,
};
use lorebay_database::begin_read;
use lorebay_messages::Message;
use uuid::Uuid;

use super::super::helpers::{
    Fixture, Gates, OTHER_TENANT_ID, SPACE, new_task, wait_for_events, with_postgres, with_sqlite,
};
use super::super::task_claims::StepClock;
use super::relays::{relay_state, setup};
use super::writes::{member, person};
use crate::request_reads::RequestReadExt;
use delivery::finish_next;
use task_not_me::{verdict_task_id, void_task_verdict};

const ACCEPT_WORDS: &str = "Accept the result, it covers everything.";
const RETURN_WORDS: &str = "Please send this back for another pass.";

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
    relay_accept_version(state, caller, task_id, 1, quote).await
}

async fn relay_accept_version(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    task_id: &str,
    version: i64,
    quote: Option<&str>,
) -> TaskVerdictOutcome {
    let input = AcceptTaskInput::builder()
        .version(version)
        .quote(quote.map(str::to_owned))
        .build();
    state
        .run_write(async |write| accept_task(write, caller, task_target(task_id), input).await)
        .await
        .unwrap()
}

pub(crate) async fn relay_return(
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

pub(crate) async fn void_decision(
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
                    held: None,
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
                    held: None,
                    confirm: Some(true),
                    preview: Some(preview.iter().map(Message::english).collect()),
                },
            )
            .await
        })
        .await
        .unwrap();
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
    task_not_me::assert_standalone_states(
        fixture,
        (&state, &agent, &moss, &bob),
        &avail_v.verdict.id,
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

#[tokio::test]
async fn read_standing_task_acceptances_restores_acceptance_when_relayed_return_is_voided() {
    with_sqlite(async |fixture, _| restores_acceptance(fixture).await).await;
    with_postgres(restores_acceptance).await;
}

async fn restores_acceptance(fixture: &Fixture) {
    fixture.space().await;
    let t1 = DateTime::from_timestamp(Utc::now().timestamp() + 1, 0).unwrap();
    let clock = Arc::new(StepClock::at(SystemTime::from(t1)));
    let (state, maker) = relay_state(
        fixture,
        Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        },
    );
    let relayer = moss(fixture, &maker).await;
    let sam = person(fixture, "sam").await.unwrap();
    member(fixture, "sam", SpaceRole::Owner).await.unwrap();
    let delivered = finish_reviewed(&state, &maker, "Restored acceptance", false).await;
    let id = delivered.read.task.task_id.expose();
    let accepted = relay_accept(&state, &sam, id, None).await;
    let task_uuid = verdict_task_id(fixture, &accepted.verdict.id).await;

    clock.advance(60);
    let returned = relay_return(
        &state,
        &relayer,
        id,
        accepted.review_revision,
        Some(RETURN_WORDS),
    )
    .await;
    let tenant = Uuid::parse_str(&fixture.person.tenant_id).unwrap();
    let during_return = read_standing_task_acceptances(&fixture.database, tenant, &[task_uuid])
        .await
        .unwrap();
    assert!(during_return.is_empty(), "{during_return:?}");

    clock.advance(60);
    void_task_verdict(&state, &fixture.person, id, &returned.verdict.id).await;
    let restored = read_standing_task_acceptances(&fixture.database, tenant, &[task_uuid])
        .await
        .unwrap();
    assert_eq!(restored.len(), 1, "{restored:?}");
    let items = &restored[&task_uuid];
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0].verdict_id,
        Uuid::parse_str(&accepted.verdict.id).unwrap()
    );
    assert_eq!(items[0].decided_at, t1);
    assert!(!items[0].own_party);
}

#[tokio::test]
async fn read_standing_task_acceptances_omits_voided_acceptance_across_versions() {
    with_sqlite(async |fixture, _| omits_voided_across_versions(fixture).await).await;
    with_postgres(omits_voided_across_versions).await;
}

async fn omits_voided_across_versions(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    let delivered = finish_reviewed(&state, &maker, "Two versions", false).await;
    let id = delivered.read.task.task_id.expose();
    let v1_accepted = relay_accept(&state, &relayer, id, Some(ACCEPT_WORDS)).await;
    let v1_returned = relay_return(
        &state,
        &relayer,
        id,
        v1_accepted.review_revision,
        Some(RETURN_WORDS),
    )
    .await;
    finish_next(&state, &maker, id, None).await;
    let v2_accepted = relay_accept_version(&state, &fixture.person, id, 2, None).await;
    let task_uuid = verdict_task_id(fixture, &v1_accepted.verdict.id).await;

    void_task_verdict(&state, &fixture.person, id, &v1_returned.verdict.id).await;
    let tenant = Uuid::parse_str(&fixture.person.tenant_id).unwrap();
    let both = read_standing_task_acceptances(&fixture.database, tenant, &[task_uuid])
        .await
        .unwrap();
    assert_eq!(
        both[&task_uuid]
            .iter()
            .map(|item| item.verdict_id)
            .collect::<Vec<_>>(),
        vec![
            Uuid::parse_str(&v1_accepted.verdict.id).unwrap(),
            Uuid::parse_str(&v2_accepted.verdict.id).unwrap(),
        ]
    );

    void_task_verdict(&state, &fixture.person, id, &v1_accepted.verdict.id).await;
    let only_v2 = read_standing_task_acceptances(&fixture.database, tenant, &[task_uuid])
        .await
        .unwrap();
    let items = &only_v2[&task_uuid];
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0].verdict_id,
        Uuid::parse_str(&v2_accepted.verdict.id).unwrap()
    );
    assert_eq!(
        items[0].version_id,
        accepted_event_version_id(fixture, &v2_accepted.verdict.id).await
    );
    assert!(items[0].own_party);
}

async fn accepted_event_version_id(fixture: &Fixture, decision: &str) -> Uuid {
    let matches = |event: &lorebay_core::Event| {
        event.kind == "task.accepted"
            && event
                .metadata
                .get("decision")
                .and_then(serde_json::Value::as_str)
                == Some(decision)
    };
    let events = wait_for_events(&fixture.database, 1, matches)
        .await
        .unwrap();
    let version = events.iter().find(|event| matches(event)).unwrap().metadata["version_id"]
        .as_str()
        .unwrap();
    Uuid::parse_str(version).unwrap()
}

#[tokio::test]
async fn read_standing_task_acceptances_reads_batch_within_tenant() {
    with_sqlite(async |fixture, _| reads_batch_within_tenant(fixture).await).await;
    with_postgres(reads_batch_within_tenant).await;
}

async fn reads_batch_within_tenant(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    let task_a = finish_reviewed(&state, &maker, "Batch A", false).await;
    let a_id = task_a.read.task.task_id.expose();
    let a_accepted = relay_accept(&state, &fixture.person, a_id, None).await;
    let a_uuid = verdict_task_id(fixture, &a_accepted.verdict.id).await;

    let task_b = finish_reviewed(&state, &maker, "Batch B", false).await;
    let b_id = task_b.read.task.task_id.expose();
    let b_accepted = relay_accept(&state, &relayer, b_id, Some(ACCEPT_WORDS)).await;
    let b_uuid = verdict_task_id(fixture, &b_accepted.verdict.id).await;
    void_task_verdict(&state, &fixture.person, b_id, &b_accepted.verdict.id).await;

    let task_c = finish_reviewed(&state, &maker, "Batch C", false).await;
    let c_key = task_c.read.task.key.as_str();
    let is_c_finished = |event: &lorebay_core::Event| {
        event.kind == "task.finished"
            && event
                .refs
                .record
                .as_ref()
                .and_then(|record| record.key.as_deref())
                == Some(c_key)
    };
    let c_events = wait_for_events(&fixture.database, 1, is_c_finished)
        .await
        .unwrap();
    let c_uuid = c_events
        .iter()
        .find(|event| is_c_finished(event))
        .unwrap()
        .refs
        .record
        .as_ref()
        .unwrap()
        .id;

    let tx = begin_read(&fixture.database).await.unwrap();
    let tenant = Uuid::parse_str(&fixture.person.tenant_id).unwrap();
    let batch = read_standing_task_acceptances(&tx, tenant, &[a_uuid, b_uuid, c_uuid, a_uuid])
        .await
        .unwrap();
    assert_eq!(batch.keys().copied().collect::<Vec<_>>(), vec![a_uuid]);
    assert_eq!(batch[&a_uuid].len(), 1);
    assert_eq!(
        batch[&a_uuid][0].verdict_id,
        Uuid::parse_str(&a_accepted.verdict.id).unwrap()
    );

    let other_tenant = Uuid::parse_str(OTHER_TENANT_ID).unwrap();
    let cross = read_standing_task_acceptances(&tx, other_tenant, &[a_uuid, b_uuid])
        .await
        .unwrap();
    assert!(cross.is_empty(), "{cross:?}");
}

mod delivery;
mod task_not_me;
