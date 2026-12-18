use lorebay_core::RemovalConfirmation;
use lorebay_core::{
    Caller, CreatedTask, DeclineReason, DisplayNameChange, KnowledgeChanges, KnowledgeTarget,
    KnowledgeWriteOutcome, LibraryState, NewKnowledgeEntry, PersonGrantChanges,
    PersonRequestContent, PersonRequestError, PersonRequestFilters, PersonRequestRejection,
    PersonRequestRevision, PersonRequestSource, PersonRequestStatus, SpaceRole,
    SubmittedPersonRequest, TaskTarget, TenantKind, VersionedKnowledgeTarget,
    approve_person_request, change_person_grants, change_space_member_role, create_knowledge_entry,
    delete_knowledge_entry, list_person_requests, read_knowledge_entry, read_person_request,
    read_person_request_by_proposal_id, reject_person_request, remove_person, remove_space_member,
    revise_person_request, submit_person_request,
};
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use tokio::{task::JoinHandle, time::timeout};
use uuid::Uuid;

use super::super::events::{WAIT, eventually};
use super::super::helpers::{
    Fixture, Gates, Pause, SPACE, TIMEOUT, new_task, next_pid, page, target, with_postgres,
};
use super::writes::{create, grants, member, person, proposal, rejection, role, submitted_hash};

#[derive(Clone, Copy)]
enum Mutation {
    Approve,
    Decline,
    Revise,
}

#[tokio::test]
async fn proposal_mutations_share_membership_order_with_role_loss() {
    for (mutation, role_first) in [
        (Mutation::Approve, false),
        (Mutation::Approve, true),
        (Mutation::Decline, false),
        (Mutation::Decline, true),
        (Mutation::Revise, false),
        (Mutation::Revise, true),
    ] {
        with_postgres(async |fixture| {
            let (caller, submitted) = mutation_subject(fixture, mutation).await;
            let held = Pause::default();
            let first = fixture.state_with(Gates {
                before_commit: Some(held.gate()),
                ..Gates::default()
            });
            let (second, mut pid) = fixture.state_reporting_pid();
            if role_first {
                let losing = lose_role(first, fixture.person.clone());
                held.reached().await;
                let deciding = mutate(second, caller.clone(), submitted.clone(), mutation);
                fixture.wait_for_lock(next_pid(&mut pid).await).await;
                held.release();
                losing.await.unwrap().unwrap();
                assert_eq!(
                    deciding.await.unwrap().unwrap_err().code(),
                    "access.role_not_allowed"
                );
            } else {
                let deciding = mutate(first, caller.clone(), submitted.clone(), mutation);
                held.reached().await;
                let losing = lose_role(second, fixture.person.clone());
                fixture.wait_for_lock(next_pid(&mut pid).await).await;
                held.release();
                deciding.await.unwrap().unwrap();
                losing.await.unwrap().unwrap();
            }
            assert_mutation_outcome(fixture, &submitted, mutation, role_first).await;
        })
        .await;
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one race covers both orderings and complete departure readback"
)]
async fn task_submission_rechecks_membership_and_new_parent_passes_in_role_write() {
    for role_first in [false, true] {
        with_postgres(async |fixture| {
            let (agent, task) = opening_subject(fixture).await;
            let held = Pause::default();
            let first = fixture.state_with(Gates {
                before_commit: Some(held.gate()),
                ..Gates::default()
            });
            let (second, mut pid) = fixture.state_reporting_pid();
            let submitted = if role_first {
                let losing = lose_role(first, fixture.person.clone());
                held.reached().await;
                let submitting = submit_task(second, agent.clone(), task.clone());
                fixture.wait_for_lock(next_pid(&mut pid).await).await;
                held.release();
                losing.await.unwrap().unwrap();
                let error = submitting.await.unwrap().unwrap_err();
                assert_eq!(error.code(), "access.role_not_allowed");
                None
            } else {
                let submitting = submit_task(first, agent.clone(), task.clone());
                held.reached().await;
                let losing = lose_role(second, fixture.person.clone());
                fixture.wait_for_lock(next_pid(&mut pid).await).await;
                held.release();
                let submitted = submitting.await.unwrap().unwrap();
                losing.await.unwrap().unwrap();
                Some(submitted)
            };
            if let Some(submitted) = submitted {
                let current = read_person_request(
                    &fixture.state,
                    &fixture.person,
                    SPACE,
                    &submitted.person_request.details.id,
                )
                .await
                .unwrap();
                assert_eq!(current.details.status, PersonRequestStatus::Withdrawn);
                assert_eq!(
                    current.details.cause.as_deref(),
                    Some("sponsor_role_changed")
                );
                assert!(current.details.waits_on.is_none());
                assert!(current.details.assignments.is_empty());
                assert!(current.decided_at.is_some());
                assert_eq!(
                    current.details.proposals[0].status,
                    PersonRequestStatus::Withdrawn
                );
                assert_eq!(current.details.proposals.len(), 1);
            } else {
                let listed = list_person_requests(
                    &fixture.state,
                    &fixture.person,
                    SPACE,
                    page(),
                    PersonRequestFilters::new(None, None).unwrap(),
                )
                .await
                .unwrap();
                assert_eq!(listed.items.len(), 1);
            }
        })
        .await;
    }
}

