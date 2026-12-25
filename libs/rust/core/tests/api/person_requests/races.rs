use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_core::RemovalConfirmation;
use lorebay_core::{
    AgentDepartureInput, AgentMembershipEffect, AllowAll, Allowance, CallContext, CallOperation,
    CallTarget, CallerPolicy, DecisionTarget, NewSpace, NotMeRead, NotMeRequestInput,
    PersonRequest, PersonRequestTarget, RequestForm, SeenMark, SeenObject, WriteOperation,
    add_space_member, end_agent_work, mark_seen, not_me_request, read_not_me_states, remove_agent,
    submit_person_requests,
};
use lorebay_core::{AskApproval, ask_approval, resolve_tenant_person_id};
use lorebay_core::{
    Caller, CreatedTask, DeclineReason, DisplayNameChange, KnowledgeChanges, KnowledgeTarget,
    KnowledgeWriteOutcome, LibraryState, NewKnowledgeEntry, PersonGrantChanges,
    PersonRequestContent, PersonRequestError, PersonRequestFilters, PersonRequestRejection,
    PersonRequestRevision, PersonRequestSource, PersonRequestStatus, SpaceRole,
    SubmittedPersonRequest, TaskTarget, TenantKind, VersionedKnowledgeTarget,
    approve_person_request, change_person_grants, create_knowledge_entry, delete_knowledge_entry,
    list_person_requests, read_knowledge_entry, read_person_request,
    read_person_request_by_proposal_id, reject_person_request, remove_person, remove_space_member,
    revise_person_request, submit_person_request,
};
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, LockBehavior, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use serde_json::{Value, json};
use tokio::{sync::mpsc, task::JoinHandle, time::timeout};
use uuid::Uuid;

use super::super::events::{WAIT, eventually};
use super::super::helpers::{
    Fixture, Gate, Gates, Pause, SPACE, TIMEOUT, browser, change_space_member_role, new_task,
    next_pid, page, target, with_postgres,
};
use super::control_changes::{approve, ask_on, assert_resolved, lead_with_agent};
use super::host_kinds::{approve_outside, ask_outside, registered_people, registered_with};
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

struct HoldMark(Arc<Gate>);

impl CallerPolicy for HoldMark {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        Box::pin(async move {
            // A mark asks this after it locks the space row and before it locks the task row.
            if call.operation == CallOperation::Write(WriteOperation::MarkSeen) {
                self.0.hold().await?;
            }
            Ok(Allowance::Allowed)
        })
    }
}

