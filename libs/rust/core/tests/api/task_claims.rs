use crate::helpers;
use chrono::DateTime;
use futures_util::future::BoxFuture;
use lorebay_types::Clock;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use lorebay_core::{
    Caller, CancelTaskInput, CreatedTask, NewCheckpoint, NewSpace, PersonDetails, PersonTimeZones,
    RequestAnswer, ReturnTaskInput, SpaceRole, SpaceRoleCapInput, TaskAccessError, TaskCancelCode,
    TaskCancelReason, TaskChanges, TaskEnding, TaskError, TaskFailureInput, TaskFinishInput,
    TaskFlag, TaskFlagKind, TaskReason, TaskResultDraft, TaskResultInput, TaskState, TenantKind,
    add_checkpoint, add_person, add_space_member, answer_request, ask_question, cancel_task,
    change_space_role_cap, change_task, claim_task, create_space_as_owner, delete_task,
    finish_task, plan_task, read_task_results, renew_task_claim, return_task,
};
use sea_orm::sea_query::{Alias, Asterisk, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::add_space_admin;
use super::declined_duplicates::refused_state;
use super::helpers::{
    Fixture, Gates, Pause, SPACE, new_task, next_pid, page, target, wait_for_database_lock_waiters,
    with_postgres, with_sqlite,
};

#[tokio::test]
async fn claim_returned_task_preserves_result_after_sponsor_removal() {
    with_sqlite(async |fixture, _| claim_after_sponsor_removal(fixture).await).await;
    with_postgres(claim_after_sponsor_removal).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "claim outcome and attribution assertions"
)]
async fn claim_after_sponsor_removal(fixture: &Fixture) {
    let (task, sponsor) = returned_by_other_sponsor(fixture).await;
    let state = &fixture.state;
    helpers::remove_space_member_confirmed(state, &fixture.person, SPACE, "sam")
        .await
        .unwrap();
    let claimed = state
        .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    assert_eq!(claimed.task.state, TaskState::Working);
    assert_eq!(claimed.task.attempt, 2);
    assert_eq!(claimed.task.person_id, fixture.person.person_id);
    assert_eq!(
        claimed.task.agent_id.as_deref(),
        Some(fixture.agent.agent().unwrap())
    );
    assert_eq!(
        claimed.task.return_reason.as_deref(),
        Some("Add the source")
    );
    let versions = read_task_results(state, &fixture.person, SPACE, &task.key, page())
        .await
        .unwrap();
    let result = &versions.items[0];
    assert_eq!(result.version, 1);
    assert_eq!(result.person_id, sponsor.person_id);
    assert_eq!(result.person, "Sam");
    assert_eq!(result.agent_id, sponsor.agent().unwrap());
    assert_eq!(result.agent_name, "Research agent");
    let other = fixture.agent_named(&fixture.person, "Second agent").await;
    let held = state
        .run_write(async |write| claim_task(write, &other, target(&task)).await)
        .await
        .unwrap_err();
    assert_eq!(held.code(), "task.held");
}

#[tokio::test]
async fn claim_returned_task_considers_sponsors_current_write_access() {
    with_sqlite(async |fixture, _| claim_after_role_change(fixture).await).await;
    with_postgres(claim_after_role_change).await;
}

#[expect(clippy::unwrap_used, reason = "role-cap and claim outcome assertions")]
async fn claim_after_role_change(fixture: &Fixture) {
    let (task, sponsor) = returned_by_other_sponsor(fixture).await;
    let state = &fixture.state;
    let owner = &fixture.person;
    for cap in [Some(SpaceRole::Viewer), None, Some(SpaceRole::Viewer)] {
        let input = SpaceRoleCapInput::new(cap, "Limit writing during review").unwrap();
        state
            .run_write(async |write| {
                change_space_role_cap(
                    write,
                    &owner.tenant_id,
                    TenantKind::Org,
                    sponsor.person_id(),
                    None,
                    input,
                    true,
                )
                .await
            })
            .await
            .unwrap();
        if cap.is_none() {
            let refused = state
                .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
                .await
                .unwrap_err();
            assert_eq!(refused.code(), "task.other_sponsor");
        }
    }
    let refused = state
        .run_write(async |write| claim_task(write, &sponsor, target(&task)).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "access.role_not_allowed");
    let claimed = state
        .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    assert_eq!(claimed.task.person_id, owner.person_id);
}

#[expect(clippy::unwrap_used, reason = "returned-task scenario fixture")]
async fn returned_by_other_sponsor(fixture: &Fixture) -> (CreatedTask, Caller) {
    fixture.space().await;
    let person_id = add_space_admin(fixture, "sam", "Sam").await;
    let agent = fixture
        .agent_named(
            &Caller {
                person_id,
                ..fixture.person.clone()
            },
            "Research agent",
        )
        .await;
    let state = &fixture.state;
    let task = new_task(state, &agent, "Read the report").await;
    state
        .run_write(async |write| finish_task(write, &agent, target(&task), super::ended()).await)
        .await
        .unwrap();
    let input = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Add the source".to_owned()).unwrap())
        .build();
    state
        .run_write(async |write| return_task(write, &fixture.person, target(&task), input).await)
        .await
        .unwrap();
    (task, agent)
}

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
async fn renewed_claim_survives_lapse_job_and_lapsed_task_refuses_renewal() {
    with_postgres(async |fixture| {
        fixture.space().await;
        renewal_beats_lapse(fixture).await;
    })
    .await;
}

#[tokio::test]
async fn claim_task_renews_holder_and_refuses_takeover() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(claim_records(fixture)).await).await;
    with_postgres(async |fixture| Box::pin(claim_records(fixture)).await).await;
}