async fn opening_subject(fixture: &Fixture) -> (Caller, String) {
    fixture.space().await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Admin).await.unwrap();
    proposal(fixture, &fixture.person, "Advance rotation")
        .await
        .unwrap();
    let agent = fixture.agent_named(&bob, "Writer").await;
    let task = new_task(&fixture.state, &agent, "Concurrent opening").await;
    (agent, task.task_id.expose().to_owned())
}

#[tokio::test]
async fn final_decision_and_append_close_only_the_completed_parent() {
    for decide_first in [false, true] {
        with_postgres(async |fixture| {
            fixture.space().await;
            let task = fixture.task("Finish or append").await;
            let initial = initial_waiting(fixture, &task).await;
            let held = Pause::default();
            let first = fixture.state_with(Gates {
                before_commit: Some(held.gate()),
                ..Gates::default()
            });
            let (second, mut pid) = fixture.state_reporting_pid();
            let appended = if decide_first {
                let deciding = mutate(
                    first,
                    fixture.person.clone(),
                    initial.clone(),
                    Mutation::Approve,
                );
                held.reached().await;
                let appending = submit_task(
                    second,
                    fixture.agent.clone(),
                    task.task_id.expose().to_owned(),
                );
                fixture.wait_for_lock(next_pid(&mut pid).await).await;
                held.release();
                deciding.await.unwrap().unwrap();
                appending.await.unwrap().unwrap()
            } else {
                let appending = submit_task(
                    first,
                    fixture.agent.clone(),
                    task.task_id.expose().to_owned(),
                );
                held.reached().await;
                let deciding = mutate(
                    second,
                    fixture.person.clone(),
                    initial.clone(),
                    Mutation::Approve,
                );
                fixture.wait_for_lock(next_pid(&mut pid).await).await;
                held.release();
                let appended = appending.await.unwrap().unwrap();
                deciding.await.unwrap().unwrap();
                appended
            };
            assert_append_outcome(fixture, &task, &initial, &appended, decide_first).await;
            holding_request_race(fixture, decide_first, QaWrite::Ask).await;
            holding_request_race(fixture, decide_first, QaWrite::End).await;
            holding_request_race(fixture, decide_first, QaWrite::Resolve).await;
        })
        .await;
    }
}

#[derive(Clone, Copy)]
enum QaWrite {
    Ask,
    End,
    Resolve,
}

#[expect(
    clippy::too_many_lines,
    reason = "each lock-observed race checks both serialized outcomes and the task readback"
)]
async fn holding_request_race(fixture: &Fixture, resolve_first: bool, other: QaWrite) {
    let task = fixture.task("Serialized request changes").await;
    let q = super::questions::question(
        fixture,
        &fixture.agent,
        &fixture.person,
        serde_json::json!({"question":"Proceed?","task_id":task.task_id,"wait":true}),
    )
    .await
    .unwrap();
    let second = if matches!(other, QaWrite::Resolve) {
        Some(
            super::questions::question(
                fixture,
                &fixture.agent,
                &fixture.person,
                serde_json::json!({"question":"Approve route?","task_id":task.task_id,"wait":true}),
            )
            .await
            .unwrap()
            .request
            .details
            .id,
        )
    } else {
        None
    };
    let held = Pause::default();
    let first = fixture.state_with(Gates {
        before_commit: Some(held.gate()),
        ..Gates::default()
    });
    let (second_state, mut pid) = fixture.state_reporting_pid();
    let operations = if resolve_first {
        [QaWrite::Resolve, other]
    } else {
        [other, QaWrite::Resolve]
    };
    let first_request = if !resolve_first && matches!(other, QaWrite::Resolve) {
        second.as_deref().unwrap()
    } else {
        &q.request.details.id
    };
    let first_write = qa_write(
        first,
        (&fixture.agent, &fixture.person),
        task.task_id.expose(),
        first_request,
        operations[0],
    );
    held.reached().await;
    let second_request = if resolve_first && matches!(other, QaWrite::Resolve) {
        second.as_deref().unwrap()
    } else {
        &q.request.details.id
    };
    let second_write = qa_write(
        second_state,
        (&fixture.agent, &fixture.person),
        task.task_id.expose(),
        second_request,
        operations[1],
    );
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    held.release();
    first_write.await.unwrap().unwrap();
    let result = second_write.await.unwrap();
    if matches!(other, QaWrite::End) && !resolve_first {
        assert_eq!(
            result
                .unwrap_err()
                .downcast_ref::<PersonRequestError>()
                .unwrap()
                .code(),
            "request.already_withdrawn"
        );
    } else {
        result.unwrap();
    }
    let read = fixture.read(&task).await;
    assert_eq!(
        read.task.state.as_str(),
        match other {
            QaWrite::Ask => "waiting",
            QaWrite::End => "done",
            QaWrite::Resolve => "working",
        }
    );
    assert_eq!(
        read.waiting_requests.len(),
        usize::from(matches!(other, QaWrite::Ask))
    );
}