#[tokio::test]
async fn seen_mark_and_task_submission_both_succeed_when_mark_holds_space() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Confirm the release").await;
        let task = task.task_id.expose().to_owned();
        let held = Pause::default();
        let marking = fixture.state_with(Gates {
            seen_state: true,
            caller_policy: Some(Arc::new(HoldMark(held.gate()))),
            ..Gates::default()
        });
        let mut viewer = browser(&fixture.person);
        viewer.account_id = Some(Uuid::now_v7().to_string());
        let object = SeenObject {
            kind: "task".into(),
            id: task.clone(),
        };
        let mark = SeenMark::Open {
            object,
            request: None,
        };
        let marked =
            tokio::spawn(
                async move { mark_seen(&marking, &viewer, "team", Some(SPACE), mark).await },
            );
        held.reached().await;
        let (second, mut pid) = fixture.state_reporting_pid();
        let mut submitting = submit_task(second, fixture.agent.clone(), task);
        let pid = next_pid(&mut pid).await;
        // Test writes have no time limit, so a submission that waits shows as a lock waiter.
        let submitted = tokio::select! {
            submitted = &mut submitting => Some(submitted),
            () = fixture.wait_for_lock(pid) => None,
        };
        held.release();
        submitted
            .expect("the submission waited for the mark")
            .unwrap()
            .unwrap();
        marked.await.unwrap().unwrap();
    })
    .await;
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
                    (submitted_hash(&request, 0), None),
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
                    approve_person_request(write, &owner, SPACE, &first, (first_hash, None)).await
                })
                .await
        });
        held.reached().await;
        let (second_state, mut pid) = fixture.state_reporting_pid();
        let owner = fixture.person.clone();
        let deciding = tokio::spawn(async move {
            second_state
                .run_write(async |write| {
                    approve_person_request(write, &owner, SPACE, &second_id, (old_hash, None)).await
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
                    (rebased.details.proposals[0].hash.clone(), None),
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

#[tokio::test]
async fn agent_relay_and_not_me_take_member_rows_in_id_order() {
    let mut conflicts = Vec::new();
    for taking_back in [false, true] {
        with_postgres(async |fixture| {
            let (request, decision) = member_order_subject(fixture, taking_back).await;
            let held = fixture.database.begin().await.unwrap();
            hold_relay_sponsor(&held, fixture, &request).await;
            let (send, mut pids) = mpsc::unbounded_channel();
            let (state, agent) = super::relays::relay_state(
                fixture,
                Gates {
                    report_pid: Some(send),
                    ..Gates::default()
                },
            );
            let request_id = request.details.id.clone();
            let writing = tokio::spawn(async move {
                relay_race_write(&state, &agent, &request_id, decision).await
            });
            fixture.wait_for_lock(next_pid(&mut pids).await).await;
            let probe = fixture.database.begin().await.unwrap();
            let available = probe_relay_member(&probe, fixture, &request).await;
            probe.rollback().await.unwrap();
            held.rollback().await.unwrap();
            timeout(TIMEOUT, writing).await.unwrap().unwrap().unwrap();
            if !matches!(available, Ok(Some(_))) {
                conflicts.push(format!("taking_back={taking_back}: {available:?}"));
            }
        })
        .await;
    }
    assert!(
        conflicts.is_empty(),
        "agent member must remain unlocked before the sponsor: {conflicts:?}"
    );
}

async fn member_order_subject(
    fixture: &Fixture,
    taking_back: bool,
) -> (PersonRequest, Option<Uuid>) {
    let (state, agent) = super::relays::setup(fixture).await;
    let request = super::submit(&state, &fixture.person, "Lock order")
        .await
        .unwrap()
        .person_request;
    let decision = if taking_back {
        super::relays::decline(&state, &agent, SPACE, &request.details.id).await;
        let current = read_person_request(&state, &fixture.person, SPACE, &request.details.id)
            .await
            .unwrap();
        Some(
            Uuid::parse_str(
                &current
                    .details
                    .resolution
                    .unwrap()
                    .not_me
                    .unwrap()
                    .decision
                    .unwrap(),
            )
            .unwrap(),
        )
    } else {
        None
    };
    (request, decision)
}

async fn hold_relay_sponsor(tx: &DatabaseTransaction, fixture: &Fixture, request: &PersonRequest) {
    let lock = Query::select()
        .column(Asterisk)
        .from(Alias::new("member"))
        .and_where(
            Expr::col(Alias::new("space_id"))
                .eq(Uuid::parse_str(&request.details.space.as_ref().unwrap().id).unwrap()),
        )
        .and_where(
            Expr::col(Alias::new("account_id"))
                .eq(Uuid::parse_str(fixture.person.person_id()).unwrap()),
        )
        .and_where(Expr::col(Alias::new("agent_id")).is_null())
        .lock_exclusive()
        .to_owned();
    assert!(tx.query_one(&lock).await.unwrap().is_some());
}

async fn probe_relay_member(
    tx: &DatabaseTransaction,
    fixture: &Fixture,
    request: &PersonRequest,
) -> Result<Option<sea_orm::QueryResult>, sea_orm::DbErr> {
    let lock = Query::select()
        .column(Asterisk)
        .from(Alias::new("member"))
        .and_where(
            Expr::col(Alias::new("space_id"))
                .eq(Uuid::parse_str(&request.details.space.as_ref().unwrap().id).unwrap()),
        )
        .and_where(
            Expr::col(Alias::new("agent_id"))
                .eq(Uuid::parse_str(fixture.agent.agent().unwrap()).unwrap()),
        )
        .lock_with_behavior(LockType::Update, LockBehavior::Nowait)
        .to_owned();
    tx.query_one(&lock).await
}

async fn relay_race_write(
    state: &LibraryState,
    caller: &Caller,
    request: &str,
    decision: Option<Uuid>,
) -> Result<(), PersonRequestError> {
    let current = read_person_request(state, caller, SPACE, request).await?;
    if let Some(decision) = decision {
        state
            .run_write(async |write| {
                not_me_request(
                    write,
                    caller,
                    PersonRequestTarget::Id(request),
                    NotMeRequestInput {
                        decision: Some(decision.to_string()),
                        quote: Some("That wasn't my decision.".into()),
                        hold: None,
                        undo: None,
                        confirm: None,
                        preview: None,
                    },
                )
                .await
            })
            .await?;
    } else {
        let proposal = &current.details.proposals[0];
        let mut rejection = PersonRequestRejection::new(proposal.hash.clone(), None, None, None)?;
        rejection.quote = caller
            .is_agent()
            .then(|| "Please decline this change.".into());
        state
            .run_write(async |write| {
                reject_person_request(write, caller, SPACE, &proposal.id, rejection).await
            })
            .await?;
    }
    Ok(())
}

struct RelayRace {
    state: LibraryState,
    dana: Caller,
    harbor: Caller,
    request: PersonRequest,
    decision: Uuid,
}

async fn relay_race_subject(
    fixture: &Fixture,
    mut contents: Vec<PersonRequestContent>,
    changing: bool,
) -> RelayRace {
    let (state, juno) = super::relays::setup(fixture).await;
    if changing {
        contents = vec![published_relay_change(&state, &fixture.person).await];
    }
    let dana = person(fixture, "dana").await.unwrap();
    member(fixture, "dana", SpaceRole::Contributor)
        .await
        .unwrap();
    let harbor = fixture.agent_named(&dana, "Harbor").await;
    let batch = state
        .run_write(async |write| {
            submit_person_requests(write, &harbor, PersonRequestSource::Space(SPACE), contents)
                .await
        })
        .await
        .unwrap();
    assert_eq!(batch.len(), 1);
    let request = batch.into_iter().next().unwrap().person_request;
    super::relays::decline(&state, &juno, SPACE, &request.details.id).await;
    let decision = super::relays::decision(fixture, &request.details.id).await;
    RelayRace {
        state,
        dana,
        harbor,
        request,
        decision,
    }
}

async fn published_relay_change(state: &LibraryState, caller: &Caller) -> PersonRequestContent {
    let entry = state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                caller,
                SPACE,
                NewKnowledgeEntry::new("Published".into(), None, "Summary".into(), "Body".into())?,
            )
            .await
        })
        .await
        .unwrap();
    let created = match entry {
        KnowledgeWriteOutcome::Direct(created) => Some(created),
        KnowledgeWriteOutcome::Proposed(_) => None,
    }
    .unwrap();
    PersonRequestContent::Change {
        target: VersionedKnowledgeTarget::new(
            KnowledgeTarget::from_reference(created.entry.id).unwrap(),
            1,
        )
        .unwrap(),
        changes: KnowledgeChanges::new(
            None,
            DisplayNameChange::Keep,
            Some("Revised".into()),
            None,
            None,
        )
        .unwrap(),
        rationale: Some("Improve guide".into()),
    }
}

async fn race_not_me(
    state: LibraryState,
    caller: Caller,
    request: String,
    decision: Uuid,
) -> Result<(), PersonRequestError> {
    state
        .run_write(async |write| {
            not_me_request(
                write,
                &caller,
                PersonRequestTarget::Id(&request),
                NotMeRequestInput {
                    decision: Some(decision.to_string()),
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
        .map(|_| ())
}

async fn race_withdraw(
    state: LibraryState,
    caller: Caller,
    request: String,
    departing: bool,
) -> anyhow::Result<()> {
    if departing {
        remove_space_member(
            &state,
            &caller,
            SPACE,
            "dana",
            RemovalConfirmation::Confirmed,
        )
        .await?;
    } else {
        state
            .run_write(async |write| {
                lorebay_core::withdraw_person_request(
                    write,
                    &caller,
                    PersonRequestTarget::Id(&request),
                    None,
                )
                .await
            })
            .await?;
    }
    Ok(())
}

#[tokio::test]
async fn not_me_and_withdrawal_serialize_in_either_order() {
    for (departing, not_me_first) in [(false, false), (false, true), (true, false), (true, true)] {
        with_postgres(async |fixture| {
            let sub = relay_race_subject(
                fixture,
                vec![create("First").unwrap(), create("Second").unwrap()],
                false,
            )
            .await;
            let pause = Pause::default();
            let first = fixture.state_with(Gates {
                before_commit: Some(pause.gate()),
                ..Gates::default()
            });
            let (second, mut pids) = fixture.state_reporting_pid();
            let closer = if departing {
                fixture.person.clone()
            } else {
                sub.harbor.clone()
            };
            let request = sub.request.details.id.clone();
            let (voided, closed) = if not_me_first {
                let voided = tokio::spawn(race_not_me(
                    first,
                    fixture.person.clone(),
                    request.clone(),
                    sub.decision,
                ));
                pause.reached().await;
                let closed =
                    tokio::spawn(race_withdraw(second, closer, request.clone(), departing));
                fixture.wait_for_lock(next_pid(&mut pids).await).await;
                (voided, closed)
            } else {
                let closed = tokio::spawn(race_withdraw(first, closer, request.clone(), departing));
                pause.reached().await;
                let voided = tokio::spawn(race_not_me(
                    second,
                    fixture.person.clone(),
                    request.clone(),
                    sub.decision,
                ));
                fixture.wait_for_lock(next_pid(&mut pids).await).await;
                (voided, closed)
            };
            pause.release();
            timeout(TIMEOUT, closed).await.unwrap().unwrap().unwrap();
            let result = timeout(TIMEOUT, voided).await.unwrap().unwrap();
            if not_me_first {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err().code(), "person_request.not_found");
            }
            assert_relay_race_closed(fixture, &sub, not_me_first).await;
        })
        .await;
    }
}

async fn assert_relay_race_closed(fixture: &Fixture, sub: &RelayRace, voided: bool) {
    let current = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &sub.request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(current.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        current.details.proposals[0].status.as_str(),
        if voided { "withdrawn" } else { "rejected" }
    );
    let target = DecisionTarget::Request {
        request_id: Uuid::parse_str(&sub.request.details.id).unwrap(),
        decision_id: sub.decision,
    };
    let states = read_not_me_states(
        &fixture.database,
        Uuid::parse_str(&fixture.person.tenant_id).unwrap(),
        Uuid::parse_str(fixture.person.person_id()).unwrap(),
        &[target],
        fixture.state.settings(),
    )
    .await
    .unwrap();
    if voided {
        let state = match &states[&target] {
            NotMeRead::State(state) => Some(state),
            _ => None,
        }
        .unwrap();
        assert_eq!(state.state, "voided");
        assert_eq!(
            state.voided_by.as_ref().unwrap().id,
            fixture.person.person_id()
        );
    } else {
        assert!(matches!(states[&target], NotMeRead::Hidden));
    }
}

#[tokio::test]
async fn agent_departure_and_decision_on_reopened_request_finish_in_turn_host_disconnect() {
    with_postgres(async |fixture| assert_reopened_departure_order(fixture, false).await).await;
}

#[tokio::test]
async fn agent_departure_and_decision_on_reopened_request_finish_in_turn_sponsor_departure() {
    with_postgres(async |fixture| assert_reopened_departure_order(fixture, true).await).await;
}

async fn reopened_departure_subject(fixture: &Fixture, sponsored: bool) -> RelayRace {
    let sub = relay_race_subject(fixture, vec![create("Reopened").unwrap()], sponsored).await;
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::create_space(
                write,
                &fixture.person,
                NewSpace::new("Other".into(), None).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(
        &fixture.state,
        &fixture.person,
        "other",
        "dana",
        SpaceRole::Contributor,
    )
    .await
    .unwrap();
    fixture.join_agent(&sub.harbor, "other").await;
    if sponsored {
        remove_space_member(
            &fixture.state,
            &fixture.person,
            SPACE,
            "dana",
            RemovalConfirmation::Confirmed,
        )
        .await
        .unwrap();
    } else {
        remove_agent(
            &fixture.state,
            &fixture.person,
            SPACE,
            sub.harbor.agent().unwrap(),
            true,
        )
        .await
        .unwrap();
    }
    super::relays::void(
        &sub.state,
        &fixture.person,
        &sub.request.details.id,
        sub.decision,
    )
    .await;
    sub
}

async fn reopened_departure(
    state: LibraryState,
    sub: RelayRace,
    sponsored: bool,
    caller: Caller,
) -> anyhow::Result<u64> {
    if sponsored {
        state
            .run_write(async |write| {
                remove_person(write, &sub.dana.tenant_id, sub.dana.person_id()).await
            })
            .await?;
        Ok(0)
    } else {
        let input = AgentDepartureInput {
            agent_id: sub.harbor.agent().unwrap().into(),
            space_id: None,
            cause: "agent_disconnected".into(),
            reason: "Harbor disconnected".into(),
            actor_id: None,
            now: lorebay_types::now_millis()?,
            membership: AgentMembershipEffect::Remove,
        };
        let effects = state
            .run_write(async |write| {
                write
                    .begin_operation(
                        &caller,
                        WriteOperation::RemoveAgent,
                        CallTarget::Space(SPACE),
                    )
                    .await??;
                Ok::<_, anyhow::Error>(end_agent_work(write, &sub.harbor.tenant_id, &input).await?)
            })
            .await?;
        Ok(effects.requests)
    }
}

async fn assert_reopened_departure_order(fixture: &Fixture, sponsored: bool) {
    let sub = reopened_departure_subject(fixture, sponsored).await;
    let request = sub.request.details.id.clone();
    let held = fixture.database.begin().await.unwrap();
    let (table, id, lock) = if sponsored {
        (
            "space_knowledge_proposal",
            &sub.request.details.proposals[0].id,
            LockType::Update,
        )
    } else {
        ("space_person_request", &request, LockType::NoKeyUpdate)
    };
    held.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new(table))
            .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(id).unwrap()))
            .lock(lock),
    )
    .await
    .unwrap();
    let (departing, mut departure_pid) = fixture.state_reporting_pid();
    let departure = tokio::spawn(reopened_departure(
        departing,
        sub,
        sponsored,
        fixture.person.clone(),
    ));
    fixture
        .wait_for_lock(next_pid(&mut departure_pid).await)
        .await;
    let (deciding, mut decision_pid) = fixture.state_reporting_pid();
    let caller = fixture.person.clone();
    let deciding_id = request.clone();
    let decline =
        tokio::spawn(async move { relay_race_write(&deciding, &caller, &deciding_id, None).await });
    fixture
        .wait_for_lock(next_pid(&mut decision_pid).await)
        .await;
    held.rollback().await.unwrap();
    let effects = timeout(TIMEOUT, departure).await.unwrap().unwrap();
    let rejected = timeout(TIMEOUT, decline).await.unwrap().unwrap();
    if !sponsored {
        assert_eq!(effects.unwrap(), 1);
    } else {
        effects.unwrap();
    }
    let error = rejected.unwrap_err();
    assert_eq!(error.code(), "request.already_withdrawn", "{error:?}");
    let current = read_person_request(&fixture.state, &fixture.person, SPACE, &request)
        .await
        .unwrap();
    assert_eq!(current.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        current.details.proposals[0].status,
        PersonRequestStatus::Withdrawn
    );
}

#[tokio::test]
async fn approve_request_and_removal_of_approver_finish_in_turn_for_kind_that_changes_people() {
    with_postgres(async |fixture| approval_before_removal(fixture).await.unwrap()).await;
}

async fn approval_before_removal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let agent = fixture.agent_named(&bob, "Writer").await;
    let paused = Pause::default();
    let (state, _) = registered_people(fixture, Some(paused.gate()));
    let id = ask_outside(&state, &agent, &bob).await?;
    let approver = browser(&bob);
    let approval = tokio::spawn(async move { approve_outside(&state, &approver, &id).await });
    paused.reached().await;
    let (removing, mut pid) = fixture.state_reporting_pid();
    let removal = depart(removing, bob);
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    paused.release();
    timeout(TIMEOUT, approval).await???;
    timeout(TIMEOUT, removal).await???;
    Ok(())
}