#[tokio::test]
async fn claim_task_and_renew_distinguish_sessions_and_record_facts() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(session_claim_records(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(session_claim_records(fixture)).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "one ownership boundary across sponsors, including empty records for own claims"
)]
async fn claim_records(fixture: &super::helpers::Fixture) {
    fixture.space().await;
    let bob_id = add_space_admin(fixture, "bob", "Bob").await;
    let held_at = DateTime::parse_from_rfc3339("2026-12-04T09:02:00Z").unwrap();
    let clock = Arc::new(StepClock::at(SystemTime::from(held_at)));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        person_time_zones: Some(Arc::new(BerlinSponsor(bob_id.parse().unwrap()))),
        ..Gates::default()
    });
    let task = new_task(&state, &fixture.agent, "Holder records").await;
    let mut before = serde_json::to_value(read_at(&state, &fixture.person, &task).await).unwrap();
    clock.advance(1);
    state
        .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    let renewed = serde_json::to_value(read_at(&state, &fixture.person, &task).await).unwrap();
    assert_ne!(before["claim"], renewed["claim"]);
    before["claim"] = renewed["claim"].clone();
    assert_eq!(renewed, before);
    let other = fixture
        .agent_named(
            &Caller {
                person_id: bob_id,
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
        assert!(detail.contains(&task.key) && detail.contains("research since"));
        assert!(detail.contains(if same_sponsor {
            "9:02 AM UTC"
        } else {
            "10:02 AM GMT+1"
        }));
    }
    assert_eq!(
        serde_json::to_value(read_at(&state, &fixture.person, &task).await).unwrap(),
        before
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "assertion failures on recorded claim events fail the scenario"
)]
async fn session_claim_records(fixture: &Fixture) {
    fixture.space().await;
    let records = super::helpers::Records::default();
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(lorebay_core::TaskSettings {
            claim_lease: Duration::from_secs(10),
            ..Default::default()
        }),
        records: Some(records.clone()),
        ..Gates::default()
    });
    let other = add_contributor_agent(fixture, &state, "bob", "Other sponsor").await;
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
        (fixture, &state, &clock),
        (&sess_a, &sess_b, &other),
        &task,
        &records,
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
    assert!(renewed.renewed);
    let renewed_lapses_at = renewed.task.task.claim.as_ref().unwrap().lapses_at;
    assert!(renewed_lapses_at > initial_lapses_at);
    clock.advance(3);
    let other_sess = state
        .run_write(async |write| renew_task_claim(write, sess_b, target(task)).await)
        .await
        .unwrap();
    assert!(!other_sess.renewed);
    assert_eq!(
        other_sess.task.task.claim.as_ref().unwrap().lapses_at,
        renewed_lapses_at
    );
    clock.advance(10);
    let still_lapsed = state
        .run_write(async |write| renew_task_claim(write, sess_b, target(task)).await)
        .await
        .unwrap();
    assert!(still_lapsed.task.task.claim.as_ref().unwrap().lapsed);
    assert_eq!(
        still_lapsed.task.task.claim.as_ref().unwrap().lapses_at,
        renewed_lapses_at
    );
    let lapsed_renewed = state
        .run_write(async |write| renew_task_claim(write, sess_a, target(task)).await)
        .await
        .unwrap();
    assert!(!lapsed_renewed.task.task.claim.as_ref().unwrap().lapsed);
    assert!(lapsed_renewed.task.task.claim.as_ref().unwrap().lapses_at > renewed_lapses_at);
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
    assert!(!planned_read.renewed);
    assert_eq!(planned_read.task.task.state, TaskState::Planned);
    assert!(planned_read.task.task.claim.is_none());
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
#[tokio::test]
async fn claim_lapse_clears_when_draft_result_is_saved() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(lapse_clears_on_draft(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(lapse_clears_on_draft(fixture)).await).await;
}

#[tokio::test]
async fn claim_lapse_fails_task_and_withdraws_open_question() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(lapse_fails_task(fixture)).await).await;
    with_postgres(async |fixture| Box::pin(lapse_fails_task(fixture)).await).await;
}

#[tokio::test]
async fn claim_lapse_retains_draft_result_without_publishing_version() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(lapse_retains_draft(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(lapse_retains_draft(fixture)).await).await;
}

#[tokio::test]
async fn claim_lapse_failure_emits_finished_event_to_sponsor() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(lapse_finished_event(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(lapse_finished_event(fixture)).await).await;
}

#[tokio::test]
async fn claim_lapse_returns_planned_task_to_planned_and_refuses_previous_holder() {
    super::helpers::with_sqlite(async |fixture, _| {
        Box::pin(lapse_returns_planned_task(fixture)).await
    })
    .await;
    with_postgres(async |fixture| Box::pin(lapse_returns_planned_task(fixture)).await).await;
}

#[tokio::test]
async fn finish_planned_task_filters_event_recipients_by_outcome() {
    super::helpers::with_sqlite(async |fixture, _| {
        Box::pin(planned_finish_recipients(fixture)).await
    })
    .await;
    with_postgres(async |fixture| Box::pin(planned_finish_recipients(fixture)).await).await;
}

async fn lapse_state(
    fixture: &Fixture,
    bob_id: Option<Uuid>,
) -> (Arc<StepClock>, lorebay_core::LibraryState) {
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        person_time_zones: bob_id.map(|id| Arc::new(BerlinSponsor(id)) as Arc<dyn PersonTimeZones>),
        task_timers: Some(lorebay_core::TaskSettings {
            claim_lease: Duration::from_secs(10),
            lapse: Duration::from_secs(30),
            quiet: Duration::from_secs(2),
            quiet_early: Duration::from_secs(2),
            ..Default::default()
        }),
        ..Gates::default()
    });
    (clock, state)
}