fn qa_write(
    state: LibraryState,
    (agent, person): (&Caller, &Caller),
    task: &str,
    request: &str,
    operation: QaWrite,
) -> JoinHandle<anyhow::Result<()>> {
    let (agent, person, task, request) = (
        agent.clone(),
        person.clone(),
        task.to_owned(),
        request.to_owned(),
    );
    tokio::spawn(async move {
        state.run_write(async |write| {
            match operation {
                QaWrite::Ask => { lorebay_core::ask_question(write, &agent, SPACE, serde_json::from_value(serde_json::json!({"to":person.person_id,"question":"Another question?","task_id":task,"wait":true}))?).await?; }
                QaWrite::End => {
                    lorebay_core::finish_task(
                        write,
                        &agent,
                        TaskTarget {
                            path_space: None,
                            task_id: &task,
                        },
                        lorebay_core::TaskFinishInput {
                            title: None,
                            result: Some(lorebay_core::TaskResultInput::try_new(
                                lorebay_core::TaskResultDraft::builder()
                                    .headline(Some("Done".to_owned()))
                                    .build(),
                            )?),
                            review: None,
                            reviewer: None,
                            ending: lorebay_core::TaskEnding::Done,
                        },
                    )
                    .await?;
                }
                QaWrite::Resolve => { lorebay_core::answer_request(write, &person, SPACE, &request, serde_json::from_value(serde_json::json!({"text":"Proceed"}))?).await?; }
            }
            Ok::<_, anyhow::Error>(())
        }).await
    })
}

async fn initial_waiting(
    fixture: &Fixture,
    task: &lorebay_core::CreatedTask,
) -> SubmittedPersonRequest {
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(task)),
                create("Initial")?,
            )
            .await
        })
        .await
        .unwrap()
}

async fn assert_append_outcome(
    fixture: &Fixture,
    task: &lorebay_core::CreatedTask,
    initial: &SubmittedPersonRequest,
    appended: &SubmittedPersonRequest,
    decide_first: bool,
) {
    let original = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &initial.person_request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(
        original.details.proposals[0].status,
        PersonRequestStatus::Approved
    );
    assert_eq!(
        original.details.status == PersonRequestStatus::Resolved,
        decide_first
    );
    assert_eq!(
        original.details.id == appended.person_request.details.id,
        !decide_first
    );
    assert_eq!(
        original.details.proposals.len(),
        if decide_first { 1 } else { 2 }
    );
    assert_eq!(fixture.read(task).await.task.state.as_str(), "working");
    let current = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &appended.person_request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(current.details.status, PersonRequestStatus::Pending);
    assert_eq!(
        current.details.proposals.last().unwrap().status,
        PersonRequestStatus::Pending
    );
}

#[tokio::test]
async fn grant_changes_and_departure_choose_successors_in_their_commit_order() {
    with_postgres(async |fixture| promotion_during_departure(fixture).await).await;
    for grant_first in [false, true] {
        with_postgres(async |fixture| {
            fixture.space().await;
            let bob = person(fixture, "bob").await.unwrap();
            let carol = person(fixture, "carol").await.unwrap();
            grants(fixture, &bob, Some("first")).await.unwrap();
            grants(fixture, &carol, Some("fallback")).await.unwrap();
            let request = proposal(fixture, &fixture.person, "Take over")
                .await
                .unwrap();
            let held = Pause::default();
            let first = fixture.state_with(Gates {
                before_commit: Some(held.gate()),
                ..Gates::default()
            });
            let (second, mut pid) = fixture.state_reporting_pid();
            if grant_first {
                let granting = change_grant(first, bob.clone());
                held.reached().await;
                let leaving = depart(second, fixture.person.clone());
                fixture.wait_for_lock(next_pid(&mut pid).await).await;
                held.release();
                granting.await.unwrap().unwrap();
                leaving.await.unwrap().unwrap();
            } else {
                let leaving = depart(first, fixture.person.clone());
                held.reached().await;
                let granting = change_grant(second, bob.clone());
                fixture.wait_for_lock(next_pid(&mut pid).await).await;
                held.release();
                leaving.await.unwrap().unwrap();
                granting.await.unwrap().unwrap();
            }
            assert_eq!(role(fixture, &bob).await.unwrap(), Some(SpaceRole::Owner));
            assert_eq!(
                role(fixture, &carol).await.unwrap(),
                grant_first.then_some(SpaceRole::Owner)
            );
            let passed = read_person_request(
                &fixture.state,
                &bob,
                SPACE,
                &request.person_request.details.id,
            )
            .await
            .unwrap();
            assert_eq!(passed.details.waits_on.as_ref().unwrap().id, bob.person_id);
            assert_eq!(passed.details.assignments.len(), 1);
        })
        .await;
    }
}