#[tokio::test]
async fn ask_request_is_refused_when_removal_of_recipient_commits_first() {
    with_postgres(async |fixture| ask_behind_removal(fixture).await.unwrap()).await;
}

async fn ask_behind_removal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    let paused = Pause::default();
    let gates = Gates {
        before_commit: Some(paused.gate()),
        ..Gates::default()
    };
    let removal = depart(fixture.state_with(gates), bob.clone());
    paused.reached().await;
    let (report_pid, mut pid) = mpsc::unbounded_channel();
    let gates = Gates {
        report_pid: Some(report_pid),
        ..Gates::default()
    };
    let (state, _) = registered_with(fixture, RequestForm::Approval, gates);
    let agent = fixture.agent.clone();
    let asking = tokio::spawn(async move { ask_outside(&state, &agent, &bob).await });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    paused.release();
    timeout(TIMEOUT, removal).await???;
    assert!(timeout(TIMEOUT, asking).await??.is_err());
    Ok(())
}

#[tokio::test]
async fn approve_request_locks_requests_in_id_order_when_removing_member() {
    with_postgres(async |fixture| {
        fixture.space().await;
        person(fixture, "lee").await.unwrap();
        member(fixture, "lee", SpaceRole::Contributor)
            .await
            .unwrap();
        let waiting = plain_approval(fixture, &fixture.agent, "lee").await;
        let removal = ("remove_member", json!({"member": "lee"}));
        approves_behind_lower_request(fixture, &waiting, removal).await;
    })
    .await;
}

