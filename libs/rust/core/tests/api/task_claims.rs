use chrono::{TimeDelta, Utc};
use lorebay_types::Clock;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use lorebay_core::{
    ActorChannel, Caller, CancelTaskInput, CreatedTask, NewCheckpoint, NewSpace, NotMeRequestInput,
    PersonDetails, PersonRequestStatus, PersonRequestTarget, RelaySignIn, RelayVendor,
    RequestAnswer, SpaceRole, TaskAccessError, TaskCancelCode, TaskCancelReason, TaskChanges,
    TaskEnding, TaskError, TaskFailure, TaskFailureInput, TaskFailureSource, TaskFinishInput,
    TaskFlag, TaskFlagKind, TaskReason, TaskResultDraft, TaskResultInput, TaskState, TenantKind,
    add_checkpoint, add_person, add_space_member, answer_request, ask_question, cancel_task,
    change_task, claim_task, create_space_as_owner, decode_task_id, delete_task, finish_task,
    not_me_request, plan_task, read_person_request, read_task_by_id, read_task_results,
    record_task_opening_if_needed, remove_agent, renew_task_claim,
};
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, LockType, Query, SelectStatement};
use sea_orm::{ConnectionTrait, TransactionTrait};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::add_space_admin;
use super::declined_duplicates::refused_state;
use super::helpers::{
    Fixture, Gates, Pause, SPACE, TestCallerResolver, change_space_member_role, new_task, next_pid,
    target, wait_for_database_lock_waiters, wait_for_events, with_postgres,
};