fn change_grant(state: LibraryState, person: Caller) -> JoinHandle<anyhow::Result<()>> {
    tokio::spawn(async move {
        state
            .run_write(async |write| {
                change_person_grants(
                    write,
                    &person.tenant_id,
                    TenantKind::Org,
                    &person.person_id,
                    PersonGrantChanges::new(Some(Some("fallback".into())))?,
                )
                .await
            })
            .await?;
        Ok(())
    })
}

fn depart(state: LibraryState, person: Caller) -> JoinHandle<anyhow::Result<()>> {
    tokio::spawn(async move {
        state
            .run_write(async |write| {
                remove_person(write, &person.tenant_id, &person.person_id).await
            })
            .await?;
        Ok(())
    })
}

async fn mutation_subject(
    fixture: &Fixture,
    mutation: Mutation,
) -> (Caller, SubmittedPersonRequest) {
    fixture.space().await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Admin).await.unwrap();
    proposal(fixture, &fixture.person, "Advance rotation")
        .await
        .unwrap();
    let agent = fixture.agent_named(&bob, "Writer").await;
    let task = new_task(&fixture.state, &agent, "A locked proposal").await;
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &agent,
                PersonRequestSource::Task(target(&task)),
                create("First")?,
            )
            .await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &agent,
                PersonRequestSource::Task(target(&task)),
                create("Second")?,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(
        submitted
            .person_request
            .details
            .waits_on
            .as_ref()
            .unwrap()
            .id,
        bob.person_id
    );
    let caller = if matches!(mutation, Mutation::Revise) {
        agent
    } else {
        bob
    };
    (caller, submitted)
}

async fn assert_mutation_outcome(
    fixture: &Fixture,
    submitted: &SubmittedPersonRequest,
    mutation: Mutation,
    role_first: bool,
) {
    let current = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &submitted.person_request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(current.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        current.details.cause.as_deref(),
        Some("sponsor_role_changed")
    );
    assert!(current.details.waits_on.is_none());
    assert!(current.details.assignments.is_empty());
    assert!(current.decided_at.is_some());
    let expected = match (role_first, mutation) {
        (false, Mutation::Approve) => PersonRequestStatus::Approved,
        (false, Mutation::Decline) => PersonRequestStatus::Rejected,
        _ => PersonRequestStatus::Withdrawn,
    };
    assert_eq!(current.details.proposals[0].status, expected);
    assert_eq!(
        current.details.proposals[0].revision,
        if !role_first && matches!(mutation, Mutation::Revise) {
            2
        } else {
            1
        }
    );
    assert_eq!(
        current.details.proposals[1].status,
        PersonRequestStatus::Withdrawn
    );
}

fn lose_role(
    state: LibraryState,
    owner: Caller,
) -> JoinHandle<Result<(), lorebay_core::SpaceMemberError>> {
    tokio::spawn(async move {
        change_space_member_role(&state, &owner, SPACE, "bob", SpaceRole::Viewer)
            .await
            .map(|_| ())
    })
}

fn mutate(
    state: LibraryState,
    caller: Caller,
    request: SubmittedPersonRequest,
    mutation: Mutation,
) -> JoinHandle<Result<(), PersonRequestError>> {
    tokio::spawn(async move {
        state
            .run_write(async |write| match mutation {
                Mutation::Approve => approve_person_request(
                    write,
                    &caller,
                    SPACE,
                    &request.proposal_ids[0],
                    submitted_hash(&request, 0),
                )
                .await
                .map(|_| ()),
                Mutation::Decline => reject_person_request(
                    write,
                    &caller,
                    SPACE,
                    &request.proposal_ids[0],
                    rejection(submitted_hash(&request, 0), "Unneeded")?,
                )
                .await
                .map(|_| ()),
                Mutation::Revise => revise_person_request(
                    write,
                    &caller,
                    SPACE,
                    &request.person_request.details.id,
                    PersonRequestRevision {
                        proposal_id: request.proposal_ids[0].clone(),
                        changes: Some(KnowledgeChanges::new(
                            None,
                            DisplayNameChange::Keep,
                            Some("Revised".into()),
                            None,
                            None,
                        )?),
                    },
                )
                .await
                .map(|_| ()),
            })
            .await
    })
}