#[tokio::test]
async fn approve_request_locks_requests_in_id_order_when_making_agent_viewer() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let (_, agent) = lead_with_agent(fixture, "bob").await.unwrap();
        let waiting = plain_approval(fixture, &agent, "bob").await;
        let wanted = json!({"member": "bob agent", "sponsor": "bob", "role": "viewer"});
        approves_behind_lower_request(fixture, &waiting, ("change_member", wanted)).await;
    })
    .await;
}

async fn plain_approval(fixture: &Fixture, agent: &Caller, to: &str) -> String {
    let to = resolve_tenant_person_id(&fixture.state, &fixture.person, to)
        .await
        .unwrap();
    let input = json!({"to": to, "action": "Ship it"});
    let input: AskApproval = serde_json::from_value(input).unwrap();
    fixture
        .state
        .run_write(async |w| ask_approval(w, agent, SPACE, input).await)
        .await
        .unwrap()
        .request
        .details
        .id
        .clone()
}

/// Holds the lower request the change touches: the approval must not hold its own, newer one yet.
async fn approves_behind_lower_request(fixture: &Fixture, lower: &str, operation: (&str, Value)) {
    let asked = ask_on(&fixture.state, &fixture.agent, SPACE, operation)
        .await
        .unwrap()
        .request
        .details
        .id
        .clone();
    let holder = fixture.database.begin().await.unwrap();
    assert!(lock_request_row(&holder, lower).await.unwrap().is_some());
    let (report_pid, mut pid) = mpsc::unbounded_channel();
    let state = fixture.state_with(Gates {
        report_pid: Some(report_pid),
        ..Gates::default()
    });
    let (owner, id) = (browser(&fixture.person), asked.clone());
    let approval = tokio::spawn(async move { approve(&state, &owner, &id).await });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    assert!(lock_request_row(&holder, &asked).await.unwrap().is_some());
    holder.rollback().await.unwrap();
    assert_resolved(&approval.await.unwrap().unwrap());
}

async fn lock_request_row(
    tx: &DatabaseTransaction,
    id: &str,
) -> Result<Option<sea_orm::QueryResult>, sea_orm::DbErr> {
    let lock = Query::select()
        .column(Asterisk)
        .from(Alias::new("space_person_request"))
        .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(id).unwrap()))
        .lock_with_behavior(LockType::Update, LockBehavior::Nowait)
        .to_owned();
    tx.query_one(&lock).await
}
