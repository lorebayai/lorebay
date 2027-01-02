use super::super::helpers::new_task;
use anyhow::Context;
use lorebay_core::{IdenticalQuestionAsk, identical_questions_in};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration as StdDuration, SystemTime};

use chrono::{DateTime, Duration, Timelike, Utc};
use lorebay_core::{
    ActorChannel, AllowAll, ApproveRequestOutcome, AskApproval, AskQuestion, AskedRequest, Caller,
    CallerPolicy, CancelTaskInput, CreatedTask, DecidedRequest, Event, FileAt, FileDetailBody,
    FileVersion, LibraryState, PageOptions, PersonRequest, PersonRequestError,
    PersonRequestFilters, PersonRequestStatus, PersonRequestTarget, Position, RequestAnswer,
    RequestApproval, RequestDecline, RequestNotificationFacts, RequestNotificationRead,
    RequestWords, SettleHeldDecisionsJob, SpaceRole, TargetKind, TaskCancelCode, TaskCancelReason,
    TaskChanges, TaskEnding, TaskFailureInput, TaskFinishInput, TaskResultDraft, TaskResultInput,
    WaitingRequestFilters, answer_request, approve_request, ask_approval, ask_question,
    cancel_task, change_task, decline_request, delete_task, finish_task,
    list_agent_waiting_requests, list_person_requests, list_waiting_requests, plan_task,
    read_agent_waiting, read_events, read_person_request, read_space_file_detail,
    record_pickup_if_needed, record_request_pickup, remove_agent, withdraw_person_request,
};
use lorebay_http::PageSizes;
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_types::Parts;
use sea_orm::{
    ConnectionTrait,
    sea_query::{Alias, Expr, ExprTrait, Query},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::declined_duplicates::RefuseReadTarget;
use super::super::helpers::{
    Fixture, Gates, SPACE, browser, change_space_member_role, notification_reads, page, target,
    title, wait_for_events, with_local_blob_stores, with_postgres, with_sqlite,
};
use super::writes::{member, person, proposal};
use crate::agent_file_stores::uploaded_as;
use crate::isolation::other_tenant;
use crate::request_reads::RequestReadExt;
use crate::space_hold::hold_for_review;
use crate::task_claims::StepClock;

#[tokio::test]
async fn request_notification_names_task_only_to_its_readers() {
    with_postgres(async |fixture| check_notification_task_name(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| check_notification_task_name(fixture).await.unwrap()).await;
}

async fn check_notification_task_name(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let task = fixture.task("Choose a route").await;
    let words = "Which route should we take?";
    let asked = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question": words, "task_id": task.task_id}),
    )
    .await?;
    let request_id = asked.request.details.id.parse()?;
    let policy = RefuseReadTarget {
        operation: "get_task",
        target: task.task_id.expose().clone(),
        agent_only: false,
    };
    let hidden = notification_facts(fixture, (&policy, &bob), request_id).await?;
    assert_eq!(hidden.target_key.as_deref(), Some(task.key.as_str()));
    assert_eq!(hidden.target_title, None);
    assert_eq!(hidden.words, words);

    let owner = &fixture.person;
    change_space_member_role(&fixture.state, owner, SPACE, "bob", SpaceRole::Viewer).await?;
    let named = notification_facts(fixture, (&AllowAll, owner), request_id).await?;
    assert_eq!(named.target_key, hidden.target_key);
    assert_eq!(
        named.target_title.as_deref(),
        Some(task.task_title.as_str())
    );
    assert_eq!(named.words, words);

    fixture
        .state
        .run_write(async |write| delete_task(write, owner, target(&task)).await)
        .await?;
    let gone = notification_facts(fixture, (&AllowAll, owner), request_id).await?;
    assert_eq!((gone.target_key, gone.target_title), (None, None));
    assert_eq!(gone.missing_target, Some(TargetKind::Task));
    assert_eq!(gone.words, words);
    let waiting = list_waiting_requests(
        &fixture.state,
        owner,
        page(),
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    assert!(waiting.items.iter().any(|item| {
        item.id == asked.request.details.id && item.source_task_deleted && item.target.is_none()
    }));
    Ok(())
}

async fn notification_facts(
    fixture: &Fixture,
    reader: (&dyn CallerPolicy, &Caller),
    request_id: Uuid,
) -> anyhow::Result<Box<RequestNotificationFacts>> {
    let mut reads = notification_reads(fixture, reader, &[request_id]).await?;
    match reads.remove(&request_id) {
        Some(RequestNotificationRead::Open(facts)) => Ok(facts),
        _ => anyhow::bail!("expected an open request"),
    }
}

#[tokio::test]
async fn ask_question_preserves_words_and_holds_task() {
    with_postgres(async |fixture| asking(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| asking(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn ask_approval_and_knowledge_proposal_coexist_on_waiting_task() {
    with_postgres(async |fixture| asking_approval_and_proposal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| asking_approval_and_proposal(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn ask_question_and_approval_do_not_hold_when_wait_false_or_caller_not_holder() {
    with_postgres(async |fixture| nonholding_callers(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| nonholding_callers(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn ask_question_and_approval_do_not_hold_when_task_is_done_or_planned() {
    with_postgres(async |fixture| nonholding_task_states(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| nonholding_task_states(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn ask_question_and_approval_refuse_invalid_recipients_and_inputs() {
    with_postgres(async |fixture| asking_refusals(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| asking_refusals(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn answer_and_approve_last_blocker_resumes_task_and_routes_event() {
    with_postgres(async |fixture| answer_and_resume(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| answer_and_resume(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn answer_request_replays_identical_answer_and_refuses_conflict() {
    with_postgres(async |fixture| answer_replay_and_conflict(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| answer_replay_and_conflict(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn record_request_pickup_records_asker_once_without_event() {
    with_postgres(async |fixture| pickup_records_once(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| pickup_records_once(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn answer_request_refuses_wrong_caller_and_invalid_text() {
    with_postgres(async |fixture| decision_refusals(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| decision_refusals(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn approve_request_resumes_waiting_task_and_routes_event() {
    with_postgres(async |fixture| approve_resumes_task(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| approve_resumes_task(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn decline_request_resumes_waiting_task_with_reason_or_default() {
    with_postgres(async |fixture| decline_resumes_task(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| decline_resumes_task(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn change_task_result_stales_open_requests_and_keeps_knowledge_open() {
    with_postgres(async |fixture| stale_requests_on_result_change(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| stale_requests_on_result_change(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn answer_request_refuses_stale_version_and_allows_withdrawing_stale() {
    with_postgres(async |fixture| stale_version_and_withdraw(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| stale_version_and_withdraw(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn record_pickup_if_needed_works_when_sponsor_demoted_to_viewer() {
    with_postgres(async |fixture| viewer_pickup(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| viewer_pickup(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn hold_pick_requires_browser_hides_from_agent_and_refuses_duplicate_hold() {
    with_postgres(async |fixture| hold_pick_visibility(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| hold_pick_visibility(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn hold_pick_undo_refuses_under_space_hold_and_succeeds_after_lift() {
    with_postgres(async |fixture| hold_pick_undo(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| hold_pick_undo(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn hold_pick_beaten_by_cli_resumes_task_with_channel_attribution() {
    with_postgres(async |fixture| hold_pick_beaten(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| hold_pick_beaten(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn withdraw_held_question_takes_back_hold_and_skips_settlement_event() {
    with_postgres(async |fixture| withdraw_held_pick(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| withdraw_held_pick(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn expired_held_pick_settles_on_read_and_settlement_job() {
    with_postgres(async |fixture| expired_hold(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| expired_hold(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn task_waits_for_last_blocker_and_refuses_manual_working() {
    with_postgres(async |fixture| task_waits_last_blocker(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| task_waits_last_blocker(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn renew_task_claim_succeeds_without_events_while_task_waits() {
    with_postgres(async |fixture| renew_while_waiting(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| renew_while_waiting(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn task_resumes_on_application_clock_when_last_hold_expires() {
    with_postgres(async |fixture| task_resumes_clock_order(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| task_resumes_clock_order(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn space_hold_lift_extends_claim_lapses_at() {
    with_postgres(async |fixture| space_hold_lift_claim(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| space_hold_lift_claim(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn renew_task_claim_clears_lapsed_flag_without_claimed_event() {
    with_postgres(async |fixture| lapse_flag_and_renewal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| lapse_flag_and_renewal(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn finish_task_done_withdraws_approval_and_keeps_open_questions() {
    with_postgres(async |fixture| ending_task_done(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| ending_task_done(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn finish_task_failed_withdraws_open_questions_and_approvals() {
    with_postgres(async |fixture| ending_task_failed(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| ending_task_failed(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn cancel_task_withdraws_open_questions_and_approvals() {
    with_postgres(async |fixture| ending_task_canceled(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| ending_task_canceled(fixture).await.unwrap()).await;
}

async fn ending_task_setup(
    fixture: &Fixture,
    knowledge_name: &str,
) -> anyhow::Result<(
    CreatedTask,
    AskedRequest,
    AskedRequest,
    AskedRequest,
    lorebay_core::SubmittedPersonRequest,
)> {
    let task = fixture.task("End waiting work").await;
    let q = question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question":"Which route?","task_id":task.task_id,"wait":true,"options":[{"label":"East"}]}),
    )
    .await?;
    let approval = approval(fixture, &fixture.agent, &fixture.person, Some(&task)).await?;
    let linked = question(
        fixture,
        &fixture.person,
        &fixture.person,
        json!({"question":"Related?","task_id":task.task_id}),
    )
    .await?;
    let knowledge = fixture
        .state
        .run_write(async |write| {
            lorebay_core::submit_person_request(
                write,
                &fixture.agent,
                lorebay_core::PersonRequestSource::Task(target(&task)),
                super::writes::create(knowledge_name)?,
            )
            .await
        })
        .await?;
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
    let option =
        serde_json::to_value(q.request.details.words.as_ref().unwrap())?["options"][0]["id"]
            .clone();
    answer(
        fixture,
        &browser(&fixture.person),
        &q.request.details.id,
        json!({"option":option,"hold":true}),
    )
    .await?;
    Ok((task, q, approval, linked, knowledge))
}

async fn ending_task_done(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (task, q, approval, linked, _) = ending_task_setup(fixture, "Knowledge done").await?;
    let finish = TaskFinishInput {
        spend: None,
        title: None,
        result: Some(TaskResultInput::try_new(
            TaskResultDraft::builder()
                .headline(Some("Done".to_owned()))
                .build(),
        )?),
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    };
    let changed = fixture
        .state
        .run_write(async |write| finish_task(write, &fixture.agent, target(&task), finish).await)
        .await?;
    assert_eq!(changed.read.task.state, lorebay_core::TaskState::Done);
    assert_done_task_requests(fixture, &changed, (&q, &linked, &approval)).await
}

async fn ending_task_failed(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (task, q, approval, linked, knowledge) =
        ending_task_setup(fixture, "Knowledge failed").await?;
    let finish = TaskFinishInput {
        spend: None,
        title: None,
        result: None,
        review: None,
        reviewer: None,
        ending: TaskEnding::Failed(TaskFailureInput {
            reason: "Stopped".to_owned().try_into().unwrap(),
            tried: None,
            needs: None,
            next: None,
        }),
    };
    let changed = fixture
        .state
        .run_write(async |write| finish_task(write, &fixture.agent, target(&task), finish).await)
        .await?;
    assert_eq!(changed.read.task.state, lorebay_core::TaskState::Failed);
    assert!(changed.read.waiting_requests.is_empty());
    assert_ended_task_withdrawn_events(fixture, (&q, &approval, &linked)).await?;
    assert_ended_task_followups(fixture, &task, (&q, &approval, &knowledge)).await
}

async fn ending_task_canceled(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (task, q, approval, linked, knowledge) =
        ending_task_setup(fixture, "Knowledge canceled").await?;
    let cancel = CancelTaskInput {
        reason: TaskCancelReason::Agent {
            code: TaskCancelCode::Stopped,
            words: "Stopped".to_owned().try_into().unwrap(),
            of: None,
        },
        side_effects: None,
        confirm: true,
    };
    let changed = fixture
        .state
        .run_write(async |write| cancel_task(write, &fixture.agent, target(&task), cancel).await)
        .await?;
    assert_eq!(changed.read.task.state, lorebay_core::TaskState::Canceled);
    assert!(changed.read.waiting_requests.is_empty());
    assert_ended_task_withdrawn_events(fixture, (&q, &approval, &linked)).await?;
    assert_ended_task_followups(fixture, &task, (&q, &approval, &knowledge)).await
}

async fn assert_ended_task_withdrawn_events(
    fixture: &Fixture,
    (q, approval, linked): (&AskedRequest, &AskedRequest, &AskedRequest),
) -> anyhow::Result<()> {
    for id in [
        &q.request.details.id,
        &approval.request.details.id,
        &linked.request.details.id,
    ] {
        let read = read_person_request(&fixture.state, &fixture.person, SPACE, id).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Withdrawn);
        assert_eq!(read.details.cause.as_deref(), Some("task_ended"));
        assert!(read.details.waits_on.is_none());
        let is_withdrawn = |event: &Event| {
            event.kind == "request.withdrawn"
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|r| r.id.to_string() == *id)
        };
        let events = wait_for_events(&fixture.database, 1, is_withdrawn).await?;
        let event = events.iter().find(|e| is_withdrawn(e)).unwrap();
        assert!(event.recipients.is_empty());
        let states = event.states.as_ref().unwrap();
        assert_eq!(
            (states.before.as_deref(), states.after.as_deref()),
            (Some("pending"), Some("withdrawn"))
        );
    }
    Ok(())
}

async fn assert_ended_task_followups(
    fixture: &Fixture,
    task: &CreatedTask,
    (q, approval, knowledge): (
        &AskedRequest,
        &AskedRequest,
        &lorebay_core::SubmittedPersonRequest,
    ),
) -> anyhow::Result<()> {
    let q_read = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &q.request.details.id,
    )
    .await?;
    assert_eq!(q_read.details.hold.unwrap().state, "taken_back");
    let late = answer(
        fixture,
        &fixture.person,
        &q.request.details.id,
        json!({"text":"Late"}),
    )
    .await
    .unwrap_err();
    assert_eq!(late.code(), "request.already_withdrawn");
    assert!(late.to_string().contains(&format!("{} ended", task.key)));
    assert_eq!(
        read_person_request(
            &fixture.state,
            &fixture.person,
            SPACE,
            &knowledge.person_request.details.id
        )
        .await?
        .details
        .status,
        PersonRequestStatus::Pending
    );
    let waiting = list_waiting_requests(
        &fixture.state,
        &fixture.person,
        page(),
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    assert!(
        waiting
            .items
            .iter()
            .all(|r| r.id != q.request.details.id && r.id != approval.request.details.id)
    );
    Ok(())
}

async fn asking(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("Explore deployment").await;
    let asked = question(fixture, &fixture.agent, &bob, json!({
        "question":"Which region?", "options":[{"label":"West"},{"label":"East","recommended":true}],
        "why":"Deployment needs a region", "meanwhile":"Read the deployment guide",
        "if_no_answer":{"text":"Keep the deployment paused", "by":"2030-01-01T00:00:00.000Z"},
        "task_id":task.task_id, "wait":true
    })).await?;
    let value = serde_json::to_value(&asked.request)?;
    assert_eq!(value["kind"], "question");
    assert_eq!(value["words"]["options"][0]["label"], "East");
    assert_eq!(value["words"]["why"], "Deployment needs a region");
    assert_eq!(value["words"]["meanwhile"], "Read the deployment guide");
    assert_eq!(
        value["words"]["if_no_answer"]["text"],
        "Keep the deployment paused"
    );
    assert_eq!(value["target"]["version"], 1);
    assert!(asked.request.details.blocking);
    let waiting = fixture.read(&task).await;
    assert_eq!(waiting.task.state.as_str(), "waiting");
    assert!(waiting.task.state_reason.is_none());
    assert_eq!(waiting.waiting_requests.len(), 1);
    assert_eq!(
        waiting.waiting_requests[0].expect_full().id,
        asked.request.details.id
    );
    assert_eq!(
        waiting.waiting_requests[0]
            .expect_full()
            .waits_on
            .as_ref()
            .unwrap()
            .name,
        "bob"
    );
    assert!(
        asked
            .say
            .unwrap()
            .contains("R-1 is waiting on bob, and no agent of bob's here brings it.")
    );
    Ok(())
}

async fn asking_approval_and_proposal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("Explore deployment").await;
    let asked = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question":"Which region?","task_id":task.task_id,"wait":true}),
    )
    .await?;
    let approval = approval(fixture, &fixture.agent, &bob, Some(&task)).await?;
    assert_eq!(
        serde_json::to_value(&approval.request.details.words)?["values"][0]["value"],
        "Production"
    );
    assert!(approval.request.details.blocking);
    let waiting = fixture.read(&task).await;
    assert_eq!(
        waiting
            .waiting_requests
            .iter()
            .map(|request| request.expect_full().id.as_str())
            .collect::<Vec<_>>(),
        [
            asked.request.details.id.as_str(),
            approval.request.details.id.as_str()
        ]
    );
    // These asks leave the Knowledge proposal's one-open-task slot available.
    let knowledge = fixture
        .state
        .run_write(async |write| {
            lorebay_core::submit_person_request(
                write,
                &fixture.agent,
                lorebay_core::PersonRequestSource::Task(target(&task)),
                super::writes::create("Deployment guide")?,
            )
            .await
        })
        .await?;
    assert_eq!(knowledge.person_request.details.kind, "proposal");
    Ok(())
}

async fn nonholding_callers(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("Linked without waiting").await;
    let other = fixture.agent_named(&fixture.person, "Other asker").await;
    for (caller, wait) in [
        (&fixture.agent, false),
        (&fixture.person, true),
        (&other, true),
    ] {
        let asked = question(
            fixture,
            caller,
            &bob,
            json!({"question":"Which route?", "task_id":task.task_id, "wait":wait}),
        )
        .await?;
        assert!(!asked.request.details.blocking);
        assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    }
    let asked = approval(fixture, &other, &bob, Some(&task)).await?;
    assert!(!asked.request.details.blocking);
    Ok(())
}

async fn nonholding_task_states(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let done_task = fixture.task("Done task").await;
    let finish = TaskFinishInput {
        spend: None,
        title: None,
        result: Some(TaskResultInput::try_new(
            TaskResultDraft::builder()
                .headline(Some("Done".to_owned()))
                .build(),
        )?),
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    };
    fixture
        .state
        .run_write(async |w| finish_task(w, &fixture.agent, target(&done_task), finish).await)
        .await?;
    let parent = fixture.task("Planning work").await;
    let planned = fixture
        .state
        .run_write(async |w| {
            plan_task(
                w,
                &fixture.agent,
                SPACE,
                parent.task_id.expose(),
                title("Unheld task"),
            )
            .await
        })
        .await?;
    for (task, expected) in [(&done_task, "done"), (&planned, "planned")] {
        let a = approval(fixture, &fixture.agent, &bob, Some(task)).await?;
        assert!(!a.request.details.blocking);
        let q = question(
            fixture,
            &fixture.agent,
            &bob,
            json!({"question":"Later?", "task_id":task.task_id,"wait":true}),
        )
        .await?;
        assert!(!q.request.details.blocking);
        assert_eq!(fixture.read(task).await.task.state.as_str(), expected);
    }
    Ok(())
}

async fn asking_refusals(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let viewer = person(fixture, "viewer").await?;
    member(fixture, "viewer", SpaceRole::Viewer).await?;
    for recipient in [
        viewer.clone(),
        Caller {
            person_id: uuid::Uuid::now_v7().to_string(),
            ..bob.clone()
        },
    ] {
        let error = question(
            fixture,
            &fixture.agent,
            &recipient,
            json!({"question":"Can you decide?"}),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code(), "validation.failed");
        assert!(error.to_string().contains("Owner, Admin, or Contributor"));
    }
    let error = question(fixture, &viewer, &bob, json!({"question":"A question"}))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "access.role_not_allowed");
    for (body, expected) in [
        (json!({"question":"\u{200b}"}), "must contain text"),
        (
            json!({"question":"x".repeat(20_001)}),
            "20,001 characters; the limit is 20,000",
        ),
        (
            json!({"question":"Choices", "options":[{"label":"East"},{"label":"E\u{200b}ast"}]}),
            "distinct",
        ),
        (
            json!({"question":"Why?", "why":"two\nlines"}),
            "single line",
        ),
        (json!({"question":"Wait?", "wait":true}), "requires task_id"),
    ] {
        let error = question(fixture, &fixture.agent, &bob, body)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "validation.failed");
        assert!(error.to_string().contains(expected), "{error}");
    }
    let error = approval(fixture, &fixture.person, &bob, None)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "task.agent_only");
    Ok(())
}

async fn answer_and_resume(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("Choose and approve").await;
    let approval = approval(fixture, &fixture.agent, &bob, Some(&task)).await?;
    let question = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question":"Where?", "options":[{"label":"East"},{"label":"West"}], "task_id":task.task_id, "wait":true}),
    )
    .await?;
    let id = question.request.details.id;
    let words = serde_json::to_value(question.request.details.words.as_ref().unwrap())?;
    let picked = json!({"option": words["options"][0]["id"].as_str().unwrap()});
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
    answer(fixture, &bob, &id, picked).await?;
    let waiting = fixture.read(&task).await;
    assert_eq!(waiting.task.state.as_str(), "waiting");
    assert_eq!(
        waiting.waiting_requests[0].expect_full().id,
        approval.request.details.id
    );
    fixture
        .state
        .run_write(async |write| {
            approve_request(
                write,
                &browser(&bob),
                SPACE,
                &approval.request.details.id,
                RequestApproval::default(),
            )
            .await
        })
        .await?;
    let resumed = fixture.read(&task).await;
    assert_eq!(resumed.task.state.as_str(), "working");
    assert_eq!(resumed.task.holder_id, Some(fixture.agent.agent()?.into()));
    assert!(resumed.waiting_requests.is_empty());
    let events = resolved_request_events(fixture, &id).await?;
    assert_routing_and_decision(
        &events,
        (&id, "question", true),
        (&fixture.agent, &bob),
        Some(task.task_id.expose()),
    )?;
    Ok(())
}

async fn answer_replay_and_conflict(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("Replay and conflict").await;
    let question = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question":"Where?", "options":[{"label":"East"},{"label":"West"}], "task_id":task.task_id, "wait":true}),
    )
    .await?;
    let id = question.request.details.id;
    let words = serde_json::to_value(question.request.details.words.as_ref().unwrap())?;
    let picked = json!({"option": words["options"][0]["id"].as_str().unwrap()});
    let first = answer(fixture, &bob, &id, picked.clone()).await?;
    let repeated = answer(fixture, &bob, &id, picked).await?;
    let first_json = serde_json::to_value(first.request)?;
    let repeated_json = serde_json::to_value(repeated.request)?;
    assert_eq!(first_json["task"]["state"], "working");
    assert_eq!(first_json, repeated_json);
    let conflict = answer(fixture, &bob, &id, json!({"text":"Another answer"}))
        .await
        .unwrap_err();
    assert_eq!(conflict.code(), "request.already_decided");
    assert!(
        conflict
            .to_string()
            .contains("already answered by bob CLI at")
    );
    Ok(())
}

async fn pickup_records_once(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let asked = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question":"Where?", "options":[{"label":"East"}]}),
    )
    .await?;
    let id = &asked.request.details.id;
    answer(fixture, &bob, id, json!({"text":"East"})).await?;
    let first_read = read_person_request(&fixture.state, &fixture.agent, SPACE, id).await?;
    assert!(first_read.details.receipts.unwrap().picked_up_at.is_none());
    let other_pickup = fixture
        .state
        .run_write(async |write| record_request_pickup(write, &bob, id).await)
        .await?;
    assert!(other_pickup.is_none());
    assert!(
        read_person_request(&fixture.state, &fixture.agent, SPACE, id)
            .await?
            .details
            .receipts
            .unwrap()
            .picked_up_at
            .is_none()
    );
    let pickup = fixture
        .state
        .run_write(async |write| record_request_pickup(write, &fixture.agent, id).await)
        .await?;
    let again = fixture
        .state
        .run_write(async |write| record_request_pickup(write, &fixture.agent, id).await)
        .await?;
    assert!(pickup.is_some());
    assert_eq!(pickup, again);
    fixture
        .state
        .run_write(async |write| record_request_pickup(write, &bob, id).await)
        .await?;
    assert_eq!(
        read_person_request(&fixture.state, &fixture.agent, SPACE, id)
            .await?
            .details
            .receipts
            .unwrap()
            .picked_up_at,
        pickup
    );
    let events = resolved_request_events(fixture, id).await?;
    assert!(events.iter().all(|event| event.kind != "request.picked_up"));
    Ok(())
}

fn assert_routing_and_decision<'a>(
    events: &'a [Event],
    (id, kind, blocking): (&str, &str, bool),
    (asker, waiter): (&Caller, &Caller),
    task: Option<&str>,
) -> anyhow::Result<&'a Event> {
    let id = Uuid::parse_str(id)?;
    let task_id = task
        .map(|task| super::recorded_task_id(events, task))
        .transpose()?;
    let matches = |event: &&Event| {
        event.kind.starts_with("request.")
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == id)
    };
    let events = events.iter().filter(matches).collect::<Vec<_>>();
    let kinds = events
        .iter()
        .map(|event| event.kind.as_str())
        .collect::<Vec<_>>();
    assert_eq!(kinds, ["request.created", "request.resolved"]);
    for event in &events {
        let created = event.kind == "request.created";
        assert_eq!(
            json!(event.metadata),
            json!({
                "kind": kind, "blocking": blocking, "task_id": task_id,
                "asker": (!asker.is_agent()).then_some(&asker.person_id),
                "asker_agent": asker.agent_id(),
                "asker_sponsor": asker.agent_id().map(|_| &asker.person_id),
                "waits_on_before": (!created).then_some(&waiter.person_id),
                "waits_on_after": created.then_some(&waiter.person_id),
                "decision": if created {Value::Null} else {event.metadata["decision"].clone()}
            })
        );
        let recipients = if created {
            vec![Uuid::parse_str(&waiter.person_id)?]
        } else if asker.is_agent() {
            vec![]
        } else {
            vec![Uuid::parse_str(&asker.person_id)?]
        };
        assert_eq!(event.recipients, recipients);
        if !created {
            let decision = Uuid::parse_str(event.metadata["decision"].as_str().unwrap())?;
            assert_eq!(decision.get_version_num(), 7);
            assert_ne!(decision, event.id);
        }
    }
    Ok(events[1])
}

async fn viewer_pickup(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let sponsor = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let agent = fixture.agent_named(&sponsor, "Reader").await;
    let asked = question(
        fixture,
        &agent,
        &fixture.person,
        json!({"question":"Which route?"}),
    )
    .await?;
    let id = &asked.request.details.id;
    answer(fixture, &fixture.person, id, json!({"text":"East"})).await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Viewer,
    )
    .await?;
    let mut read = read_person_request(&fixture.state, &agent, SPACE, id).await?;
    assert_eq!(read.details.status, PersonRequestStatus::Resolved);
    assert!(
        read.details
            .receipts
            .as_ref()
            .unwrap()
            .picked_up_at
            .is_none()
    );
    record_pickup_if_needed(&fixture.state, &agent, &mut read).await?;
    let pickup = read.details.receipts.unwrap().picked_up_at;
    assert!(pickup.is_some());
    let mut again = read_person_request(&fixture.state, &agent, SPACE, id).await?;
    record_pickup_if_needed(&fixture.state, &agent, &mut again).await?;
    assert_eq!(again.details.receipts.unwrap().picked_up_at, pickup);
    Ok(())
}

async fn decision_refusals(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let asked = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question":"Write an answer"}),
    )
    .await?;
    let id = &asked.request.details.id;
    let wrong = answer(fixture, &fixture.person, id, json!({"text":"wrong person"}))
        .await
        .unwrap_err();
    assert_eq!(wrong.code(), "request.not_decider");
    let agent = answer(fixture, &fixture.agent, id, json!({"text":"wrong caller"}))
        .await
        .unwrap_err();
    // An agent may decide only what waits on its own sponsor.
    assert_eq!(agent.code(), "request.not_decider");
    let viewer = person(fixture, "viewer").await?;
    member(fixture, "viewer", SpaceRole::Viewer).await?;
    let error = answer(fixture, &viewer, id, json!({"text":"Viewer answer"}))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "access.role_not_allowed");
    let wrong_kind = fixture
        .state
        .run_write(async |write| {
            approve_request(write, &bob, SPACE, id, RequestApproval::default()).await
        })
        .await
        .unwrap_err();
    assert_eq!(wrong_kind.code(), "validation.failed");
    assert!(wrong_kind.to_string().contains("answer_request"));
    for text in ["\u{200b}".into(), "x".repeat(20_001)] {
        let error = answer(fixture, &bob, id, json!({"text":text}))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "validation.failed");
    }
    let written = answer(fixture, &bob, id, json!({"text":"x".repeat(20_000)})).await?;
    assert_eq!(
        written.request.details.resolution.unwrap().outcome.len(),
        20_000
    );
    Ok(())
}

async fn approve_resumes_task(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("Approval decisions").await;
    let one = approval(fixture, &fixture.agent, &bob, Some(&task)).await?;
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
    let ApproveRequestOutcome::Done(approved) = fixture
        .state
        .run_write(async |write| {
            approve_request(
                write,
                &browser(&bob),
                SPACE,
                &one.request.details.id,
                RequestApproval::default(),
            )
            .await
        })
        .await?
    else {
        anyhow::bail!("expected Done outcome");
    };
    assert_eq!(
        approved.request.details.resolution.unwrap().decision,
        "approve_request"
    );
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    assert_routing_and_decision(
        &resolved_request_events(fixture, &one.request.details.id).await?,
        (&one.request.details.id, "approval", true),
        (&fixture.agent, &bob),
        Some(task.task_id.expose()),
    )?;
    Ok(())
}

async fn decline_resumes_task(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("Decline decisions").await;
    for reason in [None, Some("Keep it paused".into())] {
        let asked = approval(fixture, &fixture.agent, &bob, Some(&task)).await?;
        assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
        let declined = fixture
            .state
            .run_write(async |write| {
                decline_request(
                    write,
                    &bob,
                    SPACE,
                    &asked.request.details.id,
                    RequestDecline {
                        reason: reason.clone(),
                        ..RequestDecline::default()
                    },
                )
                .await
            })
            .await?;
        assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
        let resolution = declined.request.details.resolution.unwrap();
        assert_eq!(resolution.decision, "decline_request");
        assert_eq!(
            resolution.outcome,
            reason.unwrap_or_else(|| "Declined".into())
        );
    }
    Ok(())
}

async fn stale_requests_on_result_change(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("New result").await;
    let q = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question":"Which result?", "task_id":task.task_id, "wait":true}),
    )
    .await?;
    change_result(fixture, &task, "First result").await?;
    assert_eq!(
        read_person_request(&fixture.state, &bob, SPACE, &q.request.details.id)
            .await?
            .details
            .status,
        PersonRequestStatus::Pending
    );
    let a = approval(fixture, &fixture.agent, &bob, Some(&task)).await?;
    let knowledge = proposal(fixture, &fixture.person, "Knowledge remains open").await?;
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
    change_result(fixture, &task, "Newer result").await?;
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    assert!(fixture.read(&task).await.waiting_requests.is_empty());
    for id in [&q.request.details.id, &a.request.details.id] {
        let read = read_person_request(&fixture.state, &bob, SPACE, id).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Stale);
        assert!(read.details.resolution.is_none() && read.details.decisions.is_empty());
    }
    let error = answer(fixture, &bob, &q.request.details.id, json!({"text":"Late"}))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.already_stale");
    assert!(error.to_string().contains("result is at v2"));
    assert_eq!(
        read_person_request(
            &fixture.state,
            &bob,
            SPACE,
            &knowledge.person_request.details.id
        )
        .await?
        .details
        .status,
        PersonRequestStatus::Pending
    );
    Ok(())
}

async fn stale_version_and_withdraw(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("Versioned result").await;
    let q = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question":"Which result?", "task_id":task.task_id, "wait":true}),
    )
    .await?;
    change_result(fixture, &task, "First result").await?;
    let a = approval(fixture, &fixture.agent, &bob, Some(&task)).await?;
    change_result(fixture, &task, "Newer result").await?;
    let err = fixture
        .state
        .run_write(async |w| {
            approve_request(w, &bob, SPACE, &a.request.details.id, Default::default()).await
        })
        .await
        .unwrap_err();
    assert_eq!(err.code(), "request.already_stale");
    let newer = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question":"Newer version?", "task_id":task.task_id}),
    )
    .await?;
    let error = answer(
        fixture,
        &bob,
        &newer.request.details.id,
        json!({"text":"Old answer", "version":1}),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "request.version_changed");
    assert!(error.to_string().contains(&format!(
        "{}'s result is at v2; the answer was for v1.",
        task.key
    )));
    for id in [&q.request.details.id, &a.request.details.id] {
        let withdrawn = fixture
            .state
            .run_write(async |w| {
                withdraw_person_request(w, &fixture.agent, PersonRequestTarget::Id(id), None).await
            })
            .await?;
        assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    }
    Ok(())
}

async fn hold_pick_visibility(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let holder = browser(&fixture.person);
    let asked = hold_question(fixture, &holder).await?;
    let id = &asked.request.details.id;
    let words = serde_json::to_value(asked.request.details.words.as_ref().unwrap())?;
    let option = words["options"][0]["id"].as_str().unwrap();
    let error = answer(
        fixture,
        &fixture.person,
        id,
        json!({"option":option,"hold":true}),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "caller.browser_only");
    let held = answer(fixture, &holder, id, json!({"option":option,"hold":true})).await?;
    assert_eq!(held.request.details.status, PersonRequestStatus::Pending);
    let task_id = serde_json::to_value(&asked.request)?["task"]["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        lorebay_core::read_task_by_id(&fixture.state, &fixture.agent, &task_id, None)
            .await?
            .task
            .state
            .as_str(),
        "waiting"
    );
    assert_eq!(held.request.details.hold.as_ref().unwrap().state, "held");
    let waiting = list_agent_waiting_requests(
        &fixture.state,
        &fixture.agent,
        page(),
        WaitingRequestFilters::default(),
    )
    .await?;
    assert_eq!(waiting.items.len(), 1);
    assert!(waiting.items[0].request.as_ref().unwrap().hold.is_none());
    assert!(
        read_person_request(&fixture.state, &fixture.agent, SPACE, id)
            .await?
            .details
            .hold
            .is_none()
    );
    let error = answer(fixture, &holder, id, json!({"option":option,"hold":true}))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.held_changed");
    Ok(())
}

async fn hold_pick_undo(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let holder = browser(&fixture.person);
    let asked = hold_question(fixture, &holder).await?;
    let id = &asked.request.details.id;
    let words = serde_json::to_value(asked.request.details.words.as_ref().unwrap())?;
    let option = words["options"][0]["id"].as_str().unwrap();
    let held = answer(fixture, &holder, id, json!({"option":option,"hold":true})).await?;
    let task_id = serde_json::to_value(&asked.request)?["task"]["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let scope = lorebay_core::SpaceHoldScope::Tenant;
    hold_for_review(&fixture.state, &holder.tenant_id, scope).await?;
    let hold_id = held.request.details.hold.as_ref().unwrap().id.clone();
    assert_eq!(
        answer(fixture, &holder, id, json!({"undo":true,"held":hold_id}))
            .await
            .unwrap_err()
            .code(),
        "space.held"
    );
    lorebay_core::change_space_hold(&fixture.state, &holder.tenant_id, scope, None).await?;
    let undone = answer(fixture, &holder, id, json!({"undo":true,"held":hold_id})).await?;
    assert_eq!(
        undone.request.details.hold.as_ref().unwrap().state,
        "taken_back"
    );
    assert_eq!(
        lorebay_core::read_task_by_id(&fixture.state, &fixture.agent, &task_id, None)
            .await?
            .task
            .state
            .as_str(),
        "waiting"
    );
    Ok(())
}

async fn hold_pick_beaten(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let holder = browser(&fixture.person);
    let asked = hold_question(fixture, &holder).await?;
    let id = &asked.request.details.id;
    let words = serde_json::to_value(asked.request.details.words.as_ref().unwrap())?;
    let option = words["options"][0]["id"].as_str().unwrap();
    let task_id = serde_json::to_value(&asked.request)?["task"]["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let reheld = answer(fixture, &holder, id, json!({"option":option,"hold":true})).await?;
    let held_id = reheld.request.details.hold.as_ref().unwrap().id.clone();
    let beaten = answer(
        fixture,
        &fixture.person,
        id,
        json!({"text":"Immediate choice","held":held_id}),
    )
    .await?;
    assert_eq!(
        lorebay_core::read_task_by_id(&fixture.state, &fixture.agent, &task_id, None)
            .await?
            .task
            .state
            .as_str(),
        "working"
    );
    let hold = beaten.request.details.hold.unwrap();
    assert_eq!(hold.state, "beaten");
    let beaten = hold.beaten_by.unwrap();
    assert_eq!(beaten.channel, "CLI");
    assert_eq!(beaten.channel_code.as_deref(), Some("cli_sign_in"));
    assert!(beaten.channel_values.is_empty());
    Ok(())
}

async fn withdraw_held_pick(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let holder = browser(&fixture.person);
    let withdrawn = hold_question(fixture, &holder).await?;
    let withdrawn_id = &withdrawn.request.details.id;
    let withdrawn_task = serde_json::to_value(&withdrawn.request)?["task"]["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let words = serde_json::to_value(withdrawn.request.details.words.as_ref().unwrap())?;
    let body = json!({"option": words["options"][0]["id"], "hold": true});
    answer(fixture, &holder, withdrawn_id, body).await?;
    let res = fixture
        .state
        .run_write(async |w| {
            withdraw_person_request(
                w,
                &fixture.agent,
                PersonRequestTarget::Id(withdrawn_id),
                None,
            )
            .await
        })
        .await?;
    assert_eq!(res.details.status, PersonRequestStatus::Withdrawn);
    let read = read_person_request(&fixture.state, &holder, SPACE, withdrawn_id).await?;
    assert_eq!(read.details.hold.unwrap().state, "taken_back");
    let task = lorebay_core::read_task_by_id(&fixture.state, &fixture.agent, &withdrawn_task, None)
        .await?;
    assert_eq!(task.task.state.as_str(), "working");
    let control = hold_question(fixture, &holder).await?;
    let control_id = &control.request.details.id;
    let control_words = serde_json::to_value(control.request.details.words.as_ref().unwrap())?;
    let control_body = json!({"option": control_words["options"][0]["id"], "hold": true});
    answer(fixture, &holder, control_id, control_body).await?;
    backdate(fixture, withdrawn_id).await?;
    backdate(fixture, control_id).await?;
    let jobs = settlement_job(fixture).await?;
    resolved_request_events(fixture, control_id).await?;
    jobs.stop().await;
    assert!(request_events(fixture).await?.iter().all(|event| {
        event.kind != "request.resolved"
            || event
                .refs
                .record
                .as_ref()
                .is_none_or(|record| record.id.to_string() != *withdrawn_id)
    }));
    Ok(())
}

async fn expired_hold(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let holder = &browser(&fixture.person);
    let agent_id = expired_agent_pickup(fixture, holder).await?;
    let asker = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let asked = question(
        fixture,
        &asker,
        holder,
        json!({"question":"Choose route", "options":[{"label":"East"},{"label":"West"}]}),
    )
    .await?;
    let id = &asked.request.details.id;
    let words = serde_json::to_value(asked.request.details.words.as_ref().unwrap())?;
    let option = words["options"][0]["id"].as_str().unwrap();
    answer(fixture, holder, id, json!({"option":option,"hold":true})).await?;
    let deadline = backdate(fixture, id).await?;
    assert_expired_notification(fixture, holder, id).await?;
    let before = wait_for_events(&fixture.database, 1, |event| {
        event.kind == "request.created"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id.to_string() == *id)
    })
    .await?
    .into_iter()
    .filter(|event| event.kind.starts_with("request."))
    .collect::<Vec<_>>();
    let read = read_person_request(&fixture.state, holder, SPACE, id).await?;
    assert_eq!(read.details.status, PersonRequestStatus::Resolved);
    assert_eq!(read.details.hold.as_ref().unwrap().state, "settled");
    assert_eq!(
        read.details.resolution.as_ref().unwrap().resolved_at,
        lorebay_http::ApiTime(deadline)
    );
    let error = fixture
        .state
        .run_write(async |write| {
            withdraw_person_request(write, &asker, PersonRequestTarget::Id(id), None).await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.already_decided");
    expired_waiting_band(fixture, holder, &read).await?;
    expired_request_pages(fixture, holder, &read, &agent_id).await?;
    assert_eq!(request_events(fixture).await?.len(), before.len());
    assert_expired_answers(fixture, holder, &read, deadline, before.len()).await?;
    settle_expired_hold(fixture, holder, &asker, id, deadline).await?;
    Ok(())
}

async fn assert_expired_notification(
    fixture: &Fixture,
    holder: &Caller,
    id: &str,
) -> anyhow::Result<()> {
    let request_id = Uuid::parse_str(id)?;
    let notifications = notification_reads(fixture, (&AllowAll, holder), &[request_id]).await?;
    assert_eq!(
        notifications.get(&request_id),
        Some(&lorebay_core::RequestNotificationRead::Closed)
    );
    Ok(())
}

async fn expired_agent_pickup(fixture: &Fixture, holder: &Caller) -> anyhow::Result<String> {
    let agent_asked = hold_question(fixture, holder).await?;
    let agent_id = &agent_asked.request.details.id;
    let words = serde_json::to_value(agent_asked.request.details.words.as_ref().unwrap())?;
    let option = &words["options"][0]["id"];
    answer(
        fixture,
        holder,
        agent_id,
        json!({"option":option,"hold":true}),
    )
    .await?;
    let deadline = backdate(fixture, agent_id).await?;
    let scope = lorebay_core::SpaceHoldScope::Tenant;
    hold_for_review(&fixture.state, &holder.tenant_id, scope).await?;
    let mut held = read_person_request(&fixture.state, &fixture.agent, SPACE, agent_id).await?;
    record_pickup_if_needed(&fixture.state, &fixture.agent, &mut held).await?;
    assert!(held.details.receipts.unwrap().picked_up_at.is_none());
    let refused = fixture
        .state
        .run_write(async |write| record_request_pickup(write, &fixture.agent, agent_id).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "space.held");
    lorebay_core::change_space_hold(&fixture.state, &holder.tenant_id, scope, None).await?;
    let pickup = fixture
        .state
        .run_write(async |write| record_request_pickup(write, &fixture.agent, agent_id).await)
        .await?;
    assert!(pickup.is_some());
    let task_id = serde_json::to_value(&agent_asked.request)?["task"]["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        lorebay_core::read_task_by_id(&fixture.state, &fixture.agent, &task_id, None)
            .await?
            .task
            .state
            .as_str(),
        "working"
    );
    let picked = read_person_request(&fixture.state, &fixture.agent, SPACE, agent_id).await?;
    assert_eq!(picked.details.status, PersonRequestStatus::Resolved);
    assert_eq!(picked.details.receipts.unwrap().picked_up_at, pickup);
    assert_eq!(
        picked.details.resolution.unwrap().resolved_at,
        lorebay_http::ApiTime(deadline)
    );
    Ok(agent_id.clone())
}

async fn expired_waiting_band(
    fixture: &Fixture,
    holder: &Caller,
    read: &PersonRequest,
) -> anyhow::Result<()> {
    let id = &read.details.id;
    let waiting = list_waiting_requests(
        &fixture.state,
        holder,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        Some("UTC"),
    )
    .await?;
    assert!(waiting.items.iter().all(|request| &request.id != id));
    assert_eq!(waiting.head.unwrap().total, 0);
    let agent = list_agent_waiting_requests(
        &fixture.state,
        &fixture.agent,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
    )
    .await?;
    assert!(agent.items.is_empty());
    assert_eq!(agent.elsewhere, 0);
    assert!(
        read_agent_waiting(&fixture.state, &fixture.agent, false)
            .await?
            .items
            .is_empty()
    );
    let resolution = read.details.resolution.as_ref().unwrap();
    let resolved = waiting.resolved.unwrap();
    assert_eq!(
        resolved
            .iter()
            .find(|item| &item.request.id == id)
            .map(|item| (
                &item.request.status,
                item.request
                    .resolution
                    .as_ref()
                    .map(|value| value.decision.as_str()),
                item.decided_by.as_deref(),
                item.decided_at,
            )),
        Some((
            &read.details.status,
            Some(resolution.decision.as_str()),
            resolution.by.as_ref().map(|by| by.name.as_str()),
            resolution.resolved_at.0.timestamp_millis(),
        ))
    );
    Ok(())
}

async fn expired_request_pages(
    fixture: &Fixture,
    holder: &Caller,
    read: &PersonRequest,
    agent_id: &str,
) -> anyhow::Result<()> {
    let id = &read.details.id;
    let pending = list_person_requests(
        &fixture.state,
        holder,
        SPACE,
        PageOptions::new(Some(1), None, PageSizes::default())?,
        PersonRequestFilters::new(Some(PersonRequestStatus::Pending), None)?,
    )
    .await?;
    assert!(
        pending.items.is_empty(),
        "expired holds must leave the pending list before settlement"
    );
    let filters = PersonRequestFilters::new(Some(PersonRequestStatus::Resolved), None)?;
    let resolved = list_person_requests(
        &fixture.state,
        holder,
        SPACE,
        PageOptions::new(Some(1), None, PageSizes::default())?,
        filters.clone(),
    )
    .await?;
    assert_eq!(resolved.items.len(), 1);
    assert_eq!(&resolved.items[0].id, id);
    assert_eq!(resolved.items[0].status, read.details.status);
    let next = list_person_requests(
        &fixture.state,
        holder,
        SPACE,
        PageOptions::new(
            Some(1),
            Some(resolved.next_cursor.unwrap()),
            PageSizes::default(),
        )?,
        filters,
    )
    .await?;
    assert_eq!(next.items.len(), 1);
    assert_eq!(&next.items[0].id, agent_id);
    Ok(())
}

async fn assert_expired_answers(
    fixture: &Fixture,
    holder: &Caller,
    read: &PersonRequest,
    deadline: DateTime<Utc>,
    before: usize,
) -> anyhow::Result<()> {
    let id = &read.details.id;
    let first_answer = format!(
        "Nothing new was recorded. {} was already answered by {} on the web at {}: 'East'.",
        read.details
            .key
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("space request key"))?,
        read.details
            .resolution
            .as_ref()
            .unwrap()
            .by
            .as_ref()
            .unwrap()
            .name,
        deadline.format("%-I:%M %p")
    );
    for input in [json!({"undo":true}), json!({"text":"Late answer"})] {
        let error = answer(fixture, holder, id, input).await.unwrap_err();
        assert_eq!(error.code(), "request.already_decided");
        assert_eq!(error.to_string(), first_answer);
        let after = read_person_request(&fixture.state, holder, SPACE, id).await?;
        assert_eq!(after.details.status, PersonRequestStatus::Resolved);
        assert_eq!(
            serde_json::to_value(&after.details.resolution)?,
            serde_json::to_value(&read.details.resolution)?
        );
    }
    assert_eq!(request_events(fixture).await?.len(), before);
    Ok(())
}

async fn settle_expired_hold(
    fixture: &Fixture,
    holder: &Caller,
    asker: &Caller,
    id: &str,
    deadline: DateTime<Utc>,
) -> anyhow::Result<()> {
    let jobs = settlement_job(fixture).await?;
    let events = resolved_request_events(fixture, id).await?;
    jobs.stop().await;
    let resolved =
        assert_routing_and_decision(&events, (id, "question", false), (asker, holder), None)?;
    assert_eq!(resolved.occurred_at, deadline);
    assert_eq!(
        resolved.actor.as_ref().unwrap().person_id.to_string(),
        holder.person_id
    );
    assert_eq!(resolved.actor.as_ref().unwrap().channel, ActorChannel::Web);
    Ok(())
}

pub(super) async fn question(
    fixture: &Fixture,
    asker: &Caller,
    to: &Caller,
    mut body: Value,
) -> Result<AskedRequest, PersonRequestError> {
    body["to"] = json!(to.person_id);
    let input: AskQuestion = serde_json::from_value(body).unwrap();
    fixture
        .state
        .run_write(async |write| ask_question(write, asker, SPACE, input).await)
        .await
}

pub(super) async fn hold_question(
    fixture: &Fixture,
    holder: &Caller,
) -> Result<AskedRequest, PersonRequestError> {
    let task = fixture.task("Choose route").await;
    question(
        fixture,
        &fixture.agent,
        holder,
        json!({"question":"Choose route", "options":[{"label":"East"},{"label":"West"}], "task_id":task.task_id,"wait":true}),
    )
    .await
}

pub(super) async fn approval(
    fixture: &Fixture,
    asker: &Caller,
    to: &Caller,
    task: Option<&CreatedTask>,
) -> Result<AskedRequest, PersonRequestError> {
    let input: AskApproval = serde_json::from_value(json!({"to":to.person_id,"action":"Deploy", "values":[{"name":"Environment","value":"Production"}], "meanwhile":"Keep deployment paused", "task_id":task.map(|task| task.task_id.clone())})).unwrap();
    fixture
        .state
        .run_write(async |write| ask_approval(write, asker, SPACE, input).await)
        .await
}

pub(super) async fn answer(
    fixture: &Fixture,
    caller: &Caller,
    id: &str,
    body: Value,
) -> Result<DecidedRequest, PersonRequestError> {
    let input: RequestAnswer = serde_json::from_value(body).unwrap();
    fixture
        .state
        .run_write(async |write| answer_request(write, caller, SPACE, id, input).await)
        .await
}

pub(super) async fn change_result(
    fixture: &Fixture,
    task: &CreatedTask,
    text: &str,
) -> anyhow::Result<()> {
    let changes = TaskChanges {
        title: None,
        state: None,
        result: Some(TaskResultInput::try_new(
            TaskResultDraft::builder()
                .next(Some(text.to_owned()))
                .build(),
        )?),
        goal: None,
    };
    let changed = fixture
        .state
        .run_write(async |write| change_task(write, &fixture.agent, target(task), changes).await)
        .await?;
    assert_eq!(changed.read.task.state, fixture.read(task).await.task.state);
    Ok(())
}

pub(crate) async fn backdate(fixture: &Fixture, id: &str) -> anyhow::Result<DateTime<Utc>> {
    let deadline = (Utc::now() - Duration::seconds(15))
        .with_nanosecond(0)
        .unwrap();
    set_pick_deadline(fixture, id, deadline).await?;
    Ok(deadline)
}

pub(super) async fn set_pick_deadline(
    fixture: &Fixture,
    id: &str,
    deadline: DateTime<Utc>,
) -> anyhow::Result<()> {
    fixture
        .database
        .execute(
            &Query::update()
                .table(Alias::new("space_request_hold"))
                .value(Alias::new("deadline_at"), deadline)
                .and_where(Expr::col(Alias::new("request_id")).eq(uuid::Uuid::parse_str(id)?))
                .and_where(Expr::col(Alias::new("state")).eq("held"))
                .to_owned(),
        )
        .await?;
    Ok(())
}

async fn resolved_request_events(fixture: &Fixture, id: &str) -> anyhow::Result<Vec<Event>> {
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == "request.resolved"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id.to_string() == id)
    })
    .await
}

pub(super) async fn request_events(fixture: &Fixture) -> anyhow::Result<Vec<lorebay_core::Event>> {
    Ok(read_events(&fixture.database, Position::START, 1_000)
        .await?
        .into_iter()
        .filter(|event| event.kind.starts_with("request."))
        .collect())
}

pub(super) async fn settlement_job(fixture: &Fixture) -> anyhow::Result<RunningJobs> {
    settlement_job_with(fixture, fixture.state.clone()).await
}

pub(crate) async fn settlement_job_with(
    fixture: &Fixture,
    state: lorebay_core::LibraryState,
) -> anyhow::Result<RunningJobs> {
    let mut parts = Parts::default();
    parts.insert(state);
    let settings = RunnerSettings::builder()
        .parts(Arc::new(parts))
        .database(fixture.runtime.clone())
        .leases(Arc::new(InProcessLeases::default()) as Arc<dyn JobLeases>)
        .roles(vec![ProcessRole::Work])
        .build();
    Ok(JobRunner::start(settings, vec![Arc::new(SettleHeldDecisionsJob)]).await?)
}

#[tokio::test]
async fn ask_requests_share_named_agent_write_budget() {
    with_postgres(async |fixture| request_budget(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| request_budget(fixture).await.unwrap()).await;
}

async fn request_budget(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let agent = fixture.agent_named(&fixture.person, "Budget").await;
    let mut accepted = 0;
    let limit = lorebay_core::AgentSettings::default()
        .writes_per_minute
        .get();
    for index in 0..=limit {
        let result = if index % 2 == 0 {
            question(
                fixture,
                &agent,
                &fixture.person,
                json!({"question":"Which region?"}),
            )
            .await
        } else {
            approval(fixture, &agent, &fixture.person, None).await
        };
        match result {
            Ok(_) => accepted += 1,
            Err(error) => {
                assert_eq!(error.code(), "agent.too_many_writes");
                break;
            }
        }
    }
    assert_eq!(accepted, limit);
    Ok(())
}

async fn task_waits_last_blocker(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let task = fixture.task("Overlapping blockers").await;
    let holder = browser(&fixture.person);
    let body = json!({"question":"Choose route", "task_id":task.task_id, "wait":true, "options":[{"label":"East"},{"label":"West"}]});
    let first = question(fixture, &fixture.agent, &holder, body.clone()).await?;
    let second = question(fixture, &fixture.agent, &holder, body.clone()).await?;
    let other = fixture.agent_named(&fixture.agent, "Other asker").await;
    let unrelated = question(fixture, &other, &holder, body).await?;
    let waiting = fixture.read(&task).await.task;
    assert_eq!(waiting.state, lorebay_core::TaskState::Waiting);
    assert!(waiting.claim.is_none() && waiting.flags.is_empty());
    let changes = TaskChanges::builder()
        .title(None)
        .state(Some(lorebay_core::TaskState::Working))
        .result(None)
        .build();
    let refused = fixture
        .state
        .run_write(async |w| change_task(w, &fixture.agent, target(&task), changes).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.state_invalid");
    let words = serde_json::to_value(first.request.details.words.as_ref().unwrap())?;
    let pick = json!({"option":words["options"][0]["id"],"hold":true});
    answer(fixture, &holder, &first.request.details.id, pick).await?;
    answer(
        fixture,
        &holder,
        &second.request.details.id,
        json!({"text":"Proceed"}),
    )
    .await?;
    assert_eq!(
        fixture.read(&task).await.task.state,
        lorebay_core::TaskState::Waiting
    );
    fixture
        .state
        .run_write(async |w| {
            withdraw_person_request(
                w,
                &other,
                PersonRequestTarget::Id(&unrelated.request.details.id),
                None,
            )
            .await
        })
        .await?;
    Ok(())
}

async fn renew_while_waiting(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let task = fixture.task("Waiting renewal").await;
    let holder = browser(&fixture.person);
    let body = json!({"question":"Choose route", "task_id":task.task_id, "wait":true});
    question(fixture, &fixture.agent, &holder, body).await?;
    let waiting_reads = super::super::helpers::Records::default();
    let waiting_state = fixture.state_with(Gates {
        records: Some(waiting_reads.clone()),
        ..Default::default()
    });
    let waiting_renew = waiting_state
        .run_write(async |w| lorebay_core::renew_task_claim(w, &fixture.agent, target(&task)).await)
        .await?;
    assert!(waiting_renew.renewed);
    assert_eq!(
        waiting_renew.task.task.state,
        lorebay_core::TaskState::Waiting
    );
    assert!(waiting_renew.task.task.claim.is_none());
    assert!(waiting_reads.lock().unwrap()[0].is_empty());
    Ok(())
}

async fn task_resumes_clock_order(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let task = fixture.task("Clock-ordered blockers").await;
    let holder = browser(&fixture.person);
    let body = json!({"question":"Choose route", "task_id":task.task_id, "wait":true, "options":[{"label":"East"},{"label":"West"}]});
    let first = question(fixture, &fixture.agent, &holder, body.clone()).await?;
    let second = question(fixture, &fixture.agent, &holder, body).await?;
    let words = serde_json::to_value(first.request.details.words.as_ref().unwrap())?;
    let id = &first.request.details.id;
    let pick_input: RequestAnswer =
        serde_json::from_value(json!({"option":words["options"][0]["id"],"hold":true}))?;
    let state_at = |at: DateTime<Utc>, records| {
        fixture.state_with(Gates {
            records,
            clock: Some(Arc::new(StepClock::at(at.into()))),
            ..Default::default()
        })
    };
    let held = state_at(Utc::now() + Duration::minutes(1), None)
        .run_write(async |w| answer_request(w, &holder, SPACE, id, pick_input).await)
        .await?;
    let undo_deadline = held.request.details.hold.context("held answer")?.deadline.0;
    let second_clock = undo_deadline + Duration::seconds(10);
    let second_input = serde_json::from_value(json!({"text":"Proceed"}))?;
    state_at(second_clock, None)
        .run_write(async |w| {
            answer_request(w, &holder, SPACE, &second.request.details.id, second_input).await
        })
        .await?;
    let reads = super::super::helpers::Records::default();
    let delayed = state_at(undo_deadline + Duration::seconds(80), Some(reads.clone()));
    let inside_undo =
        lorebay_core::read_task_by_id(&delayed, &fixture.person, task.task_id.expose(), None)
            .await?
            .task;
    assert_eq!(inside_undo.state, lorebay_core::TaskState::Waiting);
    assert!(inside_undo.claim.is_none());
    let deadline = backdate(fixture, id).await?;
    let lease_start = deadline + pick_clock_offset(fixture, id).await?;
    assert!(
        deadline < second_clock && second_clock < lease_start,
        "The last blocker must be determined on the application clock"
    );
    let resumed =
        lorebay_core::read_task_by_id(&delayed, &fixture.person, task.task_id.expose(), None)
            .await?
            .task;
    assert_eq!(resumed.state, lorebay_core::TaskState::Working);
    assert!(reads.lock().unwrap().is_empty());
    assert_eq!(resumed.state_changed_at, deadline.timestamp_millis());
    assert_eq!(
        resumed.claim.unwrap().lapses_at,
        lease_start.timestamp_millis() + 1_800_000
    );
    let jobs = settlement_job_with(fixture, delayed).await?;
    resolved_request_events(fixture, id).await?;
    jobs.stop().await;
    Ok(())
}

async fn space_hold_lift_claim(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let holding = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        ..Default::default()
    });
    let task = new_task(&holding, &fixture.agent, "Hold and lapse").await;
    let space_scope = lorebay_core::SpaceHoldScope::Tenant;
    hold_for_review(&holding, &fixture.person.tenant_id, space_scope).await?;
    clock.advance(3600);
    let lift = lorebay_types::unix_millis(lorebay_types::Clock::now(clock.as_ref()))?;
    lorebay_core::change_space_hold(&holding, &fixture.person.tenant_id, space_scope, None).await?;
    let lapse_at = DateTime::from_timestamp_millis(lift).unwrap() + Duration::minutes(30);
    let delayed = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        ..Default::default()
    });
    clock.advance(1);
    let claim =
        lorebay_core::read_task_by_id(&delayed, &fixture.person, task.task_id.expose(), None)
            .await?
            .task
            .claim
            .context("lifted claim")?;
    assert!(!claim.lapsed);
    assert_eq!(claim.lapses_at, lapse_at.timestamp_millis());
    Ok(())
}

async fn lapse_flag_and_renewal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let start = DateTime::from_timestamp(1_796_000_000, 0).unwrap();
    let clock = Arc::new(StepClock::at(start.into()));
    let reads = super::super::helpers::Records::default();
    let delayed = fixture.state_with(Gates {
        records: Some(reads.clone()),
        clock: Some(clock.clone()),
        task_timers: Some(lorebay_core::TaskSettings {
            claim_lease: StdDuration::from_secs(5),
            quiet: StdDuration::from_secs(2),
            quiet_early: StdDuration::from_secs(2),
            ..Default::default()
        }),
        ..Default::default()
    });
    let task = new_task(&delayed, &fixture.agent, "Lapse and renew").await;
    let lapse_at = start + Duration::seconds(5);
    clock.advance(1800);
    let renew_at = start + Duration::seconds(1800);
    delayed
        .run_write(async |w| lorebay_core::change_lapsed_claims(w, None).await)
        .await?;
    delayed
        .run_write(async |w| lorebay_core::change_quiet_flags(w, None).await)
        .await?;
    let lapse_added = |event: &Event| {
        let lapsed = |value: &serde_json::Value| {
            value["flags"]
                .as_array()
                .is_some_and(|flags| flags.iter().any(|flag| flag == "claim_lapsed"))
        };
        event.kind == "task.flags_changed"
            && lapsed(&event.metadata["after"])
            && !lapsed(&event.metadata["before"])
    };
    let events = wait_for_events(&fixture.database, 1, lapse_added).await?;
    let additions: Vec<_> = events.iter().filter(|event| lapse_added(event)).collect();
    assert_eq!(additions.len(), 1);
    assert_eq!(additions[0].occurred_at, lapse_at);
    let renewed = delayed
        .run_write(async |w| lorebay_core::renew_task_claim(w, &fixture.agent, target(&task)).await)
        .await?;
    assert_eq!(renewed.task.task.state, lorebay_core::TaskState::Working);
    assert_eq!(
        renewed.task.task.claim.context("renewed claim")?.lapses_at,
        renew_at.timestamp_millis() + 5_000
    );
    assert!(
        reads
            .lock()
            .unwrap()
            .iter()
            .flatten()
            .all(|fact| fact.event_kind != Some(lorebay_core::TASK_CLAIMED))
    );
    Ok(())
}

async fn pick_clock_offset(fixture: &Fixture, id: &str) -> anyhow::Result<Duration> {
    let pick = fixture
        .database
        .query_one(
            &Query::select()
                .columns([Alias::new("created_at"), Alias::new("app_created_at")])
                .from(Alias::new("space_request_hold"))
                .and_where(Expr::col(Alias::new("request_id")).eq(Uuid::parse_str(id)?))
                .and_where(Expr::col(Alias::new("state")).eq("held"))
                .to_owned(),
        )
        .await?
        .context("active pick")?;
    let db: DateTime<Utc> = pick.try_get("", "created_at")?;
    let app: DateTime<Utc> = pick.try_get("", "app_created_at")?;
    Ok(app - db)
}

async fn assert_done_task_requests(
    fixture: &Fixture,
    changed: &lorebay_core::TaskWrite,
    (q, linked, approval): (&AskedRequest, &AskedRequest, &AskedRequest),
) -> anyhow::Result<()> {
    assert_eq!(changed.read.waiting_requests.len(), 2);
    assert!(
        changed
            .read
            .waiting_requests
            .iter()
            .all(|request| !request.expect_full().blocking
                && request.expect_full().id != approval.request.details.id)
    );
    for id in [&q.request.details.id, &linked.request.details.id] {
        let read = read_person_request(&fixture.state, &fixture.person, SPACE, id).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Pending);
        assert!(!read.details.blocking);
        assert!(read.details.holds_up.is_empty());
        assert_eq!(
            read.details.task.as_ref().map(|t| t.state.as_str()),
            Some("done")
        );
    }
    let withdrawn = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &approval.request.details.id,
    )
    .await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(withdrawn.details.cause.as_deref(), Some("task_ended"));
    assert!(withdrawn.details.waits_on.is_none());
    let held = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &q.request.details.id,
    )
    .await?
    .details
    .hold
    .unwrap();
    assert_eq!(held.state, "held");
    let waiting = list_waiting_requests(
        &fixture.state,
        &fixture.person,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    assert!(waiting.items.iter().any(|r| r.id == q.request.details.id));
    assert!(
        waiting
            .items
            .iter()
            .all(|r| r.id != approval.request.details.id)
    );
    Ok(())
}

#[tokio::test]
async fn removing_agent_withdraws_finished_task_question() {
    with_postgres(async |fixture| departure_withdraws_finished(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| departure_withdraws_finished(fixture).await.unwrap()).await;
}

async fn departure_withdraws_finished(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let task = fixture.task("Check deposit").await;
    let q = question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question":"Deposit amount?","task_id":task.task_id}),
    )
    .await?;
    let done = TaskFinishInput {
        spend: None,
        title: None,
        result: Some(TaskResultInput::try_new(
            TaskResultDraft::builder()
                .headline(Some("Wrapped up".to_owned()))
                .build(),
        )?),
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    };
    fixture
        .state
        .run_write(async |w| finish_task(w, &fixture.agent, target(&task), done).await)
        .await?;
    let agent_id = fixture.agent.agent_id().unwrap().to_string();
    remove_agent(&fixture.state, &fixture.person, SPACE, &agent_id, true).await?;
    let read = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &q.request.details.id,
    )
    .await?;
    assert_eq!(read.details.status, PersonRequestStatus::Withdrawn);
    Ok(())
}

#[tokio::test]
async fn identical_questions_matches_second_pending_question_to_its_recipient() {
    with_postgres(assert_identical_pending_questions).await;
    with_sqlite(async |fixture, _| assert_identical_pending_questions(fixture).await).await;
}

async fn assert_identical_pending_questions(fixture: &Fixture) {
    fixture.space().await;
    let task = new_task(&fixture.state, &fixture.agent, "Choose route").await;
    let ask = async || {
        let input = serde_json::from_value(json!({
            "to": fixture.person.person_id, "task_id": task.task_id,
            "question": "Pick a route", "options": [{"label": "East"}, {"label": "West"}]
        }))
        .unwrap();
        let asked = fixture
            .state
            .run_write(async |w| ask_question(w, &fixture.agent, SPACE, input).await)
            .await
            .unwrap();
        Uuid::parse_str(&asked.request.details.id).unwrap()
    };
    let (first, second) = (ask().await, ask().await);
    let tenant_id = Uuid::parse_str(&fixture.person.tenant_id).unwrap();
    let person_id = Uuid::parse_str(fixture.person.person_id()).unwrap();
    let asks = [IdenticalQuestionAsk {
        request_id: second,
        person_id,
        tenant_id,
        earlier: vec![first],
    }];

    let matched = identical_questions_in(&fixture.database, &asks)
        .await
        .unwrap();

    assert_eq!(matched, HashSet::from([(second, person_id)]));
}

#[tokio::test]
async fn record_request_pickup_succeeds_when_sibling_pick_hold_is_due() {
    with_postgres(assert_pickup_with_due_sibling_pick).await;
    with_sqlite(async |fixture, _| assert_pickup_with_due_sibling_pick(fixture).await).await;
}

async fn assert_pickup_with_due_sibling_pick(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Deploy release").await;
    let held = question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question":"Choose route", "options":[{"label":"East"},{"label":"West"}], "task_id":task.task_id, "wait":true}),
    )
    .await
    .unwrap();
    let held_id = &held.request.details.id;
    let option = serde_json::to_value(held.request.details.words.as_ref().unwrap()).unwrap()
        ["options"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let approved = approval(fixture, &fixture.agent, &fixture.person, Some(&task))
        .await
        .unwrap();
    let approved_id = &approved.request.details.id;
    let web = browser(&fixture.person);
    fixture
        .state
        .run_write(async |write| {
            approve_request(write, &web, SPACE, approved_id, RequestApproval::default()).await
        })
        .await
        .unwrap();
    answer(fixture, &web, held_id, json!({"option":option,"hold":true}))
        .await
        .unwrap();
    backdate(fixture, held_id).await.unwrap();

    let pickup = fixture
        .state
        .run_write(async |write| record_request_pickup(write, &fixture.agent, approved_id).await)
        .await
        .unwrap();

    assert!(pickup.is_some());
}

#[tokio::test]
async fn withdrawn_request_stays_under_resolved_only_for_waited_on_person() {
    with_sqlite(async |fixture, _| withdrawn_under_resolved(fixture).await.unwrap()).await;
    with_postgres(async |fixture| withdrawn_under_resolved(fixture).await.unwrap()).await;
}

async fn withdrawn_under_resolved(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("Check invoice").await;
    let asked = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question":"Use net 30?", "task_id":task.task_id}),
    )
    .await?;
    let agent_id = fixture.agent.agent_id().unwrap().to_string();
    remove_agent(&fixture.state, &fixture.person, SPACE, &agent_id, true).await?;

    let for_bob = list_waiting_requests(
        &fixture.state,
        &bob,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    let resolved = for_bob.resolved.unwrap_or_default();
    let row = resolved
        .iter()
        .find(|item| item.request.id == asked.request.details.id)
        .context("withdrawn request should stay under Resolved for bob")?;
    assert_eq!(row.request.status, PersonRequestStatus::Withdrawn);
    assert!(row.decided_by.is_none());
    assert!(row.request.decisions.is_empty());
    assert!(row.request.reason.is_some());
    assert_eq!(for_bob.resolved_today_count, Some(0));

    let for_other = list_waiting_requests(
        &fixture.state,
        &fixture.person,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    assert!(
        for_other
            .resolved
            .unwrap_or_default()
            .iter()
            .all(|item| item.request.id != asked.request.details.id)
    );
    Ok(())
}

async fn approve_and_verify_non_party_resolution(
    fixture: &Fixture,
    bob: &Caller,
    request_id: &str,
) -> anyhow::Result<()> {
    fixture
        .state
        .run_write(async |write| {
            approve_request(
                write,
                &browser(bob),
                SPACE,
                request_id,
                RequestApproval::default(),
            )
            .await
        })
        .await?;
    let carol = person(fixture, "carol").await?;
    member(fixture, "carol", SpaceRole::Viewer).await?;
    let seen = read_person_request(&fixture.state, &carol, SPACE, request_id).await?;
    let res = seen
        .details
        .resolution
        .as_ref()
        .context("non-party should read approval resolution")?;
    anyhow::ensure!(res.by.is_some());
    anyhow::ensure!(!res.outcome.is_empty());
    Ok(())
}

async fn live_version_one_id(
    state: &LibraryState,
    reader: &Caller,
    file_id: &str,
) -> anyhow::Result<String> {
    let at = FileAt {
        space: SPACE,
        file: file_id,
    };
    let FileDetailBody::Live(detail) = read_space_file_detail(state, reader, at, None).await?
    else {
        anyhow::bail!("expected live file detail");
    };
    detail
        .versions
        .iter()
        .find_map(|version| match version {
            FileVersion::Live { id, number: 1, .. } => Some(id.clone()),
            _ => None,
        })
        .context("expected live version 1")
}

#[tokio::test]
async fn ask_approval_attaches_accessible_file_version() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let bob = person(fixture, "bob").await.unwrap();
        member(fixture, "bob", SpaceRole::Contributor)
            .await
            .unwrap();
        let task = fixture.task("Publish release notes").await;
        let file = uploaded_as(
            store,
            (&fixture.agent, SPACE),
            &task,
            "release-notes.md",
            b"# Release notes\nReady to publish.\n",
        )
        .await;
        let input: AskApproval = serde_json::from_value(json!({
            "to": bob.person_id,
            "action": "Publish release notes page",
            "values": [{"name": "Address", "value": "example.org/release"}],
            "file": {"id": file.file_id}
        }))
        .unwrap();
        let asked = fixture
            .state
            .run_write(async |write| ask_approval(write, &fixture.agent, SPACE, input).await)
            .await
            .unwrap();
        let words = match asked.request.details.words.as_ref().unwrap() {
            RequestWords::Approval(words) => words,
            other => panic!("expected approval words, got {other:?}"),
        };
        let attached = words.file.as_ref().expect("approval should include file");
        let live_v1 = live_version_one_id(&fixture.state, &bob, &file.file_id)
            .await
            .unwrap();
        assert_eq!(attached.id, file.file_id);
        assert_eq!(attached.version_number, 1);
        assert_eq!(attached.version_id, live_v1);
        assert_eq!(attached.name, "release-notes.md");
        assert_eq!(attached.file_kind.as_deref(), Some("markdown"));
    })
    .await;
}

#[tokio::test]
async fn approval_resolution_visible_to_non_party() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let bob = person(fixture, "bob").await.unwrap();
        member(fixture, "bob", SpaceRole::Contributor)
            .await
            .unwrap();
        let input: AskApproval = serde_json::from_value(json!({
            "to": bob.person_id,
            "action": "Publish release notes page"
        }))
        .unwrap();
        let asked = fixture
            .state
            .run_write(async |write| ask_approval(write, &fixture.agent, SPACE, input).await)
            .await
            .unwrap();
        approve_and_verify_non_party_resolution(fixture, &bob, &asked.request.details.id)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn ask_approval_rejects_file_from_other_org() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let other = other_tenant(fixture).await;
        let other_agent = fixture.agent_named(&other, "other-agent").await;
        let other_task = new_task(&fixture.state, &other_agent, "Other tenant notes").await;
        let other_file = uploaded_as(
            store,
            (&other_agent, SPACE),
            &other_task,
            "secret-notes.md",
            b"# Secret\nOwned by another organization.\n",
        )
        .await;
        let input: AskApproval = serde_json::from_value(json!({
            "to": fixture.person.person_id,
            "action": "Publish foreign file",
            "file": {"id": other_file.file_id}
        }))
        .unwrap();
        let err = fixture
            .state
            .run_write(async |write| ask_approval(write, &fixture.agent, SPACE, input).await)
            .await
            .unwrap_err();
        assert!(matches!(err, PersonRequestError::NotFound));
    })
    .await;
}

async fn assert_listed_approval_omits_file(
    denied: &LibraryState,
    reader: &Caller,
    request_id: &str,
) -> anyhow::Result<()> {
    let listed = list_person_requests(
        denied,
        reader,
        SPACE,
        page(),
        PersonRequestFilters::new(None, None)?,
    )
    .await?;
    let item = listed
        .items
        .iter()
        .find(|item| item.id == request_id)
        .context("reader can still list the request")?;
    let Some(RequestWords::Approval(words)) = item.words.as_ref() else {
        anyhow::bail!("expected approval words");
    };
    anyhow::ensure!(words.file.is_none());
    Ok(())
}

#[tokio::test]
async fn ask_approval_hides_file_when_get_file_is_denied() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let bob = person(fixture, "bob").await.unwrap();
        member(fixture, "bob", SpaceRole::Contributor)
            .await
            .unwrap();
        let task = fixture.task("Publish gated notes").await;
        let file = uploaded_as(
            store,
            (&fixture.agent, SPACE),
            &task,
            "gated-notes.md",
            b"# Gated\nRestricted file.\n",
        )
        .await;
        let denied = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseReadTarget {
                operation: "get_file",
                target: file.file_id.clone(),
                agent_only: false,
            })),
            ..Gates::default()
        });
        let input: AskApproval = serde_json::from_value(json!({
            "to": bob.person_id,
            "action": "Publish gated notes",
            "file": {"id": file.file_id}
        }))
        .unwrap();
        let err = denied
            .run_write(async |write| {
                ask_approval(write, &fixture.agent, SPACE, input.clone()).await
            })
            .await
            .unwrap_err();
        assert!(matches!(err, PersonRequestError::NotFound));
        let asked = fixture
            .state
            .run_write(async |write| ask_approval(write, &fixture.agent, SPACE, input).await)
            .await
            .unwrap();
        assert_listed_approval_omits_file(&denied, &bob, &asked.request.details.id)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn erased_held_pick_projects_open_before_settlement() {
    with_postgres(async |fixture| erased_held_pick_pre_job_reads(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| erased_held_pick_pre_job_reads(fixture).await.unwrap()).await;
}

async fn erased_held_pick_pre_job_reads(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let holder = browser(&fixture.person);
    let asked = hold_question(fixture, &holder).await?;
    let id = &asked.request.details.id;
    let task_id = serde_json::to_value(&asked.request)?["task"]["task_id"]
        .as_str()
        .context("task id")?
        .to_owned();
    let words = serde_json::to_value(asked.request.details.words.as_ref().unwrap())?;
    let option = words["options"][0]["id"].as_str().unwrap();
    answer(
        fixture,
        &holder,
        id,
        json!({"option": option, "hold": true}),
    )
    .await?;
    super::relays::erase_question_field(fixture, &fixture.state, id, "options.1.label").await;
    backdate(fixture, id).await?;

    let read = read_person_request(&fixture.state, &holder, SPACE, id).await?;
    assert_eq!(read.details.status, PersonRequestStatus::Pending);
    assert!(read.details.resolution.is_none());
    assert_eq!(read.details.hold.as_ref().unwrap().state, "taken_back");

    assert_erased_pre_job_lists(fixture, &holder, id).await?;
    let task =
        lorebay_core::read_task_by_id(&fixture.state, &fixture.agent, &task_id, None).await?;
    assert_eq!(task.task.state.as_str(), "waiting");
    Ok(())
}

async fn assert_erased_pre_job_lists(
    fixture: &Fixture,
    holder: &Caller,
    id: &str,
) -> anyhow::Result<()> {
    let waiting = list_waiting_requests(
        &fixture.state,
        holder,
        page(),
        WaitingRequestFilters::default(),
        Some("UTC"),
    )
    .await?;
    assert!(waiting.items.iter().any(|item| item.id == id));
    assert_eq!(waiting.head.as_ref().unwrap().total, 1);
    assert!(waiting.resolved.as_ref().is_none_or(Vec::is_empty));

    let list = |status| async move {
        list_person_requests(
            &fixture.state,
            holder,
            SPACE,
            page(),
            PersonRequestFilters::new(Some(status), None)?,
        )
        .await
    };
    let pending = list(PersonRequestStatus::Pending).await?;
    assert!(
        pending
            .items
            .iter()
            .any(|item| item.id == id && item.status == PersonRequestStatus::Pending)
    );
    assert!(list(PersonRequestStatus::Resolved).await?.items.is_empty());
    Ok(())
}