fn submit_task(
    state: LibraryState,
    caller: Caller,
    task: String,
) -> JoinHandle<Result<SubmittedPersonRequest, PersonRequestError>> {
    tokio::spawn(async move {
        state
            .run_write(async |write| {
                submit_person_request(
                    write,
                    &caller,
                    PersonRequestSource::Task(TaskTarget {
                        path_space: Some(SPACE),
                        task_id: &task,
                    }),
                    create("Concurrent")?,
                )
                .await
            })
            .await
    })
}

async fn promotion_during_departure(fixture: &Fixture) {
    fixture.space().await;
    let bob = person(fixture, "bob").await.unwrap();
    let carol = person(fixture, "carol").await.unwrap();
    member(fixture, "bob", SpaceRole::Admin).await.unwrap();
    member(fixture, "carol", SpaceRole::Admin).await.unwrap();
    let request = proposal(fixture, &carol, "Keep an Owner").await.unwrap();
    let held = Pause::default();
    let first = fixture.state_with(Gates {
        before_commit: Some(held.gate()),
        ..Gates::default()
    });
    let alice = fixture.person.clone();
    let promoting = tokio::spawn(async move {
        change_space_member_role(&first, &alice, SPACE, "bob", SpaceRole::Owner).await
    });
    held.reached().await;
    let (second, mut pid) = fixture.state_reporting_pid();
    let alice = fixture.person.clone();
    let leaving = tokio::spawn(async move {
        remove_space_member(
            &second,
            &alice,
            SPACE,
            "alice",
            RemovalConfirmation::Confirmed,
        )
        .await
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    let (third, mut pid) = fixture.state_reporting_pid();
    let departing = depart(third, bob);
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    held.release();
    promoting.await.unwrap().unwrap();
    leaving.await.unwrap().unwrap();
    departing.await.unwrap().unwrap();
    assert_eq!(role(fixture, &carol).await.unwrap(), Some(SpaceRole::Owner));
    let passed = read_person_request(
        &fixture.state,
        &carol,
        SPACE,
        &request.person_request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(
        passed.details.waits_on.as_ref().unwrap().id,
        carol.person_id
    );
    assert_eq!(
        passed.details.assignments.last().unwrap().cause,
        "person_removed"
    );
}

#[tokio::test]
async fn question_answer_serializes_different_picks_and_repeats_identical_pick() {
    for same in [false, true] {
        with_postgres(async |fixture| pick_race(fixture, same).await).await;
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one concurrent pick scenario includes publication and exact event-count readback"
)]
async fn pick_race(fixture: &Fixture, same: bool) {
    fixture.space().await;
    let asked = super::questions::hold_question(fixture, &fixture.person)
        .await
        .unwrap();
    let id = asked.request.details.id;
    let words = serde_json::to_value(&asked.request.details.words).unwrap();
    let options = &words["options"];
    let first_option = options[0]["id"].as_str().unwrap().to_owned();
    let second_option = options[usize::from(!same)]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let pause = Pause::default();
    let first = fixture.state_with(Gates {
        before_commit: Some(pause.gate()),
        ..Gates::default()
    });
    let (second, mut pid) = fixture.state_reporting_pid();
    let winner = race_pick(first, &fixture.person, &id, first_option);
    pause.reached().await;
    let contender = race_pick(second, &fixture.person, &id, second_option);
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    pause.release();
    winner.await.unwrap().unwrap();
    let contender = contender.await.unwrap();
    if same {
        contender.unwrap();
    } else {
        assert_eq!(contender.unwrap_err().code(), "request.already_decided");
    }
    assert!(
        eventually(WAIT, async || {
            super::questions::request_events(fixture)
                .await
                .unwrap()
                .iter()
                .any(|event| {
                    event.kind == "request.resolved"
                        && event
                            .refs
                            .record
                            .as_ref()
                            .is_some_and(|record| record.id.to_string() == id)
                })
        })
        .await
    );
    let events = super::questions::request_events(fixture).await.unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == "request.resolved"
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|record| record.id.to_string() == id))
            .count(),
        1
    );
}

fn race_pick(
    state: LibraryState,
    caller: &Caller,
    id: &str,
    option: String,
) -> JoinHandle<Result<lorebay_core::DecidedRequest, PersonRequestError>> {
    let caller = caller.clone();
    let id = id.to_owned();
    tokio::spawn(async move {
        state
            .run_write(async |write| {
                lorebay_core::answer_request(
                    write,
                    &caller,
                    SPACE,
                    &id,
                    lorebay_core::RequestAnswer::builder()
                        .option(Some(option))
                        .build(),
                )
                .await
            })
            .await
    })
}