#[tokio::test]
async fn claim_task_refuses_second_agent_after_planned_task_is_claimed() {
    with_postgres(assert_second_claim_refused).await;
    super::helpers::with_sqlite(async |fixture, _| assert_second_claim_refused(fixture).await)
        .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "a failed write fails the claim scenario"
)]
async fn assert_second_claim_refused(fixture: &Fixture) {
    fixture.space().await;
    let parent = fixture.task("Planning work").await;
    let title: lorebay_core::TaskTitle = "Queued work".to_owned().try_into().unwrap();
    let planned = fixture
        .state
        .run_write(async |write| {
            plan_task(write, &fixture.agent, SPACE, parent.task_id.expose(), title).await
        })
        .await
        .unwrap();
    let first = fixture
        .state
        .run_write(async |write| claim_task(write, &fixture.agent, target(&planned)).await)
        .await
        .unwrap();
    let other = fixture.agent_named(&fixture.agent, "Other worker").await;
    let refused = fixture
        .state
        .run_write(async |write| claim_task(write, &other, target(&planned)).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.held");
    let stored = fixture.read(&planned).await;
    assert_eq!(stored.task.holder, first.task.holder);
    assert_eq!(stored.task.state, TaskState::Working);
}

#[tokio::test]
async fn claim_task_serializes_concurrent_claim_and_finish() {
    with_postgres(async |fixture| {
        fixture.space().await;
        assert_concurrent_claims_and_finish(fixture).await;
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "barriers prove claim and finish serialize through the task row lock"
)]
async fn assert_concurrent_claims_and_finish(fixture: &Fixture) {
    let parent = fixture.task("Planning race").await;
    let planned = fixture
        .state
        .run_write(async |write| {
            let title: lorebay_core::TaskTitle = "Queued race".to_owned().try_into().unwrap();
            plan_task(write, &fixture.agent, SPACE, parent.task_id.expose(), title).await
        })
        .await
        .unwrap();
    let other = fixture.agent_named(&fixture.agent, "Other worker").await;

    let pause = Pause::default();
    let first_state = fixture.state_with(Gates {
        before_commit: Some(pause.gate()),
        ..Default::default()
    });
    let (pid_tx, mut pid) = mpsc::unbounded_channel();
    let second_state = fixture.state_with(Gates {
        report_pid: Some(pid_tx),
        ..Default::default()
    });
    let (first_caller, first_task) = (fixture.agent.clone(), planned.clone());
    let first = tokio::spawn(async move {
        first_state
            .run_write(async |w| claim_task(w, &first_caller, target(&first_task)).await)
            .await
    });
    pause.reached().await;
    let (second_caller, second_task) = (other.clone(), planned.clone());
    let second = tokio::spawn(async move {
        second_state
            .run_write(async |w| claim_task(w, &second_caller, target(&second_task)).await)
            .await
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    pause.release();
    let claimed = first.await.unwrap().unwrap();
    assert_eq!(second.await.unwrap().unwrap_err().code(), "task.held");
    let stored = fixture.read(&planned).await;
    assert_eq!(stored.task.holder, claimed.task.holder);
    assert_eq!(stored.task.state, TaskState::Working);

    assert_claim_after_finish_refused(fixture, &planned, &other).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "a commit barrier proves claim observes the committed finish state"
)]
async fn assert_claim_after_finish_refused(fixture: &Fixture, task: &CreatedTask, other: &Caller) {
    let pause = Pause::default();
    let finish_state = fixture.state_with(Gates {
        before_commit: Some(pause.gate()),
        ..Default::default()
    });
    let (pid_tx, mut pid) = mpsc::unbounded_channel();
    let claim_state = fixture.state_with(Gates {
        report_pid: Some(pid_tx),
        ..Default::default()
    });
    let (holder, held) = (fixture.agent.clone(), task.clone());
    let finishing = tokio::spawn(async move {
        let input = TaskFinishInput::builder()
            .ending(TaskEnding::Done)
            .result(Some(
                TaskResultInput::try_new(
                    TaskResultDraft::builder()
                        .headline(Some("Done".to_owned()))
                        .build(),
                )
                .unwrap(),
            ))
            .build();
        finish_state
            .run_write(async |w| finish_task(w, &holder, target(&held), input).await)
            .await
    });
    pause.reached().await;
    let (rival, rival_task) = (other.clone(), task.clone());
    let claiming = tokio::spawn(async move {
        claim_state
            .run_write(async |w| claim_task(w, &rival, target(&rival_task)).await)
            .await
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    pause.release();
    finishing.await.unwrap().unwrap();
    assert_eq!(
        claiming.await.unwrap().unwrap_err().code(),
        "task.state_invalid"
    );
    assert_eq!(fixture.read(task).await.task.state, TaskState::Done);
}

#[tokio::test]
async fn renewed_claim_survives_lapse_job_and_lapsed_task_refuses_renewal() {
    with_postgres(async |fixture| {
        fixture.space().await;
        renewal_beats_lapse(fixture).await;
    })
    .await;
}

#[tokio::test]
async fn claim_task_renews_holder_and_refuses_takeover() {
    with_postgres(async |fixture| Box::pin(claim_records(fixture)).await).await;
}

#[tokio::test]
async fn claim_task_renews_holder_and_refuses_takeover_sqlite() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(claim_records(fixture)).await).await;
}

#[expect(
    clippy::too_many_lines,
    clippy::unwrap_used,
    reason = "one ownership boundary across sponsors, including empty records for own claims"
)]
async fn claim_records(fixture: &super::helpers::Fixture) {
    use super::helpers::Records;
    fixture.space().await;
    let task = fixture.task("Holder records").await;
    let records = Records::default();
    let clock = Arc::new(StepClock(Mutex::new(SystemTime::now())));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(lorebay_core::TaskTimers {
            claim_lease: Duration::from_secs(10),
            lapse: Duration::from_secs(30),
            quiet: Duration::from_secs(2),
            quiet_early: Duration::from_secs(2),
        }),
        records: Some(records.clone()),
        ..Gates::default()
    });
    let mut before = serde_json::to_value(fixture.read(&task).await.task).unwrap();
    state
        .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    let renewed = serde_json::to_value(fixture.read(&task).await.task).unwrap();
    assert_ne!(before["claim"], renewed["claim"]);
    before["claim"] = renewed["claim"].clone();
    assert_eq!(renewed, before);
    let id = uuid::Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &id,
                PersonDetails::new("bob".into(), "Bob".into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await
    .unwrap();
    let other = fixture
        .agent_named(
            &Caller {
                person_id: id,
                ..fixture.person.clone()
            },
            "Other sponsor",
        )
        .await;
    let peer = fixture.agent_named(&fixture.agent, "replacement").await;
    for (caller, same_sponsor) in [(&peer, true), (&other, false)] {
        let refused = state
            .run_write(async |write| claim_task(write, caller, target(&task)).await)
            .await
            .unwrap_err();
        assert!(match &refused {
            TaskError::Access(TaskAccessError::Held(_)) => same_sponsor,
            TaskError::Access(TaskAccessError::HeldByAnotherParty(_)) => !same_sponsor,
            _ => false,
        });
        assert_eq!(refused.code(), "task.held");
        let detail = refused.to_string();
        assert!(detail.contains(&task.key));
        assert!(detail.contains("research since"));
    }
    assert_eq!(
        serde_json::to_value(fixture.read(&task).await.task).unwrap(),
        before
    );
    lease_lifecycle(fixture, &state, &clock, &task, &other).await;
    quiet_lifecycle(fixture, &state, &clock).await;
    quiet_confirmation(fixture, &clock, &other).await;
    {
        let committed = records.lock().unwrap();
        let facts = committed.iter().flatten().collect::<Vec<_>>();
        assert!(
            facts
                .iter()
                .filter(|fact| fact.event_kind == Some(lorebay_core::TASK_FLAGS_CHANGED))
                .all(|fact| !serde_json::json!(&fact.metadata)
                    .to_string()
                    .contains("words"))
        );

        assert!(facts.iter().any(|fact| {
            fact.event_kind == Some(lorebay_core::TASK_FLAGS_CHANGED)
                && fact.operation == lorebay_core::WriteOperation::ClaimTask
                && !fact.metadata["before"]["flags"]
                    .as_array()
                    .unwrap()
                    .is_empty()
                && fact.metadata["after"]["flags"] == serde_json::json!([])
        }));
    }
    session_claim_records(fixture, &state, &clock, &other, &records).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "assertion failures on recorded claim events fail the scenario"
)]
async fn session_claim_records(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
    clock: &StepClock,
    other: &Caller,
    records: &super::helpers::Records,
) {
    let sign_in = uuid::Uuid::now_v7().to_string();
    let sess_a = Caller {
        agent_sign_in_id: Some(sign_in.clone()),
        agent_session_key: Some("sess-a".into()),
        ..fixture.agent.clone()
    };
    let sess_b = Caller {
        agent_sign_in_id: Some(sign_in),
        agent_session_key: Some("sess-b".into()),
        ..fixture.agent.clone()
    };
    let task = state
        .run_write(async |write| {
            lorebay_core::create_task(
                write,
                &sess_a,
                SPACE,
                lorebay_core::TaskTitle::try_from("Session claims".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    assert_session_renewals(
        (fixture, state, clock),
        (&sess_a, &sess_b, other),
        &task,
        records,
    )
    .await;
    let before = records.lock().unwrap().len();
    for caller in [&sess_a, &sess_b, &sess_b] {
        state
            .run_write(async |write| claim_task(write, caller, target(&task)).await)
            .await
            .unwrap();
    }
    let committed = records.lock().unwrap();
    assert_eq!(committed.len(), before + 3);
    assert!(committed[before].is_empty());
    assert!(committed[before + 1].iter().any(|fact| {
        fact.operation == lorebay_core::WriteOperation::ClaimTask && fact.event_kind.is_none()
    }));
    assert!(committed[before + 2].is_empty());
}

#[expect(
    clippy::unwrap_used,
    reason = "assertion failures on recorded renewal events fail the scenario"
)]
async fn assert_session_renewals(
    (fixture, state, clock): (&Fixture, &lorebay_core::LibraryState, &StepClock),
    (sess_a, sess_b, other): (&Caller, &Caller, &Caller),
    task: &CreatedTask,
    records: &super::helpers::Records,
) {
    let initial_lapses_at = read_at(state, &fixture.person, task)
        .await
        .claim
        .unwrap()
        .lapses_at;
    clock.advance(3);
    let before = records.lock().unwrap().len();
    let renewed = state
        .run_write(async |write| renew_task_claim(write, sess_a, target(task)).await)
        .await
        .unwrap();
    let renewed_lapses_at = renewed.task.claim.as_ref().unwrap().lapses_at;
    assert!(renewed_lapses_at > initial_lapses_at);
    clock.advance(3);
    let other_sess = state
        .run_write(async |write| renew_task_claim(write, sess_b, target(task)).await)
        .await
        .unwrap();
    assert_eq!(
        other_sess.task.claim.as_ref().unwrap().lapses_at,
        renewed_lapses_at
    );
    clock.advance(10);
    let still_lapsed = state
        .run_write(async |write| renew_task_claim(write, sess_b, target(task)).await)
        .await
        .unwrap();
    assert!(still_lapsed.task.claim.as_ref().unwrap().lapsed);
    assert_eq!(
        still_lapsed.task.claim.as_ref().unwrap().lapses_at,
        renewed_lapses_at
    );
    let lapsed_renewed = state
        .run_write(async |write| renew_task_claim(write, sess_a, target(task)).await)
        .await
        .unwrap();
    assert!(!lapsed_renewed.task.claim.as_ref().unwrap().lapsed);
    assert!(lapsed_renewed.task.claim.as_ref().unwrap().lapses_at > renewed_lapses_at);
    {
        let committed = records.lock().unwrap();
        assert_eq!(committed.len(), before + 4);
        assert!(committed[before].is_empty());
        assert!(committed[before + 1].is_empty());
        assert!(committed[before + 2].is_empty());
        assert!(
            committed[before + 3]
                .iter()
                .all(|fact| fact.event_kind.is_some())
        );
        assert!(committed[before + 3].iter().any(|fact| {
            fact.event_kind == Some(lorebay_core::TASK_FLAGS_CHANGED)
                && fact.metadata["before"]["flags"] == serde_json::json!(["claim_lapsed"])
                && fact.metadata["after"]["flags"] == serde_json::json!([])
        }));
    }
    assert_renew_non_held_tasks(state, sess_a, other, task, records).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "assertion failures on non-held renewal refusals fail the scenario"
)]
async fn assert_renew_non_held_tasks(
    state: &lorebay_core::LibraryState,
    sess_a: &Caller,
    other: &Caller,
    task: &CreatedTask,
    records: &super::helpers::Records,
) {
    let planned_title: lorebay_core::TaskTitle =
        "Planned renewal target".to_owned().try_into().unwrap();
    let planned = state
        .run_write(async |w| {
            plan_task(w, sess_a, SPACE, task.task_id.expose(), planned_title).await
        })
        .await
        .unwrap();
    let before = records.lock().unwrap().len();
    let planned_read = state
        .run_write(async |w| renew_task_claim(w, sess_a, target(&planned)).await)
        .await
        .unwrap();
    assert_eq!(planned_read.task.state, TaskState::Planned);
    assert!(planned_read.task.claim.is_none());
    assert!(records.lock().unwrap()[before].is_empty());

    let other_title: lorebay_core::TaskTitle = "Other agent task".to_owned().try_into().unwrap();
    let other_task = state
        .run_write(async |w| lorebay_core::create_task(w, other, SPACE, other_title).await)
        .await
        .unwrap();
    let held = state
        .run_write(async |w| renew_task_claim(w, sess_a, target(&other_task)).await)
        .await
        .unwrap_err();
    assert_eq!(held.code(), "task.held");

    let finish = TaskFinishInput::builder()
        .ending(TaskEnding::Done)
        .result(Some(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Done".to_owned()))
                    .build(),
            )
            .unwrap(),
        ))
        .build();
    state
        .run_write(async |w| finish_task(w, other, target(&other_task), finish).await)
        .await
        .unwrap();
    let ended = state
        .run_write(async |w| renew_task_claim(w, sess_a, target(&other_task)).await)
        .await
        .unwrap_err();
    assert_eq!(ended.code(), "task.state_invalid");
}