#[expect(clippy::unwrap_used, reason = "lapse sweep helper")]
async fn run_lapsed_claims(state: &lorebay_core::LibraryState) {
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| lorebay_core::change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
}

#[expect(clippy::unwrap_used, reason = "draft save clears lapsed flag")]
async fn lapse_clears_on_draft(fixture: &Fixture) {
    fixture.space().await;
    let (clock, state) = lapse_state(fixture, None).await;
    let task = new_task(&state, &fixture.agent, "Draft clears lapse").await;
    clock.advance(11);
    run_lapsed_claims(&state).await;
    assert!(
        read_at(&state, &fixture.person, &task)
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
        .run_write(async |w| change_task(w, &fixture.agent, target(&task), draft).await)
        .await
        .unwrap();
    assert!(
        !read_at(&state, &fixture.person, &task)
            .await
            .claim
            .unwrap()
            .lapsed
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "lapse failure refuses late claim and withdraws open questions"
)]
async fn lapse_fails_task(fixture: &Fixture) {
    fixture.space().await;
    let (clock, state) = lapse_state(fixture, None).await;
    let task = new_task(&state, &fixture.agent, "Lapse failure").await;
    let request = state
        .run_write(async |w| {
            let input = serde_json::from_value(serde_json::json!({
                "to":fixture.person.person_id,"task_id":task.task_id,
                "question":"Review the draft?", "wait":false
            }))
            .unwrap();
            lorebay_core::ask_question(w, &fixture.agent, SPACE, input).await
        })
        .await
        .unwrap();
    clock.advance(41);
    let refused = state
        .run_write(async |w| claim_task(w, &fixture.agent, target(&task)).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.failed");
    run_lapsed_claims(&state).await;
    let failed = read_at(&state, &fixture.person, &task).await;
    assert_eq!(failed.state, TaskState::Failed);
    let (withdrawn, _) = lorebay_core::read_person_request_by_id(
        &state,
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
    assert_eq!(
        failed
            .failure
            .as_ref()
            .and_then(|f| f.reason_code.as_deref()),
        Some("work_end.nothing_recorded")
    );
    assert_eq!(
        failed.state_reason.as_deref(),
        Some("Ended without a result: nothing recorded for 30 s")
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "lapse failure retains draft result without publishing a version"
)]
async fn lapse_retains_draft(fixture: &Fixture) {
    fixture.space().await;
    let (clock, state) = lapse_state(fixture, None).await;
    let task = new_task(&state, &fixture.agent, "Lapse draft").await;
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
        .run_write(async |w| change_task(w, &fixture.agent, target(&task), draft).await)
        .await
        .unwrap();
    clock.advance(41);
    run_lapsed_claims(&state).await;
    let failed = read_at(&state, &fixture.person, &task).await;
    assert_eq!(failed.state, TaskState::Failed);
    let failed_result = failed.result.as_ref().unwrap();
    assert_eq!(
        (
            failed_result.headline.as_deref(),
            failed_result.next.as_deref()
        ),
        (None, Some("Partial work"))
    );
    assert_eq!(failed_result.empty_sections.len(), 6);
    assert_eq!(failed.result_version, 0);
    assert!(
        read_task_results(&state, &fixture.person, SPACE, &task.key, page())
            .await
            .unwrap()
            .items
            .is_empty()
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "verifies task.finished event metadata and sponsor recipient on lapse"
)]
async fn lapse_finished_event(fixture: &Fixture) {
    fixture.space().await;
    let (clock, state) = lapse_state(fixture, None).await;
    let task = new_task(&state, &fixture.agent, "Lapse event").await;
    clock.advance(41);
    run_lapsed_claims(&state).await;
    let event = wait_task_event(fixture, "task.finished", &task.key).await;
    assert!(event.actor.is_none());
    let states = event.states.as_ref().unwrap();
    assert_eq!(
        (states.before.as_deref(), states.after.as_deref()),
        (Some("working"), Some("failed"))
    );
    assert_eq!(
        event.metadata["agent"],
        serde_json::json!(fixture.agent.agent.as_ref().unwrap().id)
    );
    assert_eq!(
        event.recipients,
        vec![uuid::Uuid::parse_str(fixture.person.person_id()).unwrap()]
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "verifies planned task return and sponsor-zone refusal on lapse"
)]
async fn lapse_returns_planned_task(fixture: &Fixture) {
    fixture.space().await;
    let bob_id = add_space_admin(fixture, "bob", "Bob").await;
    let (clock, state) = lapse_state(fixture, Some(bob_id.parse().unwrap())).await;
    let other = fixture
        .agent_named(
            &Caller {
                person_id: bob_id,
                ..fixture.person.clone()
            },
            "Other sponsor",
        )
        .await;
    let task = new_task(&state, &fixture.agent, "Parent task").await;
    let planned = plan_for(&state, &fixture.agent, &task, "Retained plan").await;
    claim_for(&state, &other, &planned).await;
    clock.advance(41);
    run_lapsed_claims(&state).await;
    let returned = read_at(&state, &fixture.person, &planned).await;
    assert_eq!(returned.state, TaskState::Planned);
    assert!(returned.holder.is_none() && returned.person == "alice");
    assert_eq!(
        returned.state_reason.as_deref(),
        Some("Bob's Other sponsor recorded nothing for 30 s")
    );
    let changes = TaskChanges::builder()
        .title(Some("Old write".to_owned().try_into().unwrap()))
        .state(None)
        .result(None)
        .build();
    let refused = state
        .run_write(async |w| change_task(w, &other, target(&planned), changes).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.claim_lapsed");
    assert!(refused.to_string().contains("GMT+1"), "{refused}");
    claim_for(&state, &fixture.agent, &planned).await;
}

async fn planned_finish_recipients(fixture: &Fixture) {
    fixture.space().await;
    let other = add_contributor_agent(fixture, &fixture.state, "bob", "Other sponsor").await;
    let parent = new_task(&fixture.state, &fixture.agent, "Parent task").await;
    let planned = plan_for(&fixture.state, &fixture.agent, &parent, "Done plan").await;
    let planned_failed = plan_for(&fixture.state, &fixture.agent, &parent, "Failed plan").await;
    claim_for(&fixture.state, &fixture.agent, &planned).await;
    assert_planned_finish_recipients(
        (fixture, &fixture.state),
        (&planned, &planned_failed, &other),
    )
    .await;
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
    let timers = lorebay_core::TaskSettings::builder()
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

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions verify planned finish recipient filtering"
)]
async fn assert_planned_finish_recipients(
    (fixture, state): (&Fixture, &lorebay_core::LibraryState),
    (planned, planned_failed, other): (&CreatedTask, &CreatedTask, &Caller),
) {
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

#[tokio::test]
async fn quiet_flag_persists_across_lease_renewal_and_clears_on_claim() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(quiet_and_claim(fixture)).await).await;
    with_postgres(async |fixture| Box::pin(quiet_and_claim(fixture)).await).await;
}

#[tokio::test]
async fn quiet_flag_uses_task_checkpoint_cadence_and_lists_under_failed_or_quiet() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(quiet_cadence_list(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(quiet_cadence_list(fixture)).await).await;
}

#[tokio::test]
async fn planned_task_shows_not_started_flag_after_day() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(planned_not_started(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(planned_not_started(fixture)).await).await;
}

#[tokio::test]
async fn waiting_task_requires_recorded_call_and_shows_agent_silent_after_one_day() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(waiting_silent_appears(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(waiting_silent_appears(fixture)).await).await;
}

#[tokio::test]
async fn waiting_agent_silent_updates_days_and_hides_from_lists() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(waiting_silent_lists(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(waiting_silent_lists(fixture)).await).await;
}

#[tokio::test]
async fn record_agent_call_and_answer_clear_agent_silent_flag() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(waiting_silent_clears(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(waiting_silent_clears(fixture)).await).await;
}

#[tokio::test]
async fn cancel_task_succeeds_for_agent_silent_waiting_task_and_clears_flags() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(waiting_silent_cancel(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(waiting_silent_cancel(fixture)).await).await;
}

fn quiet_state(
    fixture: &Fixture,
    clock: &Arc<StepClock>,
    timers: (u64, u64, u64),
    records: Option<super::helpers::Records>,
) -> lorebay_core::LibraryState {
    fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(lorebay_core::TaskSettings {
            claim_lease: Duration::from_secs(timers.0),
            quiet: Duration::from_secs(timers.1),
            quiet_early: Duration::from_secs(timers.2),
            ..Default::default()
        }),
        records,
        ..Gates::default()
    })
}