#[tokio::test]
async fn question_settlement_jobs_and_late_answers_record_one_deadline_decision() {
    for kind in ["job", "answer", "undo"] {
        with_postgres(async |fixture| settlement_race(fixture, kind).await).await;
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one controlled row-lock race includes job startup, contender observation and deadline event readback"
)]
async fn settlement_race(fixture: &Fixture, kind: &str) {
    fixture.space().await;
    let holder = Caller {
        channel: Some(lorebay_core::ActorChannel::Web),
        ..fixture.person.clone()
    };
    let asked = super::questions::hold_question(fixture, &holder)
        .await
        .unwrap();
    let id = asked.request.details.id;
    let words = serde_json::to_value(&asked.request.details.words).unwrap();
    let option = &words["options"][0]["id"];
    super::questions::answer(
        fixture,
        &holder,
        &id,
        serde_json::json!({"option":option,"hold":true}),
    )
    .await
    .unwrap();
    let deadline = super::questions::backdate(fixture, &id).await.unwrap();
    let pause = Pause::default();
    let first_state = fixture.state_with(Gates {
        before_commit_number: Some((1, pause.gate())),
        ..Gates::default()
    });
    let first = super::questions::settlement_job_with(fixture, first_state)
        .await
        .unwrap();
    pause.reached().await;
    let (second, mut pid) = fixture.state_reporting_pid();
    let (job, deciding) = if kind == "job" {
        (
            Some(
                super::questions::settlement_job_with(fixture, second)
                    .await
                    .unwrap(),
            ),
            None,
        )
    } else {
        let caller = holder.clone();
        let request_id = id.clone();
        let input = if kind == "answer" {
            lorebay_core::RequestAnswer::builder()
                .text(Some("Late answer".into()))
                .build()
        } else {
            lorebay_core::RequestAnswer::builder()
                .undo(Some(true))
                .build()
        };
        let deciding = tokio::spawn(async move {
            second
                .run_write(async |write| {
                    lorebay_core::answer_request(write, &caller, SPACE, &request_id, input).await
                })
                .await
        });
        (None, Some(deciding))
    };
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    pause.release();
    if let Some(deciding) = deciding {
        assert_eq!(
            deciding.await.unwrap().unwrap_err().code(),
            "request.already_decided"
        );
    }
    assert!(
        eventually(WAIT, async || super::questions::request_events(fixture)
            .await
            .unwrap()
            .iter()
            .any(|event| event.kind == "request.resolved"))
        .await
    );
    assert!(
        timeout(TIMEOUT, first.stop()).await.is_ok(),
        "settlement runner stop stalled after the first commit"
    );
    if let Some(job) = job {
        job.stop().await;
    }
    let events = super::questions::request_events(fixture).await.unwrap();
    let events = events
        .iter()
        .filter(|event| event.kind == "request.resolved")
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].occurred_at, deadline);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Keeps the lock interleaving and both parent outcomes together."
)]
async fn task_submission_opens_fresh_parent_after_entry_removal_settles_its_parent() {
    with_postgres(async |fixture| {
        let (task, original) = deletion_submission_subject(fixture).await;
        let held = Pause::default();
        let deleting_state = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            ..Gates::default()
        });
        let owner = fixture.person.clone();
        let deleting = tokio::spawn(async move {
            deleting_state
                .run_write(async |write| {
                    delete_knowledge_entry(
                        write,
                        &owner,
                        SPACE,
                        VersionedKnowledgeTarget::new(
                            KnowledgeTarget::from_reference("K-1".into())?,
                            1,
                        )?,
                    )
                    .await
                })
                .await
        });
        held.reached().await;
        let (state, mut pid) = fixture.state_reporting_pid();
        let agent = fixture.agent.clone();
        let task_id = task.task_id.expose().to_owned();
        let submitting = tokio::spawn(async move {
            state
                .run_write(async |write| {
                    submit_person_request(
                        write,
                        &agent,
                        PersonRequestSource::Task(TaskTarget {
                            path_space: None,
                            task_id: &task_id,
                        }),
                        change_proposal("K-2"),
                    )
                    .await
                })
                .await
        });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        deleting.await.unwrap().unwrap();
        let appended = submitting.await.unwrap().unwrap();
        assert_ne!(
            appended.person_request.details.id,
            original.person_request.details.id
        );
        assert_eq!(
            appended.person_request.details.status,
            PersonRequestStatus::Pending
        );
        assert_eq!(
            read_person_request(
                &fixture.state,
                &fixture.person,
                SPACE,
                &original.person_request.details.id
            )
            .await
            .unwrap()
            .details
            .status,
            PersonRequestStatus::Stale
        );
    })
    .await;
}