pub(crate) struct StepClock(Mutex<SystemTime>);
impl Clock for StepClock {
    fn now(&self) -> SystemTime {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
impl StepClock {
    pub(crate) fn at(time: SystemTime) -> Self {
        Self(Mutex::new(time))
    }
    pub(crate) fn advance(&self, seconds: u64) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) += Duration::from_secs(seconds);
    }
}
#[expect(
    clippy::unwrap_used,
    clippy::too_many_lines,
    reason = "one scenario retains the draft across renewal and both lapse outcomes"
)]
async fn lease_lifecycle(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
    clock: &StepClock,
    task: &lorebay_core::CreatedTask,
    other: &Caller,
) {
    let planned = state
        .run_write(async |w| {
            plan_task(
                w,
                &fixture.agent,
                SPACE,
                task.task_id.expose(),
                lorebay_core::TaskTitle::try_from("Retained plan".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let planned_failed = state
        .run_write(async |w| {
            plan_task(
                w,
                &fixture.agent,
                SPACE,
                task.task_id.expose(),
                lorebay_core::TaskTitle::try_from("Failed plan".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    state
        .run_write(async |w| claim_task(w, other, target(&planned)).await)
        .await
        .unwrap();
    clock.advance(11);
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| lorebay_core::change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
    assert!(
        read_at(state, &fixture.person, task)
            .await
            .claim
            .unwrap()
            .lapsed
    );
    let draft_result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .next(Some("Partial work".to_owned()))
            .build(),
    )
    .unwrap();
    let draft = TaskChanges::builder()
        .title(None)
        .state(None)
        .result(Some(draft_result))
        .build();
    state
        .run_write(async |w| change_task(w, &fixture.agent, target(task), draft).await)
        .await
        .unwrap();
    assert!(
        !read_at(state, &fixture.person, task)
            .await
            .claim
            .unwrap()
            .lapsed
    );
    let request = state
        .run_write(async |w| {
            lorebay_core::ask_question(
                w,
                &fixture.agent,
                SPACE,
                serde_json::from_value(serde_json::json!({
                    "to":fixture.person.person_id,"task_id":task.task_id,
                    "question":"Review the draft?", "wait":false
                }))
                .unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    clock.advance(41);
    let refused = state
        .run_write(async |w| claim_task(w, &fixture.agent, target(task)).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.failed");
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| lorebay_core::change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
    let failed = read_at(state, &fixture.person, task).await;
    assert_eq!(failed.state, TaskState::Failed);
    let (withdrawn, _) = lorebay_core::read_person_request_by_id(
        state,
        &fixture.person,
        &request.request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(
        withdrawn.details.status,
        lorebay_core::PersonRequestStatus::Withdrawn
    );
    assert!(withdrawn.decided_by.is_none());

    let events = super::helpers::wait_for_events(&fixture.database, 1, |e| {
        e.kind == "task.finished"
            && e.refs.record.as_ref().and_then(|r| r.key.as_deref()) == Some(task.key.as_str())
    })
    .await
    .unwrap();
    let event = events
        .iter()
        .find(|e| {
            e.kind == "task.finished"
                && e.refs.record.as_ref().and_then(|r| r.key.as_deref()) == Some(task.key.as_str())
        })
        .unwrap();
    assert!(event.actor.is_none());
    assert_eq!(
        event.states.as_ref().unwrap().before.as_deref(),
        Some("working")
    );
    assert_eq!(
        event.states.as_ref().unwrap().after.as_deref(),
        Some("failed")
    );
    assert_eq!(
        event.metadata["agent"],
        serde_json::json!(fixture.agent.agent.as_ref().unwrap().id)
    );
    assert_eq!(
        event.recipients,
        vec![uuid::Uuid::parse_str(fixture.person.person_id()).unwrap()]
    );
    let failed_result = failed.result.as_ref().unwrap();
    assert_eq!(failed_result.headline, None);
    assert_eq!(failed_result.next.as_deref(), Some("Partial work"));
    assert_eq!(
        failed_result.empty_sections,
        vec![
            lorebay_core::ResultSection::Headline,
            lorebay_core::ResultSection::Deliverables,
            lorebay_core::ResultSection::Decisions,
            lorebay_core::ResultSection::Verified,
            lorebay_core::ResultSection::Open,
            lorebay_core::ResultSection::Confidence,
        ]
    );
    assert_eq!(failed.result_version, 0);
    assert_eq!(
        failed.failure,
        Some(TaskFailure {
            reason: "Ended without a result: nothing recorded for 30 s".to_owned(),
            source: TaskFailureSource::Rule,
            tried: None,
            needs: None,
            next: None,
        })
    );
    assert!(
        read_task_results(
            state,
            &fixture.person,
            SPACE,
            &task.key,
            super::helpers::page()
        )
        .await
        .unwrap()
        .items
        .is_empty()
    );
    assert_eq!(
        failed.state_reason.as_deref(),
        Some("Ended without a result: nothing recorded for 30 s")
    );
    let returned = read_at(state, &fixture.person, &planned).await;
    assert_eq!(returned.state, TaskState::Planned);
    assert!(returned.holder.is_none());
    assert_eq!(returned.person, "alice");
    let changes = TaskChanges::builder()
        .title(Some("Old write".to_owned().try_into().unwrap()))
        .state(None)
        .result(None)
        .build();
    let refused = state
        .run_write(async |w| change_task(w, other, target(&planned), changes).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.claim_lapsed");
    state
        .run_write(async |w| claim_task(w, &fixture.agent, target(&planned)).await)
        .await
        .unwrap();
    assert_planned_finish_recipients(fixture, (&planned, &planned_failed, other)).await;
}

#[tokio::test]
async fn lapsed_child_under_canceled_parent_cascades_to_planned_descendants() {
    with_postgres(assert_lapsed_cascade).await;
    super::helpers::with_sqlite(async |fixture, _| assert_lapsed_cascade(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "a failed write fails the lapsed-cascade scenario"
)]
async fn plan_for(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    parent: &CreatedTask,
    name: &str,
) -> CreatedTask {
    let title = lorebay_core::TaskTitle::try_from(name.to_owned()).unwrap();
    state
        .run_write(async |w| plan_task(w, caller, SPACE, parent.task_id.expose(), title).await)
        .await
        .unwrap()
}

#[expect(clippy::unwrap_used, reason = "a failed write fails the claim helper")]
async fn claim_for(state: &lorebay_core::LibraryState, caller: &Caller, task: &CreatedTask) {
    state
        .run_write(async |w| claim_task(w, caller, target(task)).await)
        .await
        .unwrap();
}

#[expect(
    clippy::unwrap_used,
    reason = "a failed write fails the lapsed-cascade scenario"
)]
async fn assert_lapsed_cascade(fixture: &Fixture) {
    fixture.space().await;
    let other = fixture.agent_named(&fixture.person, "Other worker").await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let timers = lorebay_core::TaskTimers::builder()
        .claim_lease(Duration::from_secs(10))
        .lapse(Duration::from_secs(86_400))
        .build();
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers),
        ..Default::default()
    });
    let parent = new_task(&state, &fixture.agent, "Canceled parent").await;
    let orphaned = plan_for(&state, &fixture.agent, &parent, "Lapsed child").await;
    claim_for(&state, &other, &orphaned).await;
    let grandchild = plan_for(&state, &other, &orphaned, "Planned grandchild").await;
    clock.advance(20);
    claim_for(&state, &fixture.agent, &parent).await;
    clock.advance(25);
    let cancel = CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::NotNeeded,
            words: TaskReason::try_from("Parent stopped".to_owned()).unwrap(),
            of: None,
        })
        .build();
    state
        .run_write(async |w| cancel_task(w, &fixture.agent, target(&parent), cancel).await)
        .await
        .unwrap();
    assert_eq!(
        read_at(&state, &fixture.person, &grandchild).await.state,
        TaskState::Planned
    );
    clock.advance(86_402);
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| lorebay_core::change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
    let ended_child = read_at(&state, &fixture.person, &orphaned).await;
    assert_eq!(ended_child.state, TaskState::Canceled);
    assert_eq!(
        ended_child.state_reason.as_deref(),
        Some(format!("not needed: {} was canceled", parent.key).as_str())
    );
    let ended_grandchild = read_at(&state, &fixture.person, &grandchild).await;
    assert_eq!(ended_grandchild.state, TaskState::Canceled);
    assert_eq!(
        ended_grandchild.state_reason.as_deref(),
        Some(format!("not needed: {} was canceled", orphaned.key).as_str())
    );
}

#[tokio::test]
async fn lapsed_waiting_child_with_expired_pick_under_canceled_parent_cascades() {
    with_postgres(assert_waiting_pick_lapsed_cascade).await;
    super::helpers::with_sqlite(async |fixture, _| {
        assert_waiting_pick_lapsed_cascade(fixture).await;
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "a failed write fails the waiting-pick lapsed-cascade scenario"
)]
async fn assert_waiting_pick_lapsed_cascade(fixture: &Fixture) {
    fixture.space().await;
    let other = fixture.agent_named(&fixture.person, "Other worker").await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let timers = lorebay_core::TaskTimers::builder()
        .claim_lease(Duration::from_secs(10))
        .lapse(Duration::from_secs(86_400))
        .build();
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers),
        ..Default::default()
    });
    let parent = new_task(&state, &fixture.agent, "Canceled parent").await;
    let orphaned = plan_for(&state, &fixture.agent, &parent, "Waiting lapsed child").await;
    claim_for(&state, &other, &orphaned).await;
    let grandchild = plan_for(&state, &other, &orphaned, "Planned grandchild").await;
    claim_for(&state, &fixture.agent, &parent).await;
    let cancel = CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::NotNeeded,
            words: TaskReason::try_from("Parent stopped".to_owned()).unwrap(),
            of: None,
        })
        .build();
    state
        .run_write(async |w| cancel_task(w, &fixture.agent, target(&parent), cancel).await)
        .await
        .unwrap();
    seed_expired_pick_wait(&state, fixture, &other, &orphaned).await;
    clock.advance(86_402);
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| lorebay_core::change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
    let ended_child = read_at(&state, &fixture.person, &orphaned).await;
    assert_eq!(ended_child.state, TaskState::Canceled);
    let ended_grandchild = read_at(&state, &fixture.person, &grandchild).await;
    assert_eq!(ended_grandchild.state, TaskState::Canceled);
    assert_eq!(
        ended_grandchild.state_reason.as_deref(),
        Some(format!("not needed: {} was canceled", orphaned.key).as_str())
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "waiting-pick setup panics on unexpected request or hold failure"
)]
async fn seed_expired_pick_wait(
    state: &lorebay_core::LibraryState,
    fixture: &Fixture,
    worker: &Caller,
    task: &CreatedTask,
) {
    let q_body = serde_json::json!({
        "to": fixture.person.person_id,
        "task_id": task.task_id,
        "question": "Continue?",
        "options": [{"label": "Yes"}],
        "wait": true
    });
    let asked = state
        .run_write(async |w| {
            ask_question(w, worker, SPACE, serde_json::from_value(q_body).unwrap()).await
        })
        .await
        .unwrap();
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let words = serde_json::to_value(asked.request.details.words.unwrap()).unwrap();
    let ans = serde_json::from_value(serde_json::json!({
        "option": words["options"][0]["id"],
        "hold": true
    }))
    .unwrap();
    let req_id = asked.request.details.id;
    state
        .run_write(async |w| answer_request(w, &web, SPACE, &req_id, ans).await)
        .await
        .unwrap();
    fixture
        .database
        .execute(
            &Query::update()
                .table(Alias::new("space_request_hold"))
                .value(
                    Alias::new("deadline_at"),
                    Utc::now() - TimeDelta::seconds(15),
                )
                .and_where(
                    Expr::col(Alias::new("request_id")).eq(Uuid::parse_str(&req_id).unwrap()),
                )
                .and_where(Expr::col(Alias::new("state")).eq("held"))
                .to_owned(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn cancel_task_locks_descendants_in_ascending_id_order_before_requests() {
    with_postgres(assert_cancel_lock_order).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "lock-order assertions panic on unexpected query failure"
)]
async fn assert_cancel_lock_order(f: &Fixture) {
    f.space().await;
    let agent_b = f.agent_named(&f.person, "Worker B").await;
    let agent_c = f.agent_named(&f.person, "Worker C").await;
    let p = f.task("Root").await;
    let c1 = plan_for(&f.state, &f.agent, &p, "C1").await;
    claim_for(&f.state, &agent_b, &c1).await;
    let g1 = plan_for(&f.state, &agent_b, &c1, "G1").await;
    claim_for(&f.state, &agent_c, &g1).await;
    remove_agent(&f.state, &f.person, SPACE, agent_b.agent().unwrap(), true)
        .await
        .unwrap();
    let c2 = plan_for(&f.state, &f.agent, &p, "C2").await;
    let req = f
        .state
        .run_write(async |w| {
            let body = serde_json::json!({
                "to": f.person.person_id, "task_id": p.task_id, "question": "Stop?", "wait": false
            });
            ask_question(w, &f.agent, SPACE, serde_json::from_value(body).unwrap()).await
        })
        .await
        .unwrap();
    let task_uuid = async |task: &CreatedTask| -> Uuid {
        let rid = decode_task_id(task.task_id.expose()).unwrap();
        let row = f
            .database
            .query_one(
                Query::select()
                    .column(Alias::new("id"))
                    .from(Alias::new("space_task"))
                    .and_where(Expr::col(Alias::new("random_id")).eq(rid)),
            )
            .await;
        row.unwrap().unwrap().try_get_by_index(0).unwrap()
    };
    let blocked_req = seed_held_blocking_request(f, &p).await;
    let (g1_id, c2_id) = (task_uuid(&g1).await, task_uuid(&c2).await);
    assert!(g1_id < c2_id);
    let ids = (
        g1_id,
        c2_id,
        req.request.details.id.as_str(),
        blocked_req.as_str(),
    );
    verify_cancel_lock_order(f, &p, (&c1, &c2, &g1), ids).await;
}

fn relay_state(f: &Fixture) -> (lorebay_core::LibraryState, Caller) {
    let (resolver, id) = (
        Arc::new(TestCallerResolver::default()),
        Uuid::now_v7().to_string(),
    );
    resolver.set_relay_sign_in(
        &id,
        RelaySignIn {
            posts: false,
            tool_name: "Juno".into(),
            tool_version: None,
            vendor: RelayVendor {
                code: None,
                name: "Juno".into(),
                strength: "self_described".into(),
            },
        },
    );
    let state = f.state_with(Gates {
        caller: Some(resolver),
        ..Default::default()
    });
    let agent = Caller {
        agent_sign_in_id: Some(id),
        channel: Some(ActorChannel::Mcp),
        ..f.agent.clone()
    };
    (state, agent)
}

#[expect(
    clippy::unwrap_used,
    reason = "lock-order setup panics on unexpected request or hold failure"
)]
async fn seed_held_blocking_request(f: &Fixture, p: &CreatedTask) -> String {
    let body = serde_json::json!({
        "to": f.person.person_id, "task_id": p.task_id, "question": "Hold?", "wait": true
    });
    let ask = f.state.run_write(async |w| {
        ask_question(w, &f.agent, SPACE, serde_json::from_value(body).unwrap()).await
    });
    let blocked = ask.await.unwrap().request.details.id;
    let (relay_state, relay_agent) = relay_state(f);
    let answer = RequestAnswer {
        text: Some("Ok".into()),
        quote: Some("Ok".into()),
        ..Default::default()
    };
    relay_state
        .run_write(async |w| answer_request(w, &relay_agent, SPACE, &blocked, answer).await)
        .await
        .unwrap();
    let req_uuid = Uuid::parse_str(&blocked).unwrap();
    let is_resolved = |e: &lorebay_core::Event| {
        e.kind == "request.resolved" && e.refs.record.as_ref().is_some_and(|r| r.id == req_uuid)
    };
    let events = wait_for_events(&f.database, 1, is_resolved).await.unwrap();
    let decision: Uuid = events
        .into_iter()
        .rev()
        .find(is_resolved)
        .map(|e| serde_json::from_value(e.metadata["decision"].clone()).unwrap())
        .unwrap();
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..f.person.clone()
    };
    let hold: NotMeRequestInput =
        serde_json::from_value(serde_json::json!({"decision": decision, "hold": true})).unwrap();
    f.state
        .run_write(async |w| not_me_request(w, &web, PersonRequestTarget::Id(&blocked), hold).await)
        .await
        .unwrap();
    blocked
}

fn lock_row_query(table: &'static str, id: Uuid) -> SelectStatement {
    Query::select()
        .column(Asterisk)
        .from(Alias::new(table))
        .and_where(Expr::col(Alias::new("id")).eq(id))
        .lock(LockType::Update)
        .to_owned()
}

#[expect(
    clippy::unwrap_used,
    reason = "lock-order assertions panic on unexpected DB or task failure"
)]
async fn verify_cancel_lock_order(
    f: &Fixture,
    p: &CreatedTask,
    (c1, c2, g1): (&CreatedTask, &CreatedTask, &CreatedTask),
    (g1_id, c2_id, req_id, blocked_id): (Uuid, Uuid, &str, &str),
) {
    let held = f.database.begin().await.unwrap();
    assert!(
        held.query_one(&lock_row_query("space_task", g1_id))
            .await
            .unwrap()
            .is_some()
    );
    let (canceler, mut pid) = f.state_reporting_pid();
    let (caller, target_p) = (f.agent.clone(), p.clone());
    let cancel = CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::NotNeeded,
            words: TaskReason::try_from("Stop".to_owned()).unwrap(),
            of: None,
        })
        .build();
    let canceling = tokio::spawn(async move {
        canceler
            .run_write(async |w| cancel_task(w, &caller, target(&target_p), cancel).await)
            .await
    });
    f.wait_for_lock(next_pid(&mut pid).await).await;
    wait_for_database_lock_waiters(&f.database, 1, |q| {
        q.iter().any(|s| s.contains("\"space_task\""))
    })
    .await
    .unwrap();
    assert!(
        held.query_one(&lock_row_query("space_task", c2_id))
            .await
            .unwrap()
            .is_some()
    );
    for id in [req_id, blocked_id] {
        let req_uuid = Uuid::parse_str(id).unwrap();
        assert!(
            held.query_one(&lock_row_query("space_person_request", req_uuid))
                .await
                .unwrap()
                .is_some()
        );
    }
    held.rollback().await.unwrap();
    canceling.await.unwrap().unwrap();
    for t in [c1, c2] {
        assert_eq!(f.read(t).await.task.state, TaskState::Canceled);
    }
    assert_eq!(f.read(g1).await.task.state, TaskState::Working);
    let r = read_person_request(&f.state, &f.person, SPACE, req_id)
        .await
        .unwrap();
    assert_eq!(r.details.status, PersonRequestStatus::Withdrawn);
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions verify planned finish recipient filtering"
)]
async fn assert_planned_finish_recipients(
    fixture: &Fixture,
    (planned, planned_failed, other): (&CreatedTask, &CreatedTask, &Caller),
) {
    let state = &fixture.state;
    let done_input = TaskFinishInput::builder()
        .ending(TaskEnding::Done)
        .result(Some(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Planned done".to_owned()))
                    .build(),
            )
            .unwrap(),
        ))
        .build();
    state
        .run_write(async |w| finish_task(w, &fixture.agent, target(planned), done_input).await)
        .await
        .unwrap();
    let done_event = wait_task_event(fixture, "task.finished", &planned.key).await;
    assert_eq!(
        done_event.states.as_ref().unwrap().after.as_deref(),
        Some("done")
    );
    assert!(done_event.recipients.is_empty());

    state
        .run_write(async |w| claim_task(w, other, target(planned_failed)).await)
        .await
        .unwrap();
    let failed_input = TaskFinishInput::builder()
        .ending(TaskEnding::Failed(
            TaskFailureInput::builder()
                .reason(TaskReason::try_from("Blocked".to_owned()).unwrap())
                .build(),
        ))
        .build();
    state
        .run_write(async |w| finish_task(w, other, target(planned_failed), failed_input).await)
        .await
        .unwrap();
    let failed_event = wait_task_event(fixture, "task.finished", &planned_failed.key).await;
    assert_eq!(
        failed_event.states.as_ref().unwrap().after.as_deref(),
        Some("failed")
    );
    assert_eq!(
        failed_event.recipients,
        vec![uuid::Uuid::parse_str(&other.person_id).unwrap()]
    );
    assert_only_sponsor_opens(fixture, planned_failed, other).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions verify who may open a failed task"
)]
async fn assert_only_sponsor_opens(fixture: &Fixture, task: &CreatedTask, agent: &Caller) {
    let sponsor = Caller {
        person_id: agent.person_id.clone(),
        channel: Some(ActorChannel::Cli),
        ..fixture.person.clone()
    };
    // The space's Owner reads the task too, and is not its sponsor.
    let owner = Caller {
        channel: Some(ActorChannel::Cli),
        ..fixture.person.clone()
    };
    let opened = Query::select()
        .column(Alias::new("sponsor_opened_at"))
        .from(Alias::new("space_task"))
        .and_where(Expr::col(Alias::new("sponsor_opened_at")).is_not_null())
        .to_owned();
    for (caller, expected) in [(agent, 0), (&owner, 0), (&sponsor, 1)] {
        let read = read_task_by_id(&fixture.state, caller, task.task_id.expose(), None)
            .await
            .unwrap();
        record_task_opening_if_needed(&fixture.state, caller, &read, None)
            .await
            .unwrap();
        let rows = fixture.database.query_all(&opened).await.unwrap();
        assert_eq!(rows.len(), expected);
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions fail when the expected task event is absent"
)]
async fn wait_task_event(fixture: &Fixture, kind: &str, key: &str) -> lorebay_core::Event {
    let events = super::helpers::wait_for_events(&fixture.database, 1, |e| {
        e.kind == kind && e.refs.record.as_ref().and_then(|r| r.key.as_deref()) == Some(key)
    })
    .await
    .unwrap();
    events
        .into_iter()
        .find(|e| {
            e.kind == kind && e.refs.record.as_ref().and_then(|r| r.key.as_deref()) == Some(key)
        })
        .unwrap()
}