#[expect(clippy::unwrap_used, reason = "timed checkpoint sweep helper")]
async fn add_timed_checkpoints(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    clock: &StepClock,
    intervals: &[u64],
) {
    for seconds in intervals {
        clock.advance(*seconds);
        let cp = NewCheckpoint {
            spend: None,
            headline: "Progress".to_owned().try_into().unwrap(),
            body: None,
            steps: None,
            result: None,
        };
        state
            .run_write(async |w| add_checkpoint(w, caller, target(task), cp).await)
            .await
            .unwrap();
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "quiet lease, claim-clear and recorded flags assertions"
)]
async fn quiet_and_claim(fixture: &Fixture) {
    fixture.space().await;
    let records = super::helpers::Records::default();
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = quiet_state(fixture, &clock, (10, 2, 2), Some(records.clone()));
    let task = new_task(&state, &fixture.agent, "Quiet work").await;
    clock.advance(5);
    quiet_steps(&state).await;
    assert!(
        read_at(&state, &fixture.person, &task)
            .await
            .flags
            .iter()
            .any(|flag| flag.kind == TaskFlagKind::Quiet)
    );
    let before = read_at(&state, &fixture.person, &task)
        .await
        .claim
        .unwrap()
        .lapses_at;
    clock.advance(2);
    let renewed = state
        .run_write(async |w| renew_task_claim(w, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    assert!(renewed.task.task.claim.unwrap().lapses_at > before);
    assert!(
        read_at(&state, &fixture.person, &task)
            .await
            .flags
            .iter()
            .any(|flag| flag.kind == TaskFlagKind::Quiet)
    );
    claim_for(&state, &fixture.agent, &task).await;
    assert!(
        read_at(&state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
    let committed = records.lock().unwrap();
    let facts = committed.iter().flatten().collect::<Vec<_>>();
    assert!(
        facts
            .iter()
            .filter(|f| f.event_kind == Some(lorebay_core::TASK_FLAGS_CHANGED))
            .all(|f| !serde_json::json!(&f.metadata).to_string().contains("words"))
    );
    assert!(facts.iter().any(|f| {
        f.event_kind == Some(lorebay_core::TASK_FLAGS_CHANGED)
            && f.operation == lorebay_core::WriteOperation::ClaimTask
            && !f.metadata["before"]["flags"].as_array().unwrap().is_empty()
            && f.metadata["after"]["flags"] == serde_json::json!([])
    }));
}

#[expect(
    clippy::unwrap_used,
    reason = "cadence quiet and task-group assertions"
)]
async fn quiet_cadence_list(fixture: &Fixture) {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = quiet_state(fixture, &clock, (60, 2, 2), None);
    let task = new_task(&state, &fixture.agent, "Cadence quiet").await;
    let (foreign_caller, foreign_task) = seed_foreign_task(fixture, &state).await;
    add_timed_checkpoints(&state, &foreign_caller, &foreign_task, &clock, &[1; 7]).await;
    add_timed_checkpoints(
        &state,
        &fixture.agent,
        &task,
        &clock,
        &[0, 1, 1, 1, 9, 9, 9],
    )
    .await;
    clock.advance(5);
    quiet_steps(&state).await;
    assert!(
        read_at(&state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
    clock.advance(6);
    quiet_steps(&state).await;
    let quiet = read_at(&state, &fixture.person, &task).await;
    assert_eq!(quiet.state, TaskState::Working);
    assert!(quiet.flags.iter().any(|f| f.kind == TaskFlagKind::Quiet));
    let groups = lorebay_core::list_task_groups(
        &state,
        &fixture.person,
        SPACE,
        page(),
        all_task_groups_query(),
    )
    .await
    .unwrap();
    assert!(groups.items.iter().any(|row| {
        row.task_id.expose() == task.task_id.expose()
            && row.group == Some(lorebay_core::TaskGroup::FailedOrQuiet)
    }));
    claim_for(&state, &fixture.agent, &task).await;
    assert!(
        read_at(&state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
}

fn caller_foreign(agent: &Caller) -> Caller {
    Caller {
        tenant_id: super::helpers::SECOND_TENANT_ID.into(),
        ..agent.clone()
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "foreign tenant setup for cadence isolation"
)]
async fn seed_foreign_task(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
) -> (Caller, CreatedTask) {
    let foreign = Caller {
        person_id: uuid::Uuid::now_v7().to_string(),
        ..caller_foreign(&fixture.agent)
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
    create_space_as_owner(state, &person, NewSpace::new("Team".into(), None).unwrap())
        .await
        .unwrap();
    fixture.join_agent(&foreign, SPACE).await;
    let task = new_task(state, &foreign, "Other history").await;
    (foreign, task)
}

fn all_task_groups_query() -> lorebay_core::TaskGroupQuery {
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
        .build()
}

#[expect(clippy::unwrap_used, reason = "planned not_started flag assertions")]
async fn planned_not_started(fixture: &Fixture) {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        ..Default::default()
    });
    let parent = new_task(&state, &fixture.agent, "Parent").await;
    let planned = plan_for(&state, &fixture.agent, &parent, "Not started").await;
    clock.advance(86_401);
    let read =
        lorebay_core::read_task_by_id(&state, &fixture.person, planned.task_id.expose(), None)
            .await
            .unwrap();
    assert!(read.task.claim.is_none());
    assert!(
        read.task
            .flags
            .iter()
            .any(|flag| flag.kind == TaskFlagKind::NotStarted)
    );
}

#[expect(clippy::unwrap_used, reason = "waiting silent fixture setup")]
async fn setup_waiting_silent(
    fixture: &Fixture,
) -> (
    Arc<StepClock>,
    lorebay_core::LibraryState,
    Caller,
    CreatedTask,
    String,
) {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        ..Default::default()
    });
    let silent_agent = fixture.agent_named(&fixture.agent, "Silent worker").await;
    let task = new_task(&state, &silent_agent, "Waiting silence").await;
    let question = state
        .run_write(async |w| {
            let input = serde_json::from_value(serde_json::json!({
                "to": fixture.person.person_id,
                "task_id": task.task_id,
                "question": "Need confirmation?",
                "wait": true
            }))
            .unwrap();
            ask_question(w, &silent_agent, SPACE, input).await
        })
        .await
        .unwrap();
    (
        clock,
        state,
        silent_agent,
        task,
        question.request.details.id,
    )
}

#[expect(
    clippy::unwrap_used,
    reason = "waiting agent_silent threshold assertions"
)]
async fn waiting_silent_appears(fixture: &Fixture) {
    let (clock, state, silent_agent, task, _) = setup_waiting_silent(fixture).await;
    let cancel_input = CancelTaskInput {
        reason: TaskCancelReason::Person("Stopped".to_owned().try_into().unwrap()),
        side_effects: None,
        confirm: true,
    };
    clock.advance(86_400);
    let no_call = read_at(&state, &fixture.person, &task).await;
    assert_eq!(no_call.state, TaskState::Waiting);
    assert!(no_call.flags.is_empty());
    let refused = state
        .run_write(async |w| {
            cancel_task(w, &fixture.person, target(&task), cancel_input.clone()).await
        })
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.not_abandoned");

    lorebay_core::record_agent_call(&state, &silent_agent)
        .await
        .unwrap();
    clock.advance(30);
    lorebay_core::record_agent_call(&state, &silent_agent)
        .await
        .unwrap();
    clock.advance(86_369);
    assert!(
        read_at(&state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
    let refused = state
        .run_write(async |w| cancel_task(w, &fixture.person, target(&task), cancel_input).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.not_abandoned");

    clock.advance(1);
    let expected = vec![TaskFlag {
        kind: TaskFlagKind::AgentSilent,
        words: "agent silent for 1 d".into(),
    }];
    assert_eq!(
        read_at(&state, &fixture.person, &task).await.flags,
        expected
    );
    let by_id = lorebay_core::read_task_by_id(&state, &fixture.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert_eq!(by_id.task.flags, expected);
}

#[expect(
    clippy::unwrap_used,
    reason = "waiting agent_silent list and 2d assertions"
)]
async fn waiting_silent_lists(fixture: &Fixture) {
    let (clock, state, silent_agent, task, _) = setup_waiting_silent(fixture).await;
    lorebay_core::record_agent_call(&state, &silent_agent)
        .await
        .unwrap();
    clock.advance(86_400);
    let space_list = lorebay_core::list_task_groups(
        &state,
        &fixture.person,
        SPACE,
        page(),
        all_task_groups_query(),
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
    let ns_list = lorebay_core::list_namespace_tasks(&state, &fixture.person, page())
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
    assert_eq!(
        read_at(&state, &fixture.person, &task).await.flags,
        vec![TaskFlag {
            kind: TaskFlagKind::AgentSilent,
            words: "agent silent for 2 d".into(),
        }]
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "waiting agent_silent clear and resume assertions"
)]
async fn waiting_silent_clears(fixture: &Fixture) {
    let (clock, state, silent_agent, task, q_id) = setup_waiting_silent(fixture).await;
    let cancel_input = CancelTaskInput {
        reason: TaskCancelReason::Person("Stopped".to_owned().try_into().unwrap()),
        side_effects: None,
        confirm: true,
    };
    let expected_1d = vec![TaskFlag {
        kind: TaskFlagKind::AgentSilent,
        words: "agent silent for 1 d".into(),
    }];
    lorebay_core::record_agent_call(&state, &silent_agent)
        .await
        .unwrap();
    clock.advance(86_400);
    assert_eq!(
        read_at(&state, &fixture.person, &task).await.flags,
        expected_1d
    );
    lorebay_core::record_agent_call(&state, &silent_agent)
        .await
        .unwrap();
    assert!(
        read_at(&state, &fixture.person, &task)
            .await
            .flags
            .is_empty()
    );
    let refused = state
        .run_write(async |w| cancel_task(w, &fixture.person, target(&task), cancel_input).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.not_abandoned");
    clock.advance(86_400);
    assert_eq!(
        read_at(&state, &fixture.person, &task).await.flags,
        expected_1d
    );
    let answer = RequestAnswer {
        text: Some("Proceed".into()),
        hold: None,
        ..RequestAnswer::default()
    };
    state
        .run_write(async |w| answer_request(w, &fixture.person, SPACE, &q_id, answer).await)
        .await
        .unwrap();
    let resumed = read_at(&state, &fixture.person, &task).await;
    assert_eq!(resumed.state, TaskState::Working);
    assert!(resumed.flags.is_empty());
}

#[expect(clippy::unwrap_used, reason = "waiting agent_silent cancel assertions")]
async fn waiting_silent_cancel(fixture: &Fixture) {
    let (clock, state, silent_agent, task, _) = setup_waiting_silent(fixture).await;
    let cancel_input = CancelTaskInput {
        reason: TaskCancelReason::Person("Stopped".to_owned().try_into().unwrap()),
        side_effects: None,
        confirm: true,
    };
    lorebay_core::record_agent_call(&state, &silent_agent)
        .await
        .unwrap();
    clock.advance(86_400);
    assert_eq!(
        read_at(&state, &fixture.person, &task).await.flags,
        vec![TaskFlag {
            kind: TaskFlagKind::AgentSilent,
            words: "agent silent for 1 d".into(),
        }]
    );
    let canceled = state
        .run_write(async |w| cancel_task(w, &fixture.person, target(&task), cancel_input).await)
        .await
        .unwrap();
    assert_eq!(canceled.read.task.state, TaskState::Canceled);
    assert!(canceled.read.task.flags.is_empty());
    let read_canceled = read_at(&state, &fixture.person, &task).await;
    assert_eq!(read_canceled.state, TaskState::Canceled);
    assert!(read_canceled.flags.is_empty());
}

#[tokio::test]
async fn cancel_quiet_task_requires_confirmation_and_respects_cadence_shift() {
    super::helpers::with_sqlite(async |fixture, _| Box::pin(quiet_cadence_confirm(fixture)).await)
        .await;
    with_postgres(async |fixture| Box::pin(quiet_cadence_confirm(fixture)).await).await;
}

#[tokio::test]
async fn cancel_abandoned_task_routes_event_only_when_other_admin_cancels() {
    super::helpers::with_sqlite(async |fixture, _| {
        Box::pin(cancel_routes_admin_only(fixture)).await
    })
    .await;
    with_postgres(async |fixture| Box::pin(cancel_routes_admin_only(fixture)).await).await;
}

#[tokio::test]
async fn cancel_task_as_duplicate_validates_target_and_clears_on_delete() {
    super::helpers::with_sqlite(async |fixture, _| {
        fixture.space().await;
        Box::pin(assert_duplicate_cancel(fixture, &fixture.state)).await;
    })
    .await;
    with_postgres(async |fixture| {
        fixture.space().await;
        Box::pin(assert_duplicate_cancel(fixture, &fixture.state)).await;
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "quiet cancel confirmation and cadence-shift assertions"
)]
async fn quiet_cadence_confirm(fixture: &Fixture) {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = quiet_state(fixture, &clock, (3600, 60, 30), None);
    let task = new_task(&state, &fixture.agent, "Quiet confirmation").await;
    assert!(task.claim.is_some());
    clock.advance(70);
    quiet_steps(&state).await;
    let preview_input = CancelTaskInput {
        reason: TaskCancelReason::Person("Stopped".to_owned().try_into().unwrap()),
        side_effects: None,
        confirm: false,
    };
    let preview = state
        .run_write(async |w| cancel_task(w, &fixture.person, target(&task), preview_input).await)
        .await
        .unwrap_err();
    assert_eq!(preview.code(), "validation.failed");
    let history_clock = Arc::new(StepClock::at(clock.now() - Duration::from_secs(1800)));
    let history = fixture.state_with(Gates {
        clock: Some(history_clock.clone()),
        ..Default::default()
    });
    let cadence = new_task(&history, &fixture.agent, "Cadence history").await;
    add_timed_checkpoints(
        &history,
        &fixture.agent,
        &cadence,
        &history_clock,
        &[120; 7],
    )
    .await;
    let confirm_input = CancelTaskInput {
        reason: TaskCancelReason::Person("Stopped".to_owned().try_into().unwrap()),
        side_effects: None,
        confirm: true,
    };
    let refused = state
        .run_write(async |w| cancel_task(w, &fixture.person, target(&task), confirm_input).await)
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
}

#[expect(
    clippy::unwrap_used,
    reason = "abandoned cancel event routing assertions"
)]
async fn cancel_routes_admin_only(fixture: &Fixture) {
    fixture.space().await;
    let admin_id = add_space_admin(fixture, "bob", "Bob").await;
    let admin = Caller {
        person_id: admin_id,
        agent: None,
        ..fixture.person.clone()
    };
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = quiet_state(fixture, &clock, (3600, 60, 30), None);
    let task = new_task(&state, &fixture.agent, "Admin canceled").await;
    let self_abandoned = new_task(&state, &fixture.agent, "Self canceled").await;
    clock.advance(3601);
    let self_input = CancelTaskInput {
        reason: TaskCancelReason::Person("Sponsor stopped".to_owned().try_into().unwrap()),
        side_effects: None,
        confirm: true,
    };
    state
        .run_write(async |w| {
            cancel_task(w, &fixture.person, target(&self_abandoned), self_input).await
        })
        .await
        .unwrap();
    let self_event = wait_task_event(fixture, "task.canceled", &self_abandoned.key).await;
    assert!(self_event.recipients.is_empty());
    let admin_input = CancelTaskInput {
        reason: TaskCancelReason::Person("Stopped by admin".to_owned().try_into().unwrap()),
        side_effects: None,
        confirm: true,
    };
    state
        .run_write(async |w| cancel_task(w, &admin, target(&task), admin_input).await)
        .await
        .unwrap();
    let event = wait_task_event(fixture, "task.canceled", &task.key).await;
    let states = event.states.as_ref().unwrap();
    assert_eq!(
        (states.before.as_deref(), states.after.as_deref()),
        (Some("working"), Some("canceled"))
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
    let timers = lorebay_core::TaskSettings {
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
    timers: lorebay_core::TaskSettings,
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
async fn canceled_task_refusal_uses_the_agents_sponsor_zone() {
    with_postgres(assert_canceled_time).await;
    with_sqlite(async |fixture, _| assert_canceled_time(fixture).await).await;
}

pub(super) struct BerlinSponsor(pub(super) Uuid);

impl PersonTimeZones for BerlinSponsor {
    fn time_zones<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: Uuid,
        people: &'a [Uuid],
    ) -> BoxFuture<'a, anyhow::Result<HashMap<Uuid, String>>> {
        Box::pin(async {
            Ok(people
                .contains(&self.0)
                .then(|| (self.0, "Europe/Berlin".into()))
                .into_iter()
                .collect())
        })
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "a failed write fails the refusal scenario"
)]
async fn assert_canceled_time(fixture: &Fixture) {
    fixture.space().await;
    let bob = Caller {
        person_id: add_space_admin(fixture, "bob", "Bob").await,
        agent: None,
        ..fixture.person.clone()
    };
    let other = fixture.agent_named(&bob, "Bob worker").await;
    let canceled_at = DateTime::parse_from_rfc3339("2026-12-04T23:30:00Z").unwrap();
    let state = fixture.state_with(Gates {
        clock: Some(Arc::new(StepClock::at(SystemTime::from(canceled_at)))),
        person_time_zones: Some(Arc::new(BerlinSponsor(bob.person_id.parse().unwrap()))),
        ..Gates::default()
    });
    let task = new_task(&state, &fixture.agent, "Canceled work").await;
    let input = CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::NotNeeded,
            words: TaskReason::try_from("Stopped".to_owned()).unwrap(),
            of: None,
        })
        .build();
    state
        .run_write(async |w| cancel_task(w, &fixture.agent, target(&task), input).await)
        .await
        .unwrap();
    let hidden = refused_state(fixture, task.task_id.expose().to_owned());
    for (state, agent, code, time) in [
        (&hidden, &other, "access.role_not_allowed", None),
        (
            &state,
            &other,
            "task.canceled",
            Some("Dec 5, 12:30 AM GMT+1"),
        ),
        (
            &state,
            &fixture.agent,
            "task.canceled",
            Some("Dec 4, 11:30 PM UTC"),
        ),
    ] {
        let content = NewCheckpoint {
            spend: None,
            headline: "Late".to_owned().try_into().unwrap(),
            body: None,
            steps: None,
            result: None,
        };
        let error = state
            .run_write(async |w| add_checkpoint(w, agent, target(&task), content).await)
            .await
            .unwrap_err();
        assert_eq!(error.code(), code);
        if let Some(expected) = time {
            let words = error.message().english();
            assert!(words.contains(expected), "{words}");
        }
    }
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

#[tokio::test]
async fn erase_task_brief_after_takeover_notifies_planner() {
    with_sqlite(async |fixture, _| verify_brief_writer_after_takeover(fixture).await).await;
    with_postgres(verify_brief_writer_after_takeover).await;
}

#[expect(clippy::unwrap_used, reason = "takeover and erasure assertions")]
async fn verify_brief_writer_after_takeover(fixture: &Fixture) {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let timers = lorebay_core::TaskSettings::builder()
        .claim_lease(Duration::from_secs(10))
        .lapse(Duration::from_secs(86_400))
        .build();
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers),
        personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
        ..Gates::default()
    });
    let parent = new_task(&state, &fixture.agent, "Parent task").await;
    let child_input = lorebay_core::NewTask::builder()
        .title(super::helpers::title("Planned child"))
        .brief(Some("Private brief".to_owned()))
        .build();
    let planned = state
        .run_write(async |w| {
            plan_task(
                w,
                &fixture.agent,
                SPACE,
                parent.task_id.expose(),
                child_input,
            )
            .await
        })
        .await
        .unwrap();
    state
        .run_write(async |w| claim_task(w, &fixture.agent, target(&planned)).await)
        .await
        .unwrap();
    let bob_agent = add_contributor_agent(fixture, &state, "bob", "Takeover agent").await;
    clock.advance(15);
    state
        .run_write(async |w| lorebay_core::take_over_task(w, &bob_agent, target(&planned)).await)
        .await
        .unwrap();
    let record = lorebay_core::resolve_operator_record(&fixture.database, planned.task_id.expose())
        .await
        .unwrap();
    let now = (Uuid::now_v7(), lorebay_types::now_millis().unwrap());
    let erased = state
        .run_write(async |w| lorebay_core::erase_record_field(w, &record, "brief", now).await)
        .await
        .unwrap();
    assert_eq!(erased.writer_agent, fixture.agent.agent_id());
}

#[expect(clippy::unwrap_used, reason = "contributor and agent setup")]
async fn add_contributor_agent(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
    name: &str,
    agent_name: &str,
) -> Caller {
    let person_id = Uuid::now_v7().to_string();
    state
        .run_write(async |w| {
            add_person(
                w,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &person_id,
                PersonDetails::new(name.into(), name.into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(state, &fixture.person, SPACE, name, SpaceRole::Contributor)
        .await
        .unwrap();
    fixture
        .agent_named(
            &Caller {
                person_id,
                ..fixture.person.clone()
            },
            agent_name,
        )
        .await
}

#[tokio::test]
async fn erase_task_title_after_takeover_notifies_original_writer() {
    with_sqlite(async |fixture, _| verify_title_writer_after_takeover(fixture).await).await;
    with_postgres(verify_title_writer_after_takeover).await;
}

#[tokio::test]
async fn erase_task_title_after_edit_notifies_last_title_writer() {
    with_sqlite(async |fixture, _| verify_title_writer_after_edit(fixture).await).await;
    with_postgres(verify_title_writer_after_edit).await;
}

#[expect(clippy::unwrap_used, reason = "takeover and title erasure assertions")]
async fn verify_title_writer_after_takeover(fixture: &Fixture) {
    let (clock, state) = takeover_erasure_state(fixture).await;
    let author_agent = add_contributor_agent(fixture, &state, "bob", "Author agent").await;
    let takeover_agent = add_contributor_agent(fixture, &state, "carol", "Takeover agent").await;
    let task = new_task(&state, &author_agent, "Original title").await;
    clock.advance(15);
    state
        .run_write(async |w| lorebay_core::take_over_task(w, &takeover_agent, target(&task)).await)
        .await
        .unwrap();
    let unchanged = TaskChanges::builder()
        .title(super::helpers::title("Original title"))
        .build();
    state
        .run_write(async |w| change_task(w, &takeover_agent, target(&task), unchanged).await)
        .await
        .unwrap();
    let record = lorebay_core::resolve_operator_record(&fixture.database, task.task_id.expose())
        .await
        .unwrap();
    let now = (Uuid::now_v7(), lorebay_types::now_millis().unwrap());
    let erased = state
        .run_write(async |w| lorebay_core::erase_record_field(w, &record, "title", now).await)
        .await
        .unwrap();
    assert_eq!(erased.writer_agent, author_agent.agent_id());
}

#[expect(
    clippy::unwrap_used,
    reason = "title edit and takeover erasure assertions"
)]
async fn verify_title_writer_after_edit(fixture: &Fixture) {
    let (clock, state) = takeover_erasure_state(fixture).await;
    let author_agent = add_contributor_agent(fixture, &state, "bob", "Author agent").await;
    let editor_agent = add_contributor_agent(fixture, &state, "carol", "Editor agent").await;
    let task = new_task(&state, &author_agent, "Original title").await;
    clock.advance(15);
    state
        .run_write(async |w| lorebay_core::take_over_task(w, &editor_agent, target(&task)).await)
        .await
        .unwrap();
    let edited = TaskChanges::builder()
        .title(super::helpers::title("Edited title"))
        .build();
    state
        .run_write(async |w| change_task(w, &editor_agent, target(&task), edited).await)
        .await
        .unwrap();
    clock.advance(15);
    state
        .run_write(async |w| lorebay_core::take_over_task(w, &author_agent, target(&task)).await)
        .await
        .unwrap();
    let record = lorebay_core::resolve_operator_record(&fixture.database, task.task_id.expose())
        .await
        .unwrap();
    let now = (Uuid::now_v7(), lorebay_types::now_millis().unwrap());
    let erased = state
        .run_write(async |w| lorebay_core::erase_record_field(w, &record, "title", now).await)
        .await
        .unwrap();
    assert_eq!(erased.writer_agent, editor_agent.agent_id());
}

async fn takeover_erasure_state(fixture: &Fixture) -> (Arc<StepClock>, lorebay_core::LibraryState) {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let timers = lorebay_core::TaskSettings::builder()
        .claim_lease(Duration::from_secs(10))
        .lapse(Duration::from_secs(86_400))
        .build();
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers),
        personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
        ..Gates::default()
    });
    (clock, state)
}