fn change_proposal(key: &str) -> PersonRequestContent {
    PersonRequestContent::Change {
        target: VersionedKnowledgeTarget::new(
            KnowledgeTarget::from_reference(key.into()).unwrap(),
            1,
        )
        .unwrap(),
        changes: KnowledgeChanges::new(
            None,
            DisplayNameChange::Keep,
            None,
            Some("Proposed".into()),
            None,
        )
        .unwrap(),
        rationale: Some("Improve the guide".into()),
    }
}

async fn deletion_submission_subject(fixture: &Fixture) -> (CreatedTask, SubmittedPersonRequest) {
    fixture.space().await;
    let task = fixture.task("Update guides").await;
    for path in ["Removed", "Surviving"] {
        fixture
            .state
            .run_write(async |write| {
                create_knowledge_entry(
                    write,
                    &fixture.person,
                    SPACE,
                    NewKnowledgeEntry::new(path.into(), None, "Summary".into(), "Body".into())?,
                )
                .await
            })
            .await
            .unwrap();
    }
    let source = target(&task);
    let original = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Task(source),
                change_proposal("K-1"),
            )
            .await
        })
        .await
        .unwrap();
    (task, original)
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Keeps both approvals, lock observation and final merged readback together."
)]
async fn concurrent_disjoint_approvals_rebase_and_refuse_the_old_hash() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let first = super::prepare_change(&fixture.state, &fixture.person)
            .await
            .unwrap();
        let (first_parent, _) =
            read_person_request_by_proposal_id(&fixture.state, &fixture.person, &first)
                .await
                .unwrap();
        let first_hash = first_parent.details.proposals[0].hash.clone();
        let summary = fixture
            .state
            .run_write(async |write| {
                submit_person_request(
                    write,
                    &fixture.person,
                    PersonRequestSource::Space(SPACE),
                    PersonRequestContent::Change {
                        target: VersionedKnowledgeTarget::new(
                            KnowledgeTarget::from_reference("K-1".into())?,
                            1,
                        )?,
                        changes: KnowledgeChanges::new(
                            None,
                            DisplayNameChange::Keep,
                            Some("Concurrent summary".into()),
                            None,
                            None,
                        )?,
                        rationale: None,
                    },
                )
                .await
            })
            .await
            .unwrap();
        let old_hash = submitted_hash(&summary, 0);
        let second_id = summary.proposal_ids[0].clone();
        let held = Pause::default();
        let first_state = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            ..Gates::default()
        });
        let owner = fixture.person.clone();
        let applying = tokio::spawn(async move {
            first_state
                .run_write(async |write| {
                    approve_person_request(write, &owner, SPACE, &first, first_hash).await
                })
                .await
        });
        held.reached().await;
        let (second_state, mut pid) = fixture.state_reporting_pid();
        let owner = fixture.person.clone();
        let deciding = tokio::spawn(async move {
            second_state
                .run_write(async |write| {
                    approve_person_request(write, &owner, SPACE, &second_id, old_hash).await
                })
                .await
        });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        applying.await.unwrap().unwrap();
        assert_eq!(
            deciding.await.unwrap().unwrap_err().code(),
            "knowledge.proposal_changed"
        );
        let rebased = read_person_request(
            &fixture.state,
            &fixture.person,
            SPACE,
            &summary.person_request.details.id,
        )
        .await
        .unwrap();
        assert_eq!(rebased.details.status, PersonRequestStatus::Pending);
        assert_eq!(rebased.details.proposals[0].base_version, Some(2));
        fixture
            .state
            .run_write(async |write| {
                approve_person_request(
                    write,
                    &fixture.person,
                    SPACE,
                    &summary.proposal_ids[0],
                    rebased.details.proposals[0].hash.clone(),
                )
                .await
            })
            .await
            .unwrap();
        let entry = read_knowledge_entry(
            &fixture.state,
            &fixture.person,
            SPACE,
            KnowledgeTarget::from_reference("K-1".into()).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(entry.version, Some(3));
        assert_eq!(entry.summary.as_deref(), Some("Concurrent summary"));
        assert_eq!(entry.content.as_deref(), Some("Proposed"));
    })
    .await;
}

struct DuplicateRaceSubject {
    bob: Caller,
    d_id: String,
    e_id: String,
    prop_d: String,
    hash_d: String,
    prop_e: String,
    hash_e: String,
}

#[tokio::test]
async fn concurrent_cross_duplicate_rejections_preserve_knowledge_lock_order() {
    with_postgres(async |fixture| {
        assert_cross_duplicate_lock_order(fixture).await.unwrap();
    })
    .await;
}