#[expect(
    clippy::too_many_lines,
    clippy::unwrap_used,
    reason = "one clock-driven lease and gap history distinguishes quiet from lapse and checks clearing facts"
)]
async fn quiet_lifecycle(fixture: &Fixture, state: &lorebay_core::LibraryState, clock: &StepClock) {
    let task = state
        .run_write(async |w| {
            lorebay_core::create_task(
                w,
                &fixture.agent,
                SPACE,
                lorebay_core::TaskTitle::try_from("Quiet work".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    clock.advance(5);
    quiet_steps(state).await;
    assert!(
        lorebay_core::read_task_by_id(state, &fixture.person, task.task_id.expose(), None)
            .await
            .unwrap()
            .task
            .flags
            .iter()
            .any(|flag| flag.kind == TaskFlagKind::Quiet)
    );
    let before_quiet_claim = read_at(state, &fixture.person, &task)
        .await
        .claim
        .unwrap()
        .lapses_at;
    clock.advance(2);
    let lease_only = state
        .run_write(async |w| renew_task_claim(w, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    assert!(lease_only.task.claim.unwrap().lapses_at > before_quiet_claim);
    assert!(
        read_at(state, &fixture.person, &task)
            .await
            .flags
            .iter()
            .any(|flag| flag.kind == TaskFlagKind::Quiet)
    );
    state
        .run_write(async |w| claim_task(w, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    assert!(
        read_at(state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
    let foreign = Caller {
        tenant_id: super::helpers::SECOND_TENANT_ID.into(),
        person_id: uuid::Uuid::now_v7().to_string(),
        ..fixture.agent.clone()
    };
    let person = Caller {
        agent: None,
        ..foreign.clone()
    };
    super::helpers::spawn_tenant(state.clone(), person.clone())
        .await
        .unwrap()
        .unwrap();
    state
        .run_write(async |w| {
            add_person(
                w,
                &person.tenant_id,
                TenantKind::Org,
                &person.person_id,
                PersonDetails::new("alice".into(), "Alice".into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    lorebay_core::create_space_as_owner(
        state,
        &person,
        lorebay_core::NewSpace::new("Team".into(), None).unwrap(),
    )
    .await
    .unwrap();
    fixture.join_agent(&foreign, SPACE).await;
    let foreign_task = super::helpers::new_task(state, &foreign, "Other history").await;
    for (caller, checkpoint_task, seconds) in [
        (&foreign, &foreign_task, &[1, 1, 1, 1, 1, 1, 1][..]),
        (&fixture.agent, &task, &[0, 1, 1, 1, 9, 9, 9][..]),
    ] {
        for seconds in seconds {
            clock.advance(*seconds);
            state
                .run_write(async |w| {
                    lorebay_core::add_checkpoint(
                        w,
                        caller,
                        target(checkpoint_task),
                        lorebay_core::NewCheckpoint::builder()
                            .headline(
                                lorebay_core::CheckpointHeadline::try_from("Progress".to_owned())
                                    .unwrap(),
                            )
                            .body(None)
                            .steps(None)
                            .build(),
                    )
                    .await
                })
                .await
                .unwrap();
        }
    }
    clock.advance(5);
    quiet_steps(state).await;
    assert!(
        read_at(state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
    clock.advance(6);
    quiet_steps(state).await;
    let quiet = read_at(state, &fixture.person, &task).await;
    assert_eq!(quiet.state, TaskState::Working);
    assert!(
        quiet
            .flags
            .iter()
            .any(|flag| flag.kind == TaskFlagKind::Quiet)
    );
    let groups = lorebay_core::list_task_groups(
        state,
        &fixture.person,
        SPACE,
        lorebay_core::PageOptions::new(None, None).unwrap(),
        lorebay_core::TaskGroupQuery::builder()
            .filters(
                lorebay_core::TaskFilters::builder()
                    .person(None)
                    .agent(None)
                    .state(None)
                    .own(false)
                    .keyword(None)
                    .build(),
            )
            .group(None)
            .build(),
    )
    .await
    .unwrap();
    assert!(
        groups
            .items
            .iter()
            .any(|row| row.task_id.expose() == task.task_id.expose()
                && row.group == Some(lorebay_core::TaskGroup::FailedOrQuiet))
    );
    state
        .run_write(async |w| claim_task(w, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    assert!(
        read_at(state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
    let planned = state
        .run_write(async |w| {
            plan_task(
                w,
                &fixture.agent,
                SPACE,
                task.task_id.expose(),
                lorebay_core::TaskTitle::try_from("Not started".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    clock.advance(86_401);
    let read =
        lorebay_core::read_task_by_id(state, &fixture.person, planned.task_id.expose(), None)
            .await
            .unwrap();
    assert!(read.task.claim.is_none());
    assert!(
        read.task
            .flags
            .iter()
            .any(|flag| flag.kind == TaskFlagKind::NotStarted)
    );
    waiting_silent_lifecycle(fixture, state, clock).await;
}

#[expect(
    clippy::too_many_lines,
    clippy::unwrap_used,
    reason = "one clock-driven scenario verifies waiting agent_silent appearance, list exclusion, clearing, and cancel parity"
)]
async fn waiting_silent_lifecycle(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
    clock: &StepClock,
) {
    let silent_agent = fixture.agent_named(&fixture.agent, "Silent worker").await;
    let task = state
        .run_write(async |w| {
            lorebay_core::create_task(
                w,
                &silent_agent,
                SPACE,
                lorebay_core::TaskTitle::try_from("Waiting silence".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let question = state
        .run_write(async |w| {
            lorebay_core::ask_question(
                w,
                &silent_agent,
                SPACE,
                serde_json::from_value(serde_json::json!({
                    "to": fixture.person.person_id,
                    "task_id": task.task_id,
                    "question": "Need confirmation?",
                    "wait": true
                }))
                .unwrap(),
            )
            .await
        })
        .await
        .unwrap();

    // No recorded agent_activity call: even after 24 h, flag stays absent and cancel is refused.
    clock.advance(86_400);
    let no_call = read_at(state, &fixture.person, &task).await;
    assert_eq!(no_call.state, TaskState::Waiting);
    assert!(no_call.flags.is_empty());
    let cancel_input = CancelTaskInput {
        reason: TaskCancelReason::Person("Stopped".to_owned().try_into().unwrap()),
        side_effects: None,
        confirm: true,
    };
    let refused = state
        .run_write(async |w| {
            cancel_task(w, &fixture.person, target(&task), cancel_input.clone()).await
        })
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.not_abandoned");

    lorebay_core::record_agent_call(state, &silent_agent)
        .await
        .unwrap();
    // A call within the save interval leaves the last call as it was.
    clock.advance(30);
    lorebay_core::record_agent_call(state, &silent_agent)
        .await
        .unwrap();
    clock.advance(86_369);
    assert!(
        read_at(state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
    let refused = state
        .run_write(async |w| {
            cancel_task(w, &fixture.person, target(&task), cancel_input.clone()).await
        })
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.not_abandoned");

    clock.advance(1);
    let expected_1d = vec![TaskFlag {
        kind: TaskFlagKind::AgentSilent,
        words: "agent silent for 1 d".into(),
    }];
    let silent_1d = read_at(state, &fixture.person, &task).await;
    assert_eq!(silent_1d.flags, expected_1d);
    let by_id = lorebay_core::read_task_by_id(state, &fixture.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert_eq!(by_id.task.flags, expected_1d);

    let space_list = lorebay_core::list_task_groups(
        state,
        &fixture.person,
        SPACE,
        lorebay_core::PageOptions::new(None, None).unwrap(),
        lorebay_core::TaskGroupQuery::builder()
            .filters(
                lorebay_core::TaskFilters::builder()
                    .person(None)
                    .agent(None)
                    .state(None)
                    .own(false)
                    .keyword(None)
                    .build(),
            )
            .group(None)
            .build(),
    )
    .await
    .unwrap();
    assert!(
        space_list
            .items
            .iter()
            .find(|row| row.task_id.expose() == task.task_id.expose())
            .unwrap()
            .flags
            .is_empty()
    );
    let ns_list = lorebay_core::list_namespace_tasks(
        state,
        &fixture.person,
        lorebay_core::PageOptions::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert!(
        ns_list
            .items
            .iter()
            .find(|row| row.summary.task_id.expose() == task.task_id.expose())
            .unwrap()
            .summary
            .flags
            .is_empty()
    );

    clock.advance(86_400);
    let silent_2d = read_at(state, &fixture.person, &task).await;
    assert_eq!(
        silent_2d.flags,
        vec![TaskFlag {
            kind: TaskFlagKind::AgentSilent,
            words: "agent silent for 2 d".into(),
        }]
    );

    lorebay_core::record_agent_call(state, &silent_agent)
        .await
        .unwrap();
    assert!(
        read_at(state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
    let refused = state
        .run_write(async |w| {
            cancel_task(w, &fixture.person, target(&task), cancel_input.clone()).await
        })
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.not_abandoned");

    clock.advance(86_400);
    assert_eq!(
        read_at(state, &fixture.person, &task).await.flags,
        expected_1d
    );
    state
        .run_write(async |w| {
            lorebay_core::answer_request(
                w,
                &fixture.person,
                SPACE,
                &question.request.details.id,
                lorebay_core::RequestAnswer {
                    text: Some("Proceed".into()),
                    hold: None,
                    ..lorebay_core::RequestAnswer::default()
                },
            )
            .await
        })
        .await
        .unwrap();
    let resumed = read_at(state, &fixture.person, &task).await;
    assert_eq!(resumed.state, TaskState::Working);
    assert!(resumed.flags.is_empty());

    let cancel_target = state
        .run_write(async |w| {
            lorebay_core::create_task(
                w,
                &silent_agent,
                SPACE,
                lorebay_core::TaskTitle::try_from("Waiting cancel".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    state
        .run_write(async |w| {
            lorebay_core::ask_question(
                w,
                &silent_agent,
                SPACE,
                serde_json::from_value(serde_json::json!({
                    "to": fixture.person.person_id,
                    "task_id": cancel_target.task_id,
                    "question": "Cancel check?",
                    "wait": true
                }))
                .unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    lorebay_core::record_agent_call(state, &silent_agent)
        .await
        .unwrap();
    clock.advance(86_400);
    assert_eq!(
        read_at(state, &fixture.person, &cancel_target).await.flags,
        expected_1d
    );
    let canceled = state
        .run_write(async |w| {
            cancel_task(w, &fixture.person, target(&cancel_target), cancel_input).await
        })
        .await
        .unwrap();
    assert_eq!(canceled.read.task.state, TaskState::Canceled);
    assert!(canceled.read.task.flags.is_empty());
    let read_canceled = read_at(state, &fixture.person, &cancel_target).await;
    assert_eq!(read_canceled.state, TaskState::Canceled);
    assert!(read_canceled.flags.is_empty());
}

#[expect(
    clippy::unwrap_used,
    clippy::too_many_lines,
    reason = "one confirmation crosses a median change and observes the routed cancellation event"
)]
async fn quiet_confirmation(fixture: &Fixture, clock: &Arc<StepClock>, other: &Caller) {
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(lorebay_core::TaskTimers {
            claim_lease: Duration::from_secs(3600),
            quiet: Duration::from_secs(60),
            quiet_early: Duration::from_secs(30),
            ..Default::default()
        }),
        ..Default::default()
    });
    let task = super::helpers::new_task(&state, &fixture.agent, "Quiet confirmation").await;
    let self_abandoned =
        super::helpers::new_task(&state, &fixture.agent, "Self-canceled abandoned").await;
    assert!(task.claim.is_some());
    clock.advance(70);
    quiet_steps(&state).await;
    let input = CancelTaskInput {
        reason: TaskCancelReason::Person("Stopped".to_owned().try_into().unwrap()),
        side_effects: None,
        confirm: false,
    };
    let preview = state
        .run_write(async |w| {
            lorebay_core::cancel_task(w, &fixture.person, target(&task), input).await
        })
        .await
        .unwrap_err();
    assert_eq!(preview.code(), "validation.failed");
    let history_clock = Arc::new(StepClock::at(clock.now() - Duration::from_secs(1800)));
    let history = fixture.state_with(Gates {
        clock: Some(history_clock.clone()),
        ..Default::default()
    });
    let cadence = super::helpers::new_task(&history, &fixture.agent, "Cadence history").await;
    for _ in 0..7 {
        history
            .run_write(async |w| {
                lorebay_core::add_checkpoint(
                    w,
                    &fixture.agent,
                    target(&cadence),
                    lorebay_core::NewCheckpoint {
                        headline: "Progress".to_owned().try_into().unwrap(),
                        body: None,
                        steps: None,
                    },
                )
                .await
            })
            .await
            .unwrap();
        history_clock.advance(120);
    }
    let refused = state
        .run_write(async |w| {
            lorebay_core::cancel_task(
                w,
                &fixture.person,
                target(&task),
                CancelTaskInput {
                    reason: TaskCancelReason::Person("Stopped".to_owned().try_into().unwrap()),
                    side_effects: None,
                    confirm: true,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.not_abandoned");
    quiet_steps(&state).await;
    assert!(
        read_at(&state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
    clock.advance(3601);
    state
        .run_write(async |w| {
            lorebay_core::cancel_task(
                w,
                &fixture.person,
                target(&self_abandoned),
                CancelTaskInput {
                    reason: TaskCancelReason::Person(
                        "Sponsor stopped".to_owned().try_into().unwrap(),
                    ),
                    side_effects: None,
                    confirm: true,
                },
            )
            .await
        })
        .await
        .unwrap();
    let self_cancel_event = wait_task_event(fixture, "task.canceled", &self_abandoned.key).await;
    assert!(self_cancel_event.recipients.is_empty());
    change_space_member_role(&state, &fixture.person, SPACE, "bob", SpaceRole::Admin)
        .await
        .unwrap();
    let admin = Caller {
        agent: None,
        ..other.clone()
    };
    state
        .run_write(async |w| {
            lorebay_core::cancel_task(
                w,
                &admin,
                target(&task),
                CancelTaskInput {
                    reason: TaskCancelReason::Person(
                        "Stopped by admin".to_owned().try_into().unwrap(),
                    ),
                    side_effects: None,
                    confirm: true,
                },
            )
            .await
        })
        .await
        .unwrap();
    let events = super::helpers::wait_for_events(&fixture.database, 1, |e| {
        e.kind == "task.canceled"
            && e.refs.record.as_ref().and_then(|r| r.key.as_deref()) == Some(task.key.as_str())
    })
    .await
    .unwrap();
    let event = events
        .iter()
        .find(|e| {
            e.kind == "task.canceled"
                && e.refs.record.as_ref().and_then(|r| r.key.as_deref()) == Some(task.key.as_str())
        })
        .unwrap();
    assert_eq!(
        event.states.as_ref().unwrap().before.as_deref(),
        Some("working")
    );
    assert_eq!(
        event.states.as_ref().unwrap().after.as_deref(),
        Some("canceled")
    );
    assert_eq!(
        event.metadata["agent"],
        serde_json::json!(fixture.agent.agent.as_ref().unwrap().id)
    );
    assert_eq!(
        event.recipients,
        vec![uuid::Uuid::parse_str(fixture.person.person_id()).unwrap()]
    );
    assert_eq!(
        event.actor.as_ref().unwrap().person_id.to_string(),
        admin.person_id
    );
    assert_duplicate_cancel(fixture, &state).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies duplicate cancel target isolation, phrase and deletion cleanup"
)]
async fn assert_duplicate_cancel(fixture: &Fixture, state: &lorebay_core::LibraryState) {
    create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Second".into(), Some("second-team".into())).unwrap(),
    )
    .await
    .unwrap();
    fixture.join_agent(&fixture.agent, "second-team").await;
    let other_space_task = state
        .run_write(async |w| {
            lorebay_core::create_task(
                w,
                &fixture.agent,
                "second-team",
                super::helpers::title("Other space"),
            )
            .await
        })
        .await
        .unwrap();
    let dup_target = super::helpers::new_task(state, &fixture.agent, "Primary work").await;
    let dup_cancel = super::helpers::new_task(state, &fixture.agent, "Duplicate work").await;
    assert_bad_duplicate_of(fixture, state, &dup_cancel, &other_space_task).await;
    let valid = CancelTaskInput {
        reason: TaskCancelReason::Agent {
            code: TaskCancelCode::Duplicate,
            words: "Merged into primary".to_owned().try_into().unwrap(),
            of: Some(dup_target.task_id.expose().clone()),
        },
        side_effects: Some("Left a scratch branch".to_owned().try_into().unwrap()),
        confirm: true,
    };
    assert_duplicate_cancel_success(fixture, state, (&dup_target, &dup_cancel), valid).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies invalid duplicate target refusals match cleanly"
)]
async fn assert_bad_duplicate_of(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
    dup_cancel: &CreatedTask,
    other_space_task: &CreatedTask,
) {
    let bad_self = CancelTaskInput {
        reason: TaskCancelReason::Agent {
            code: TaskCancelCode::Duplicate,
            words: "Same task".to_owned().try_into().unwrap(),
            of: Some(dup_cancel.task_id.expose().clone()),
        },
        side_effects: None,
        confirm: true,
    };
    let bad_other = CancelTaskInput {
        reason: TaskCancelReason::Agent {
            code: TaskCancelCode::Duplicate,
            words: "Other space".to_owned().try_into().unwrap(),
            of: Some(other_space_task.task_id.expose().clone()),
        },
        side_effects: None,
        confirm: true,
    };
    let err_self = state
        .run_write(async |w| cancel_task(w, &fixture.agent, target(dup_cancel), bad_self).await)
        .await
        .unwrap_err();
    let err_other = state
        .run_write(async |w| cancel_task(w, &fixture.agent, target(dup_cancel), bad_other).await)
        .await
        .unwrap_err();
    assert_eq!(err_self.code(), "validation.failed");
    assert_eq!(err_other.code(), "validation.failed");
    assert!(matches!(
        (&err_self, &err_other),
        (
            TaskError::Validation {
                field: "reason.of",
                ..
            },
            TaskError::Validation {
                field: "reason.of",
                ..
            }
        )
    ));
    assert_eq!(err_self.to_string(), err_other.to_string());
    assert_eq!(
        read_at(state, &fixture.person, dup_cancel).await.state,
        TaskState::Working
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies valid duplicate cancel, phrase and deletion cleanup"
)]
async fn assert_duplicate_cancel_success(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
    (dup_target, dup_cancel): (&CreatedTask, &CreatedTask),
    valid: CancelTaskInput,
) {
    state
        .run_write(async |w| cancel_task(w, &fixture.agent, target(dup_cancel), valid).await)
        .await
        .unwrap();
    let cancel_event = wait_task_event(fixture, "task.canceled", &dup_cancel.key).await;
    assert!(cancel_event.recipients.is_empty());
    let read = read_at(state, &fixture.person, dup_cancel).await;
    assert_eq!(read.state, TaskState::Canceled);
    let phrase = format!("duplicate of {}", dup_target.key);
    assert_eq!(read.state_reason.as_deref(), Some(phrase.as_str()));
    assert_eq!(read.side_effects.as_deref(), Some("Left a scratch branch"));
    let cancel_reason = read.cancel_reason.unwrap();
    assert_eq!(cancel_reason.code, TaskCancelCode::Duplicate);
    assert_eq!(cancel_reason.words, "Merged into primary");
    let link = cancel_reason.of.unwrap();
    assert_eq!(link.key, dup_target.key);
    assert_eq!(link.task_id.expose(), dup_target.task_id.expose());
    state
        .run_write(async |w| delete_task(w, &fixture.person, target(dup_target)).await)
        .await
        .unwrap();
    let after_delete = read_at(state, &fixture.person, dup_cancel).await;
    assert!(after_delete.cancel_reason.unwrap().of.is_none());
    assert_eq!(after_delete.state_reason.as_deref(), Some("duplicate"));
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions require successful public operations"
)]
async fn quiet_steps(state: &lorebay_core::LibraryState) {
    let mut after = None;
    loop {
        after = state
            .run_write(async |w| lorebay_core::change_quiet_flags(w, after).await)
            .await
            .unwrap();
        if after.is_none() {
            break;
        }
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario reads use the same injected clock as writes"
)]
async fn read_at(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    task: &CreatedTask,
) -> lorebay_core::Task {
    lorebay_core::read_task_by_id(state, caller, task.task_id.expose(), None)
        .await
        .unwrap()
        .task
}

#[expect(
    clippy::unwrap_used,
    reason = "the barrier proves a locked renewal wins over an expired candidate"
)]
async fn renewal_beats_lapse(fixture: &Fixture) {
    let task = fixture.task("Renewal race").await;
    let clock = Arc::new(StepClock(Mutex::new(SystemTime::now())));
    let timers = lorebay_core::TaskTimers {
        claim_lease: Duration::from_secs(1),
        ..Default::default()
    };
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers.clone()),
        ..Default::default()
    });
    state
        .run_write(async |w| claim_task(w, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    clock.advance(2);
    let pause = Pause::default();
    let first = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers.clone()),
        before_commit: Some(pause.gate()),
        ..Default::default()
    });
    let caller = fixture.agent.clone();
    let held = task.clone();
    let first = tokio::spawn(async move {
        first
            .run_write(async |w| claim_task(w, &caller, target(&held)).await)
            .await
    });
    pause.reached().await;
    let second = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers.clone()),
        ..Default::default()
    });
    second
        .run_write(async |w| lorebay_core::change_lapsed_claims(w, None).await)
        .await
        .unwrap();
    pause.release();
    first.await.unwrap().unwrap();
    assert!(
        !read_at(&state, &fixture.person, &task)
            .await
            .claim
            .unwrap()
            .lapsed
    );
    lapse_beats_renewal(fixture, &task, clock, timers, &state).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "a commit barrier proves a late holder observes the fully applied rule outcome"
)]
async fn lapse_beats_renewal(
    fixture: &Fixture,
    task: &CreatedTask,
    clock: Arc<StepClock>,
    timers: lorebay_core::TaskTimers,
    state: &lorebay_core::LibraryState,
) {
    clock.advance(86_402);
    let pause = Pause::default();
    let job = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers),
        before_commit: Some(pause.gate()),
        ..Default::default()
    });
    let job = tokio::spawn(async move {
        job.run_write(async |w| lorebay_core::change_lapsed_claims(w, None).await)
            .await
    });
    pause.reached().await;
    let (pid_tx, mut pid) = mpsc::unbounded_channel();
    let writer = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        report_pid: Some(pid_tx),
        ..Default::default()
    });
    let caller = fixture.agent.clone();
    let held = task.clone();
    let writer = tokio::spawn(async move {
        writer
            .run_write(async |w| claim_task(w, &caller, target(&held)).await)
            .await
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    pause.release();
    assert!(job.await.unwrap().unwrap().is_some());
    assert_eq!(writer.await.unwrap().unwrap_err().code(), "task.failed");
    assert_eq!(
        read_at(state, &fixture.person, task).await.state,
        TaskState::Failed
    );
}

#[tokio::test]
async fn add_checkpoint_keeps_role_refusal_when_host_refuses_task_read() {
    super::helpers::with_sqlite(async |fixture, _| assert_ending_hidden(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "a failed write fails the refusal scenario"
)]
async fn assert_ending_hidden(fixture: &Fixture) {
    fixture.space().await;
    let bob = Caller {
        person_id: add_space_admin(fixture, "bob", "Bob").await,
        agent: None,
        ..fixture.person.clone()
    };
    let other = fixture.agent_named(&bob, "Bob worker").await;
    let task = fixture.task("Canceled work").await;
    let input = CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::NotNeeded,
            words: TaskReason::try_from("Stopped".to_owned()).unwrap(),
            of: None,
        })
        .build();
    fixture
        .state
        .run_write(async |w| cancel_task(w, &fixture.agent, target(&task), input).await)
        .await
        .unwrap();
    let content = || NewCheckpoint {
        headline: "Late".to_owned().try_into().unwrap(),
        body: None,
        steps: None,
    };
    let hidden = refused_state(fixture, task.task_id.expose().to_owned());
    for (state, code) in [
        (&hidden, "access.role_not_allowed"),
        (&fixture.state, "task.canceled"),
    ] {
        let refused = state
            .run_write(async |w| add_checkpoint(w, &other, target(&task), content()).await)
            .await
            .unwrap_err();
        assert_eq!(refused.code(), code);
    }
}

#[tokio::test]
async fn record_agent_call_passes_when_org_and_activity_rows_are_held() {
    with_postgres(async |fixture| {
        let state = an_hour_after_first_call(fixture).await;
        let tables = ["space_tenant", "agent_activity"];
        record_while_held(fixture, &state, &fixture.agent, &tables).await;
    })
    .await;
}

#[tokio::test]
async fn record_agent_call_opens_new_session_when_activity_row_is_held() {
    with_postgres(async |fixture| {
        let state = an_hour_after_first_call(fixture).await;
        let asked = state
            .run_write(async |w| {
                let question = serde_json::from_value(serde_json::json!({
                    "to": fixture.person.person_id,
                    "question": "Go on?"
                }))
                .unwrap();
                ask_question(w, &fixture.agent, SPACE, question).await
            })
            .await
            .unwrap();
        let session = Caller {
            agent_session_key: Some("second".into()),
            ..fixture.agent.clone()
        };
        record_while_held(fixture, &state, &session, &["agent_activity"]).await;
        let answer = RequestAnswer {
            text: Some("Yes".into()),
            ..RequestAnswer::default()
        };
        let id = &asked.request.details.id;
        state
            .run_write(async |w| answer_request(w, &fixture.person, SPACE, id, answer).await)
            .await
            .unwrap();
        let arrived = lorebay_core::list_arrivals(&state, &session, None)
            .await
            .unwrap();
        let kinds: Vec<_> = arrived.items.iter().map(|item| &item.kind).collect();
        assert_eq!(kinds, ["answer"]);
    })
    .await;
}

/// A state an hour past the agent's first call, so that its next call is due a save.
#[expect(
    clippy::unwrap_used,
    reason = "a failed setup fails the call scenarios"
)]
async fn an_hour_after_first_call(fixture: &Fixture) -> lorebay_core::LibraryState {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    lorebay_core::record_agent_call(&state, &fixture.agent)
        .await
        .unwrap();
    clock.advance(3600);
    state
}

/// Records a call while every row of `tables` is held, and fails if it waits for one.
#[expect(clippy::unwrap_used, reason = "a failed call fails the call scenarios")]
async fn record_while_held(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    tables: &[&str],
) {
    let held = fixture.database.begin().await.unwrap();
    for table in tables {
        let rows = Query::select()
            .column(Asterisk)
            .from(Alias::new(*table))
            .lock(LockType::Update)
            .to_owned();
        assert!(held.query_one(&rows).await.unwrap().is_some());
    }
    // Test writes have no time limit, so a call that waits shows as a lock waiter.
    let waited = tokio::select! {
        recorded = lorebay_core::record_agent_call(state, caller) => {
            recorded.unwrap();
            false
        }
        waiting = wait_for_database_lock_waiters(&fixture.database, 1, |_| true) => {
            waiting.unwrap();
            true
        }
    };
    held.rollback().await.unwrap();
    assert!(!waited, "the call waited for a held row");
}

/// A 10-second claim lease and a `lapse` timer in seconds, on a clock the test moves.
fn lapsing(fixture: &Fixture, lapse: u64) -> (lorebay_core::LibraryState, Arc<StepClock>) {
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let timers = lorebay_core::TaskTimers::builder()
        .claim_lease(Duration::from_secs(10))
        .lapse(Duration::from_secs(lapse))
        .build();
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers),
        ..Default::default()
    });
    (state, clock)
}

#[expect(
    clippy::unwrap_used,
    reason = "a failed sweep fails the lapse scenario"
)]
async fn sweep_lapsed(state: &lorebay_core::LibraryState) {
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| lorebay_core::change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
}

#[tokio::test]
async fn lapsed_started_task_fails_naming_the_lapse_timer() {
    super::helpers::with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (state, clock) = lapsing(fixture, 172_800);
        let task = new_task(&state, &fixture.agent, "Book the van").await;
        clock.advance(172_811);
        sweep_lapsed(&state).await;
        let failed = read_at(&state, &fixture.person, &task).await;
        assert_eq!(
            failed.state_reason.as_deref(),
            Some("Ended without a result: nothing recorded for 48 h")
        );
    })
    .await;
}

#[tokio::test]
async fn lapsed_planned_task_returns_naming_the_lapse_timer() {
    super::helpers::with_sqlite(async |fixture, _| {
        fixture.space().await;
        let other = fixture.agent_named(&fixture.person, "Other worker").await;
        let (state, clock) = lapsing(fixture, 172_800);
        let parent = new_task(&state, &fixture.agent, "Plan the christening").await;
        let child = plan_for(&state, &fixture.agent, &parent, "Book the van").await;
        claim_for(&state, &other, &child).await;
        clock.advance(172_811);
        sweep_lapsed(&state).await;
        let returned = read_at(&state, &fixture.person, &child).await;
        assert_eq!(
            returned.state_reason.as_deref(),
            Some("Other worker recorded nothing for 48 h")
        );
    })
    .await;
}

#[tokio::test]
async fn call_on_lapsed_task_is_refused_naming_the_lapse_timer() {
    super::helpers::with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (state, clock) = lapsing(fixture, 5_400);
        let task = new_task(&state, &fixture.agent, "Book the van").await;
        clock.advance(5_411);
        let refused = state
            .run_write(async |w| claim_task(w, &fixture.agent, target(&task)).await)
            .await
            .unwrap_err();
        let words = refused.to_string();
        assert!(words.contains("nothing recorded for 90 min"), "{words}");
    })
    .await;
}