async fn assert_cross_duplicate_lock_order(fixture: &Fixture) -> anyhow::Result<()> {
    let sub = cross_duplicate_subject(fixture).await;
    let d_uuid = Uuid::parse_str(&sub.d_id)?;
    let e_uuid = Uuid::parse_str(&sub.e_id)?;
    let held = fixture.database.begin().await?;
    lock_knowledge_row(&held, d_uuid).await?;
    let (second, mut pid) = fixture.state_reporting_pid();
    let second_task = reject_duplicate(
        second,
        sub.bob.clone(),
        sub.prop_e.clone(),
        sub.hash_e.clone(),
        sub.d_id.clone(),
    );
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    // Rejecting P(E) with duplicate D locks D before E; acquiring E under held proves it.
    lock_knowledge_row(&held, e_uuid).await?;
    held.rollback().await?;
    timeout(TIMEOUT, second_task).await???;
    let first_task = reject_duplicate(
        fixture.state.clone(),
        fixture.person.clone(),
        sub.prop_d.clone(),
        sub.hash_d.clone(),
        sub.e_id.clone(),
    );
    timeout(TIMEOUT, first_task).await???;
    assert_cross_duplicate_outcome(fixture, &sub).await;
    Ok(())
}

async fn lock_knowledge_row(tx: &DatabaseTransaction, id: Uuid) -> anyhow::Result<()> {
    tx.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("space_knowledge"))
            .and_where(Expr::col(Alias::new("id")).eq(id))
            .lock_exclusive(),
    )
    .await?;
    Ok(())
}

async fn cross_duplicate_subject(fixture: &Fixture) -> DuplicateRaceSubject {
    fixture.space().await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Admin).await.unwrap();
    let mut entries = Vec::new();
    for path in ["Dup D", "Dup E"] {
        let outcome = fixture
            .state
            .run_write(async |write| {
                create_knowledge_entry(
                    write,
                    &fixture.person,
                    SPACE,
                    NewKnowledgeEntry::new(path.into(), None, "Summary".into(), "Body".into())?,
                )
                .await
            })
            .await
            .unwrap();
        let created = match outcome {
            KnowledgeWriteOutcome::Direct(created) => Some(created),
            KnowledgeWriteOutcome::Proposed(_) => None,
        }
        .unwrap();
        entries.push((
            Uuid::parse_str(&created.entry.id).unwrap(),
            created.entry.id,
        ));
    }
    entries.sort_by_key(|(uuid, _)| *uuid);
    let (_, d_id) = entries.remove(0);
    let (_, e_id) = entries.remove(0);
    let (prop_d, hash_d) = submit_entry_change(fixture, &d_id, "Change D").await;
    let (prop_e, hash_e) = submit_entry_change(fixture, &e_id, "Change E").await;
    DuplicateRaceSubject {
        bob,
        d_id,
        e_id,
        prop_d,
        hash_d,
        prop_e,
        hash_e,
    }
}

async fn submit_entry_change(fixture: &Fixture, entry_id: &str, summary: &str) -> (String, String) {
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Change {
                    target: VersionedKnowledgeTarget::new(
                        KnowledgeTarget::from_reference(entry_id.into())?,
                        1,
                    )?,
                    changes: KnowledgeChanges::new(
                        None,
                        DisplayNameChange::Keep,
                        Some(summary.into()),
                        None,
                        None,
                    )?,
                    rationale: Some("Update entry".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    let hash = submitted_hash(&submitted, 0);
    (submitted.proposal_ids[0].clone(), hash)
}

fn reject_duplicate(
    state: LibraryState,
    caller: Caller,
    proposal_id: String,
    hash: String,
    duplicate_id: String,
) -> JoinHandle<Result<(), PersonRequestError>> {
    tokio::spawn(async move {
        let target = KnowledgeTarget::from_reference(duplicate_id)?;
        let rejection =
            PersonRequestRejection::new(hash, Some(DeclineReason::Duplicate), Some(target), None)?;
        state
            .run_write(async |write| {
                reject_person_request(write, &caller, SPACE, &proposal_id, rejection).await
            })
            .await?;
        Ok(())
    })
}

async fn assert_cross_duplicate_outcome(fixture: &Fixture, sub: &DuplicateRaceSubject) {
    for (prop_id, expected_dup) in [(&sub.prop_d, &sub.e_id), (&sub.prop_e, &sub.d_id)] {
        let (req, _) = read_person_request_by_proposal_id(&fixture.state, &fixture.person, prop_id)
            .await
            .unwrap();
        let proposal = req
            .details
            .proposals
            .iter()
            .find(|child| child.id == *prop_id)
            .unwrap();
        assert_eq!(proposal.status, PersonRequestStatus::Rejected);
        assert_eq!(
            proposal
                .decline_duplicate_of
                .as_ref()
                .map(|dup| dup.id.as_str()),
            Some(expected_dup.as_str())
        );
    }
}
