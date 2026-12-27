use anyhow::Context;
use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Timelike, Utc};
use lorebay_core::{
    ActorChannel, AgentDeparture, AllowAll, ApproveRequestOutcome, AskApproval, AskQuestion,
    AskedRequest, Caller, CallerPolicy, CancelTaskInput, CreatedTask, DecidedRequest, Event,
    FeedFilters, FeedPosition, PageArgument, PageOptions, PersonRequest, PersonRequestError,
    PersonRequestFilters, PersonRequestStatus, PersonRequestTarget, Position, RequestAnswer,
    RequestApproval, RequestDecline, RequestNotificationFacts, RequestNotificationRead,
    SettleHeldDecisionsJob, SpaceRole, TargetKind, TaskCancelCode, TaskCancelReason, TaskChanges,
    TaskEnding, TaskFailureInput, TaskFinishInput, TaskOutlineContent, TaskOutlineInput,
    TaskResultDraft, TaskResultInput, WaitingRequestFilters, answer_request, approve_request,
    ask_approval, ask_question, cancel_task, change_task, decline_request, delete_task,
    finish_task, list_agent_waiting_requests, list_arrivals, list_feed, list_person_requests,
    list_waiting_requests, plan_task, read_agent_waiting, read_events, read_person_request,
    read_task_outline, record_pickup_if_needed, record_request_pickup, remove_agent,
    withdraw_person_request,
};
use lorebay_http::PageSizes;
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_types::Parts;
use sea_orm::{
    ConnectionTrait, TransactionTrait,
    sea_query::{Alias, Expr, ExprTrait, Query},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::catch_up::{index_change_at, request_event};
use super::super::declined_duplicates::RefuseReadTarget;
use super::super::helpers::{
    Fixture, Gates, SPACE, append, browser, change_space_member_role, new_task, notification_reads,
    page, target, title, wait_for_events, with_postgres, with_sqlite,
};
use super::writes::{member, person, proposal};
use crate::agent_file_stores::support::FixedClock;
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
async fn identical_questions_and_request_notifications_report_counts_and_closed() {
    with_postgres(check_identical_questions_and_notifications).await;
    with_sqlite(async |fixture, _| check_identical_questions_and_notifications(fixture).await)
        .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "dedup and notification reads must match the real question rows"
)]
async fn check_identical_questions_and_notifications(fixture: &Fixture) {
    fixture.space().await;
    let task = new_task(&fixture.state, &fixture.agent, "Choose route").await;
    let mut ids = Vec::new();
    for options in [
        ["East", "West"],
        ["East", "West"],
        ["North", "South"],
        ["East", "West"],
    ] {
        let options: Vec<_> = options.iter().map(|l| json!({"label": l})).collect();
        let body = json!({
            "to": fixture.person.person_id, "task_id": task.task_id,
            "question": "Pick a route", "options": options
        });
        let input: AskQuestion = serde_json::from_value(body).unwrap();
        let asked = fixture
            .state
            .run_write(async |w| ask_question(w, &fixture.agent, SPACE, input).await)
            .await
            .unwrap();
        ids.push(asked.request.details.id);
    }
    answer(
        fixture,
        &fixture.person,
        &ids[3],
        json!({"text": "East works"}),
    )
    .await
    .unwrap();
    let parsed = [0, 1, 2, 3].map(|i| Uuid::parse_str(&ids[i]).unwrap());
    assert_identical_question_reads(fixture, parsed).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "dedup and notification reads must match the real question rows"
)]
async fn assert_identical_question_reads(
    fixture: &Fixture,
    [first, second, different, answered]: [Uuid; 4],
) {
    use lorebay_core::{IdenticalQuestionAsk, RequestNotificationRead};
    use std::collections::HashSet;
    let tenant_id = Uuid::parse_str(&fixture.person.tenant_id).unwrap();
    let person_id = Uuid::parse_str(fixture.person.person_id()).unwrap();
    let asks = [second, different, answered].map(|request_id| IdenticalQuestionAsk {
        request_id,
        person_id,
        tenant_id,
        earlier: vec![first],
    });
    let matched = lorebay_core::identical_questions_in(&fixture.database, &asks)
        .await
        .unwrap();
    assert_eq!(matched, HashSet::from([(second, person_id)]));
    let read = notification_reads(
        fixture,
        (&AllowAll, &fixture.person),
        &[first, second, different, answered],
    )
    .await
    .unwrap();
    let count = |id| match read.get(&id) {
        Some(RequestNotificationRead::Open(facts)) => Some(facts.identical_open),
        _ => None,
    };
    assert_eq!(
        (count(first), count(second), count(different)),
        (Some(2), Some(2), Some(1))
    );
    assert_eq!(read.get(&answered), Some(&RequestNotificationRead::Closed));
}

#[tokio::test]
async fn read_task_outline_dates_answers_before_held_pick_settlement() {
    with_postgres(check_outline_answer_dates).await;
    with_sqlite(async |fixture, _| check_outline_answer_dates(fixture).await).await;
}

async fn check_outline_answer_dates(fixture: &Fixture) {
    fixture.space().await;
    let clock = Arc::new(FixedClock((Utc::now() - Duration::minutes(1)).into()));
    let state = fixture.state_with(Gates {
        clock: Some(clock),
        ..Gates::default()
    });
    let task = new_task(&state, &fixture.agent, "Choose a route").await;
    let input = |words| {
        serde_json::from_value::<AskQuestion>(json!({
            "to": fixture.person.person_id, "task_id": task.task_id, "question": words,
            "options": [{"label": "East"}, {"label": "West"}]
        }))
        .unwrap()
    };
    let asked = state
        .run_write(async |write| {
            ask_question(write, &fixture.agent, SPACE, input("Choose a route")).await
        })
        .await
        .unwrap();
    let later = state
        .run_write(async |write| {
            ask_question(write, &fixture.agent, SPACE, input("Another route?")).await
        })
        .await
        .unwrap();
    append(&state, &fixture.agent, &task, "Choose now").await;

    let holder = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let id = &asked.request.details.id;
    let words = serde_json::to_value(asked.request.details.words.unwrap()).unwrap();
    answer(
        fixture,
        &holder,
        id,
        json!({"option":words["options"][0]["id"],"hold":true}),
    )
    .await
    .unwrap();
    let deadline = backdate(fixture, id).await.unwrap();
    let withdrawn = &later.request.details.id;
    fixture
        .state
        .run_write(async |write| {
            withdraw_person_request(
                write,
                &fixture.agent,
                PersonRequestTarget::Id(withdrawn),
                None,
            )
            .await
        })
        .await
        .unwrap();
    assert_outline_answers(fixture, &task, id, withdrawn, deadline).await;
}

async fn assert_outline_answers(
    fixture: &Fixture,
    task: &CreatedTask,
    held: &str,
    withdrawn: &str,
    deadline: DateTime<Utc>,
) {
    let input = TaskOutlineInput::builder()
        .chapter(PageArgument::Json(json!(2)))
        .build();
    let chapter = read_task_outline(&fixture.state, &fixture.person, SPACE, &task.key, input)
        .await
        .unwrap();
    let answer = chapter.objects.iter().find(|row| row.id == held).unwrap();
    assert_eq!(answer.at, deadline.timestamp_millis());
    assert!(
        matches!(&answer.content, TaskOutlineContent::Outcome(record)
        if record.decided_at == Some(deadline.timestamp_millis()) && record.details.resolution.is_some())
    );
    let withdrawal = read_person_request(&fixture.state, &fixture.person, SPACE, withdrawn)
        .await
        .unwrap();
    assert!(withdrawal.decided_by.is_some());
    assert!(chapter.objects.iter().any(|row| row.id == withdrawn
        && matches!(&row.content, TaskOutlineContent::Outcome(record) if record.decided_by == withdrawal.decided_by)));
}

#[tokio::test]
async fn ask_question_and_approval_preserve_words_and_enforce_asking_roles() {
    with_postgres(async |fixture| asking(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| asking(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn answer_and_approval_bind_first_decision_and_stale_task_result() {
    with_postgres(async |fixture| decisions_and_stale(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| decisions_and_stale(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn held_pick_supports_undo_beating_and_expired_read_settlement() {
    with_postgres(async |fixture| held_picks(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| held_picks(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn held_pick_settles_before_departure_passing_and_stale_result() {
    with_postgres(async |fixture| hold_lifecycle(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| hold_lifecycle(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn ending_task_withdraws_open_questions_and_approvals() {
    with_postgres(async |fixture| ending_task(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| ending_task(fixture).await.unwrap()).await;
}

#[expect(
    clippy::too_many_lines,
    reason = "ending held work verifies withdrawal, receipts, Knowledge survival and events"
)]
async fn ending_task(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    for state in [
        lorebay_core::TaskState::Done,
        lorebay_core::TaskState::Failed,
        lorebay_core::TaskState::Canceled,
    ] {
        let task = fixture.task("End waiting work").await;
        let q = question(fixture, &fixture.agent, &fixture.person, json!({"question":"Which route?","task_id":task.task_id,"wait":true,"options":[{"label":"East"}]})).await?;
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
                    super::writes::create(&format!("Knowledge {}", state.as_str()))?,
                )
                .await
            })
            .await?;
        assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
        let holder = Caller {
            channel: Some(ActorChannel::Web),
            ..fixture.person.clone()
        };
        let option = serde_json::to_value(q.request.details.words.as_ref().unwrap())?["options"][0]
            ["id"]
            .clone();
        answer(
            fixture,
            &holder,
            &q.request.details.id,
            json!({"option":option,"hold":true}),
        )
        .await?;
        let changed = fixture
            .state
            .run_write(async |write| match state {
                lorebay_core::TaskState::Done => {
                    finish_task(
                        write,
                        &fixture.agent,
                        target(&task),
                        TaskFinishInput {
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
                        },
                    )
                    .await
                }
                lorebay_core::TaskState::Failed => {
                    finish_task(
                        write,
                        &fixture.agent,
                        target(&task),
                        TaskFinishInput {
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
                        },
                    )
                    .await
                }
                _ => {
                    cancel_task(
                        write,
                        &fixture.agent,
                        target(&task),
                        CancelTaskInput {
                            reason: TaskCancelReason::Agent {
                                code: TaskCancelCode::Stopped,
                                words: "Stopped".to_owned().try_into().unwrap(),
                                of: None,
                            },
                            side_effects: None,
                            confirm: true,
                        },
                    )
                    .await
                }
            })
            .await?;
        assert_eq!(changed.read.task.state, state);
        if state == lorebay_core::TaskState::Done {
            assert_done_task_requests(fixture, &changed, (&q, &linked, &approval)).await?;
            continue;
        }
        assert!(changed.read.waiting_requests.is_empty());
        for id in [
            &q.request.details.id,
            &approval.request.details.id,
            &linked.request.details.id,
        ] {
            let read = read_person_request(&fixture.state, &fixture.person, SPACE, id).await?;
            assert_eq!(read.details.status, PersonRequestStatus::Withdrawn);
            assert_eq!(read.details.cause.as_deref(), Some("task_ended"));
            assert!(read.details.waits_on.is_none());
            let events = wait_for_events(&fixture.database, 1, |event| {
                event.kind == "request.withdrawn"
                    && event
                        .refs
                        .record
                        .as_ref()
                        .is_some_and(|record| record.id.to_string() == *id)
            })
            .await?;
            let event = events
                .iter()
                .find(|event| {
                    event.kind == "request.withdrawn"
                        && event
                            .refs
                            .record
                            .as_ref()
                            .is_some_and(|record| record.id.to_string() == *id)
                })
                .unwrap();
            assert!(event.recipients.is_empty());
            assert_eq!(
                event.states.as_ref().unwrap().before.as_deref(),
                Some("pending")
            );
            assert_eq!(
                event.states.as_ref().unwrap().after.as_deref(),
                Some("withdrawn")
            );
        }
        assert_eq!(
            read_person_request(
                &fixture.state,
                &fixture.person,
                SPACE,
                &q.request.details.id
            )
            .await?
            .details
            .hold
            .unwrap()
            .state,
            "taken_back"
        );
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
            PageOptions::new(None, None, PageSizes::default())?,
            WaitingRequestFilters::default(),
            None,
        )
        .await?;
        assert!(
            waiting
                .items
                .iter()
                .all(|request| request.id != q.request.details.id
                    && request.id != approval.request.details.id)
        );
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "the asking contract includes exact words, holding requests and bulk task readback"
)]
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
    nonholding_asks(fixture, &bob).await?;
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
    asking_refusals(fixture, &bob).await
}

#[expect(
    clippy::too_many_lines,
    reason = "the holder matrix covers other callers and unheld tasks"
)]
async fn nonholding_asks(fixture: &Fixture, bob: &Caller) -> anyhow::Result<()> {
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
            bob,
            json!({"question":"Which route?", "task_id":task.task_id, "wait":wait}),
        )
        .await?;
        assert!(!asked.request.details.blocking);
        assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    }
    let asked = approval(fixture, &other, bob, Some(&task)).await?;
    assert!(!asked.request.details.blocking);
    for state in [
        lorebay_core::TaskState::Done,
        lorebay_core::TaskState::Planned,
    ] {
        if state == lorebay_core::TaskState::Done {
            fixture
                .state
                .run_write(async |write| {
                    finish_task(
                        write,
                        &fixture.agent,
                        target(&task),
                        TaskFinishInput {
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
                        },
                    )
                    .await
                })
                .await?;
        } else {
            let parent = fixture.task("Planning work").await;
            let released = fixture
                .state
                .run_write(async |write| {
                    plan_task(
                        write,
                        &fixture.agent,
                        SPACE,
                        parent.task_id.expose(),
                        title("Unheld task"),
                    )
                    .await
                })
                .await?;
            let asked = approval(fixture, &fixture.agent, bob, Some(&released)).await?;
            assert!(!asked.request.details.blocking);
            let q = question(
                fixture,
                &fixture.agent,
                bob,
                json!({"question":"Later?", "task_id":released.task_id,"wait":true}),
            )
            .await?;
            assert!(!q.request.details.blocking);
            assert_eq!(fixture.read(&released).await.task.state.as_str(), "planned");
            continue;
        }
        let asked = approval(fixture, &fixture.agent, bob, Some(&task)).await?;
        assert!(!asked.request.details.blocking);
        let q = question(
            fixture,
            &fixture.agent,
            bob,
            json!({"question":"Later?", "task_id":task.task_id,"wait":true}),
        )
        .await?;
        assert!(!q.request.details.blocking);
        assert_eq!(fixture.read(&task).await.task.state.as_str(), "done");
    }
    Ok(())
}

async fn asking_refusals(fixture: &Fixture, bob: &Caller) -> anyhow::Result<()> {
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
    let error = question(fixture, &viewer, bob, json!({"question":"A question"}))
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
        let error = question(fixture, &fixture.agent, bob, body)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "validation.failed");
        assert!(error.to_string().contains(expected), "{error}");
    }
    let error = approval(fixture, &fixture.person, bob, None)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "task.agent_only");
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one request lifecycle includes its required refusals and readback"
)]
async fn decisions_and_stale(fixture: &Fixture) -> anyhow::Result<()> {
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
    let picked = words["options"][0]["id"].as_str().unwrap();
    let picked = json!({"option":picked});
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
    let first = answer(fixture, &bob, &id, picked.clone()).await?;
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
    let repeated = answer(fixture, &bob, &id, picked).await?;
    let mut first_json = serde_json::to_value(first.request)?;
    let repeated_json = serde_json::to_value(repeated.request)?;
    assert_eq!(first_json["task"]["state"], "waiting");
    assert_eq!(repeated_json["task"]["state"], "working");
    first_json["task"]["state"] = repeated_json["task"]["state"].clone();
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
    let first_read = read_person_request(&fixture.state, &fixture.agent, SPACE, &id).await?;
    assert!(
        first_read
            .details
            .receipts
            .as_ref()
            .unwrap()
            .picked_up_at
            .is_none()
    );
    let other_pickup = fixture
        .state
        .run_write(async |write| record_request_pickup(write, &bob, &id).await)
        .await?;
    assert!(other_pickup.is_none());
    assert!(
        read_person_request(&fixture.state, &fixture.agent, SPACE, &id)
            .await?
            .details
            .receipts
            .unwrap()
            .picked_up_at
            .is_none()
    );
    let pickup = fixture
        .state
        .run_write(async |write| record_request_pickup(write, &fixture.agent, &id).await)
        .await?;
    let again = fixture
        .state
        .run_write(async |write| record_request_pickup(write, &fixture.agent, &id).await)
        .await?;
    assert!(pickup.is_some());
    assert_eq!(pickup, again);
    fixture
        .state
        .run_write(async |write| record_request_pickup(write, &bob, &id).await)
        .await?;
    assert_eq!(
        read_person_request(&fixture.state, &fixture.agent, SPACE, &id)
            .await?
            .details
            .receipts
            .unwrap()
            .picked_up_at,
        pickup
    );
    decision_refusals(fixture, &bob).await?;
    approval_decisions(fixture, &bob).await?;
    stale_requests(fixture, &bob).await?;
    let events = resolved_request_events(fixture, &id).await?;
    assert_routing_and_decision(
        &events,
        (&id, "question", true),
        (&fixture.agent, &bob),
        Some(task.task_id.expose()),
    )?;
    assert!(events.iter().all(|event| event.kind != "request.picked_up"));
    viewer_pickup(fixture, &bob).await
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

async fn viewer_pickup(fixture: &Fixture, sponsor: &Caller) -> anyhow::Result<()> {
    let agent = fixture.agent_named(sponsor, "Reader").await;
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

async fn decision_refusals(fixture: &Fixture, bob: &Caller) -> anyhow::Result<()> {
    let asked = question(
        fixture,
        &fixture.agent,
        bob,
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
            approve_request(write, bob, SPACE, id, RequestApproval::default()).await
        })
        .await
        .unwrap_err();
    assert_eq!(wrong_kind.code(), "validation.failed");
    assert!(wrong_kind.to_string().contains("answer_request"));
    for text in ["\u{200b}".into(), "x".repeat(20_001)] {
        let error = answer(fixture, bob, id, json!({"text":text}))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "validation.failed");
    }
    let written = answer(fixture, bob, id, json!({"text":"x".repeat(20_000)})).await?;
    assert_eq!(
        written.request.details.resolution.unwrap().outcome.len(),
        20_000
    );
    Ok(())
}

async fn approval_decisions(fixture: &Fixture, bob: &Caller) -> anyhow::Result<()> {
    let task = fixture.task("Approval decisions").await;
    let one = approval(fixture, &fixture.agent, bob, Some(&task)).await?;
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
    let ApproveRequestOutcome::Done(approved) = fixture
        .state
        .run_write(async |write| {
            approve_request(
                write,
                &browser(bob),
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
        (&fixture.agent, bob),
        Some(task.task_id.expose()),
    )?;
    for reason in [None, Some("Keep it paused".into())] {
        let asked = approval(fixture, &fixture.agent, bob, Some(&task)).await?;
        assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
        let declined = fixture
            .state
            .run_write(async |write| {
                decline_request(
                    write,
                    bob,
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

#[expect(
    clippy::too_many_lines,
    reason = "one request lifecycle includes its required refusals and readback"
)]
async fn stale_requests(fixture: &Fixture, bob: &Caller) -> anyhow::Result<()> {
    let task = fixture.task("New result").await;
    let q = question(
        fixture,
        &fixture.agent,
        bob,
        json!({"question":"Which result?", "task_id":task.task_id, "wait":true}),
    )
    .await?;
    change_result(fixture, &task, "First result").await?;
    assert_eq!(
        read_person_request(&fixture.state, bob, SPACE, &q.request.details.id)
            .await?
            .details
            .status,
        PersonRequestStatus::Pending
    );
    let a = approval(fixture, &fixture.agent, bob, Some(&task)).await?;
    let knowledge = proposal(fixture, &fixture.person, "Knowledge remains open").await?;
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
    change_result(fixture, &task, "Newer result").await?;
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    assert!(fixture.read(&task).await.waiting_requests.is_empty());
    for id in [&q.request.details.id, &a.request.details.id] {
        let read = read_person_request(&fixture.state, bob, SPACE, id).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Stale);
        assert!(read.details.resolution.is_none());
        assert!(read.details.decisions.is_empty());
    }
    let error = answer(fixture, bob, &q.request.details.id, json!({"text":"Late"}))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.already_stale");
    assert!(error.to_string().contains("result is at v2"));
    let error = fixture
        .state
        .run_write(async |write| {
            approve_request(
                write,
                bob,
                SPACE,
                &a.request.details.id,
                RequestApproval::default(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.already_stale");
    assert_eq!(
        read_person_request(
            &fixture.state,
            bob,
            SPACE,
            &knowledge.person_request.details.id
        )
        .await?
        .details
        .status,
        PersonRequestStatus::Pending
    );
    let newer = question(
        fixture,
        &fixture.agent,
        bob,
        json!({"question":"Newer version?", "task_id":task.task_id}),
    )
    .await?;
    let error = answer(
        fixture,
        bob,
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
            .run_write(async |write| {
                withdraw_person_request(write, &fixture.agent, PersonRequestTarget::Id(id), None)
                    .await
            })
            .await?;
        assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one held-pick lifecycle checks undo, withdrawal and settlement together"
)]
async fn held_picks(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    task_waits_for_last_blocker(fixture).await?;
    let holder = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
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
        PageOptions::new(None, None, PageSizes::default())?,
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
    assert_eq!(error.code(), "validation.failed");
    let scope = lorebay_core::SpaceHoldScope::Tenant;
    hold_for_review(&fixture.state, &holder.tenant_id, scope).await?;
    assert_eq!(
        answer(fixture, &holder, id, json!({"undo":true}))
            .await
            .unwrap_err()
            .code(),
        "space.held"
    );
    lorebay_core::change_space_hold(&fixture.state, &holder.tenant_id, scope, None).await?;
    let undone = answer(fixture, &holder, id, json!({"undo":true})).await?;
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
    answer(fixture, &holder, id, json!({"option":option,"hold":true})).await?;
    let beaten = answer(
        fixture,
        &fixture.person,
        id,
        json!({"text":"Immediate choice"}),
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
    let withdrawn = hold_question(fixture, &holder).await?;
    let withdrawn_id = &withdrawn.request.details.id;
    let withdrawn_task = serde_json::to_value(&withdrawn.request)?["task"]["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        lorebay_core::read_task_by_id(&fixture.state, &fixture.agent, &withdrawn_task, None)
            .await?
            .task
            .state
            .as_str(),
        "waiting"
    );
    let words = serde_json::to_value(withdrawn.request.details.words.as_ref().unwrap())?;
    answer(
        fixture,
        &holder,
        withdrawn_id,
        json!({"option":words["options"][0]["id"],"hold":true}),
    )
    .await?;
    let withdrawn = fixture
        .state
        .run_write(async |write| {
            withdraw_person_request(
                write,
                &fixture.agent,
                PersonRequestTarget::Id(withdrawn_id),
                None,
            )
            .await
        })
        .await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        read_person_request(&fixture.state, &holder, SPACE, withdrawn_id)
            .await?
            .details
            .hold
            .unwrap()
            .state,
        "taken_back"
    );
    assert_eq!(
        lorebay_core::read_task_by_id(&fixture.state, &fixture.agent, &withdrawn_task, None)
            .await?
            .task
            .state
            .as_str(),
        "working"
    );
    backdate(fixture, withdrawn_id).await?;
    expired_hold(fixture, &holder).await?;
    assert!(request_events(fixture).await?.iter().all(|event| {
        event.kind != "request.resolved"
            || event
                .refs
                .record
                .as_ref()
                .is_none_or(|record| record.id.to_string() != *withdrawn_id)
    }));
    let beaten = hold.beaten_by.unwrap();
    assert_eq!(beaten.channel, "CLI");
    assert_eq!(beaten.channel_code.as_deref(), Some("cli_sign_in"));
    assert!(beaten.channel_values.is_empty());
    Ok(())
}

async fn expired_hold(fixture: &Fixture, holder: &Caller) -> anyhow::Result<()> {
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

#[expect(
    clippy::too_many_lines,
    reason = "one request lifecycle includes its required refusals and readback"
)]
async fn hold_lifecycle(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let agent = fixture.agent_named(&bob, "Bob's agent").await;
    let holder = Caller {
        channel: Some(ActorChannel::Web),
        ..bob.clone()
    };
    let q = question(
        fixture,
        &agent,
        &bob,
        json!({"question":"Which route?", "options":[{"label":"East"}]}),
    )
    .await?;
    let id = &q.request.details.id;
    let words = serde_json::to_value(q.request.details.words.as_ref().unwrap())?;
    let option = words["options"][0]["id"].as_str().unwrap();
    answer(fixture, &holder, id, json!({"option":option,"hold":true})).await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    assert_eq!(
        read_person_request(&fixture.state, &bob, SPACE, id)
            .await?
            .details
            .waits_on
            .unwrap()
            .id,
        bob.person_id
    );
    let other = question(
        fixture,
        &fixture.agent,
        &bob,
        json!({"question":"Other sponsor's request", "options":[{"label":"East"}]}),
    )
    .await?;
    let words = serde_json::to_value(other.request.details.words.as_ref().unwrap())?;
    let other_option = words["options"][0]["id"].as_str().unwrap();
    answer(
        fixture,
        &holder,
        &other.request.details.id,
        json!({"option":other_option,"hold":true}),
    )
    .await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Viewer,
    )
    .await?;
    let withdrawn = read_person_request(&fixture.state, &bob, SPACE, id).await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(withdrawn.details.hold.as_ref().unwrap().state, "taken_back");
    let passed =
        read_person_request(&fixture.state, &bob, SPACE, &other.request.details.id).await?;
    assert_eq!(
        passed.details.waits_on.unwrap().id,
        fixture.person.person_id
    );
    assert_eq!(passed.details.hold.as_ref().unwrap().state, "taken_back");
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    let task = fixture.task("Eligibility settlement").await;
    let ask = question(fixture,&fixture.agent,&bob,json!({"question":"Proceed?","task_id":task.task_id,"wait":true,"options":[{"label":"Yes"}]})).await?;
    let words = serde_json::to_value(ask.request.details.words.as_ref().unwrap())?;
    answer(
        fixture,
        &holder,
        &ask.request.details.id,
        json!({"option":words["options"][0]["id"],"hold":true}),
    )
    .await?;
    let deadline = backdate(fixture, &ask.request.details.id).await?;
    let lease_start = deadline + pick_clock_offset(fixture, &ask.request.details.id).await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Viewer,
    )
    .await?;
    let task_read = fixture.read(&task).await.task;
    assert_eq!(task_read.state, lorebay_core::TaskState::Working);
    assert_eq!(task_read.state_changed_at, deadline.timestamp_millis());
    assert_eq!(
        task_read.claim.unwrap().lapses_at,
        lease_start.timestamp_millis() + 1_800_000
    );
    let events = wait_for_events(&fixture.database, 1, |e| {
        e.kind == "task.changed"
            && e.refs.record.as_ref().and_then(|r| r.key.as_deref()) == Some(task.key.as_str())
            && e.states.as_ref().and_then(|s| s.after.as_deref()) == Some("working")
    })
    .await?;
    assert!(events.iter().any(|e| e.kind == "task.changed"
        && e.refs.record.as_ref().and_then(|r| r.key.as_deref()) == Some(task.key.as_str())
        && e.states.as_ref().and_then(|s| s.after.as_deref()) == Some("working")));
    stale_hold(fixture, false).await?;
    stale_hold(fixture, true).await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    due_hold_at_org_departure(fixture, &holder).await
}

async fn due_hold_at_org_departure(fixture: &Fixture, holder: &Caller) -> anyhow::Result<()> {
    let question = question(
        fixture,
        &fixture.agent,
        holder,
        json!({"question":"Keep this answer?", "options":[{"label":"Yes"}]}),
    )
    .await?;
    let id = &question.request.details.id;
    let words = serde_json::to_value(question.request.details.words)?;
    let input = serde_json::from_value(json!({"option":words["options"][0]["id"],"hold":true}))?;
    let time = Utc::now();
    let state = fixture.state_with(Gates {
        clock: Some(Arc::new(StepClock::at((time + Duration::hours(1)).into()))),
        ..Default::default()
    });
    state
        .run_write(async |w| answer_request(w, holder, SPACE, id, input).await)
        .await?;
    set_pick_deadline(fixture, id, time + Duration::minutes(30)).await?;
    assert_eq!(org_departure_handoffs(fixture, &state, holder).await?, 1);
    let deadline = backdate(fixture, id).await?;
    assert_eq!(org_departure_handoffs(fixture, &state, holder).await?, 0);
    state
        .run_write(async |w| {
            lorebay_core::remove_person(w, &holder.tenant_id, &holder.person_id).await
        })
        .await?;
    let resolved = read_person_request(&state, &fixture.person, SPACE, id).await?;
    assert_eq!(resolved.details.status, PersonRequestStatus::Resolved);
    let resolution = resolved
        .details
        .resolution
        .context("resolved held answer")?;
    assert_eq!(resolution.resolved_at.0, deadline);
    Ok(())
}

async fn org_departure_handoffs(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
    holder: &Caller,
) -> anyhow::Result<u64> {
    let transaction = lorebay_database::begin_read(&fixture.database).await?;
    let preview = lorebay_core::preview_person_departure(
        state,
        &transaction,
        &fixture.person,
        &holder.person_id,
    )
    .await?;
    transaction.commit().await?;
    Ok(preview.passing_requests.iter().map(|row| row.count).sum())
}

async fn stale_hold(fixture: &Fixture, expired: bool) -> anyhow::Result<()> {
    let task = fixture.task("Hold result binding").await;
    change_result(fixture, &task, "Initial result").await?;
    let holder = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let q = question(
        fixture,
        &fixture.agent,
        &holder,
        json!({"question":"Ship?", "options":[{"label":"Yes"}], "task_id":task.task_id}),
    )
    .await?;
    let words = serde_json::to_value(q.request.details.words.as_ref().unwrap())?;
    let option = words["options"][0]["id"].as_str().unwrap();
    answer(
        fixture,
        &holder,
        &q.request.details.id,
        json!({"option":option,"hold":true}),
    )
    .await?;
    if expired {
        backdate(fixture, &q.request.details.id).await?;
    }
    change_result(fixture, &task, "Changed result").await?;
    let read = read_person_request(&fixture.state, &holder, SPACE, &q.request.details.id).await?;
    assert_eq!(
        read.details.status,
        if expired {
            PersonRequestStatus::Resolved
        } else {
            PersonRequestStatus::Stale
        }
    );
    assert_eq!(
        read.details.hold.as_ref().unwrap().state,
        if expired { "settled" } else { "taken_back" }
    );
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

#[tokio::test]
async fn answer_request_says_where_approval_is_approved_when_agent_sends_no_quote() {
    with_postgres(async |fixture| answers_approval(fixture).await).await;
    with_sqlite(async |fixture, _| answers_approval(fixture).await).await;
}

async fn answers_approval(fixture: &Fixture) {
    fixture.space().await;
    let asked = approval(fixture, &fixture.agent, &fixture.person, None).await;
    let id = asked.unwrap().request.details.id;
    let sent = json!({"text":"Yes"});
    let error = answer(fixture, &fixture.agent, &id, sent)
        .await
        .unwrap_err();
    let error = error.to_string();
    assert!(error.contains("This is an Approval"), "{error}");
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

#[tokio::test]
async fn held_requests_settle_before_agent_departure_and_withdraw_live_picks() {
    with_postgres(async |fixture| depart_held(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| depart_held(fixture).await.unwrap()).await;
}

async fn depart_held(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let holder = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let expired = hold_question(fixture, &holder).await?;
    let live = hold_question(fixture, &holder).await?;
    for asked in [&expired, &live] {
        let words = serde_json::to_value(asked.request.details.words.as_ref().unwrap())?;
        let option = &words["options"][0]["id"];
        answer(
            fixture,
            &holder,
            &asked.request.details.id,
            json!({"option":option,"hold":true}),
        )
        .await?;
    }
    let deadline = backdate(fixture, &expired.request.details.id).await?;
    let preview = preview_held_departure(fixture, &live).await?;
    let agent = fixture.agent.agent()?;
    let removed = remove_agent(&fixture.state, &fixture.person, SPACE, agent, true).await?;
    let expired_read =
        read_person_request(&fixture.state, &holder, SPACE, &expired.request.details.id).await?;
    assert_eq!(expired_read.details.status, PersonRequestStatus::Resolved);
    assert_eq!(
        expired_read
            .details
            .resolution
            .as_ref()
            .unwrap()
            .resolved_at,
        lorebay_http::ApiTime(deadline)
    );
    let live_read =
        read_person_request(&fixture.state, &holder, SPACE, &live.request.details.id).await?;
    assert_eq!(live_read.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(live_read.details.hold.as_ref().unwrap().state, "taken_back");
    let error = answer(
        fixture,
        &holder,
        &live.request.details.id,
        json!({"text":"Late answer"}),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "request.already_withdrawn");
    assert_eq!(removed.effects.requests, 1);
    assert_eq!(
        removed.effects.withdrawn_request_keys,
        preview.withdrawn_request_keys
    );
    Ok(())
}

async fn preview_held_departure(
    fixture: &Fixture,
    live: &AskedRequest,
) -> anyhow::Result<AgentDeparture> {
    let preview = remove_agent(
        &fixture.state,
        &fixture.person,
        SPACE,
        fixture.agent.agent()?,
        false,
    )
    .await?;
    let transaction = fixture.database.begin().await?;
    let sponsor = lorebay_core::preview_sponsored_agent_departure(
        &transaction,
        &fixture.person.tenant_id,
        fixture.person.person_id(),
        (None, lorebay_core::AgentMembershipEffect::Remove),
    )
    .await?;
    transaction.rollback().await?;
    assert_eq!(preview.effects.requests, 1);
    assert_eq!(sponsor.requests, 1);
    assert_eq!(
        preview.effects.withdrawn_request_keys,
        sponsor.withdrawn_request_keys
    );
    assert_eq!(
        Some(preview.effects.withdrawn_request_keys[0].key.as_str()),
        live.request.details.key.as_deref()
    );
    Ok(preview.effects)
}

#[expect(
    clippy::too_many_lines,
    reason = "one blocker lifecycle keeps undo, overlap and late settlement in their actual order"
)]
async fn task_waits_for_last_blocker(fixture: &Fixture) -> anyhow::Result<()> {
    let task = fixture.task("Overlapping blockers").await;
    let holder = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let body = json!({"question":"Choose route", "task_id":task.task_id, "wait":true, "options":[{"label":"East"},{"label":"West"}]});
    let first = question(fixture, &fixture.agent, &holder, body.clone()).await?;
    let second = question(fixture, &fixture.agent, &holder, body.clone()).await?;
    let other = fixture.agent_named(&fixture.agent, "Other asker").await;
    let unrelated = question(fixture, &other, &holder, body).await?;
    let waiting = fixture.read(&task).await.task;
    assert_eq!(waiting.state, lorebay_core::TaskState::Waiting);
    assert!(waiting.claim.is_none() && waiting.flags.is_empty());
    let refused = fixture
        .state
        .run_write(async |w| {
            change_task(
                w,
                &fixture.agent,
                target(&task),
                TaskChanges::builder()
                    .title(None)
                    .state(Some(lorebay_core::TaskState::Working))
                    .result(None)
                    .build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.state_invalid");
    let words = serde_json::to_value(first.request.details.words.as_ref().unwrap())?;
    let id = &first.request.details.id;
    let pick = json!({"option":words["options"][0]["id"],"hold":true});
    answer(fixture, &holder, id, pick.clone()).await?;
    answer(fixture, &holder, id, json!({"undo":true})).await?;
    let skewed = fixture.state_with(Gates {
        clock: Some(Arc::new(StepClock::at(
            (Utc::now() + Duration::minutes(1)).into(),
        ))),
        ..Default::default()
    });
    let pick_input = serde_json::from_value(pick)?;
    let held = skewed
        .run_write(async |w| answer_request(w, &holder, SPACE, id, pick_input).await)
        .await?;
    let undo_deadline = held.request.details.hold.context("held answer")?.deadline.0;
    let second_clock = undo_deadline + Duration::seconds(10);
    let resolve_second = fixture.state_with(Gates {
        clock: Some(Arc::new(StepClock::at(second_clock.into()))),
        ..Default::default()
    });
    let second_input = serde_json::from_value(json!({"text":"Proceed"}))?;
    resolve_second
        .run_write(async |w| {
            answer_request(w, &holder, SPACE, &second.request.details.id, second_input).await
        })
        .await?;
    assert_eq!(
        fixture.read(&task).await.task.state,
        lorebay_core::TaskState::Waiting
    );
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
    {
        let committed = waiting_reads.lock().unwrap();
        assert_eq!(committed.len(), 1);
        assert!(committed[0].is_empty());
    }
    let reads = super::super::helpers::Records::default();
    let renew_at = undo_deadline + Duration::seconds(80);
    let delayed = fixture.state_with(Gates {
        records: Some(reads.clone()),
        clock: Some(Arc::new(StepClock::at(renew_at.into()))),
        ..Default::default()
    });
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
    let space_scope = lorebay_core::SpaceHoldScope::Tenant;
    let hold_clock = Arc::new(StepClock::at(renew_at.into()));
    let holding = fixture.state_with(Gates {
        clock: Some(hold_clock.clone()),
        ..Default::default()
    });
    hold_for_review(&holding, &holder.tenant_id, space_scope).await?;
    hold_clock.advance(3600);
    let lift = lorebay_types::unix_millis(lorebay_types::Clock::now(hold_clock.as_ref()))?;
    lorebay_core::change_space_hold(&holding, &holder.tenant_id, space_scope, None).await?;
    let lapse_at = DateTime::from_timestamp_millis(lift).unwrap() + Duration::minutes(30);
    let delayed = fixture.state_with(Gates {
        records: Some(reads.clone()),
        clock: Some(hold_clock.clone()),
        task_timers: Some(lorebay_core::TaskSettings {
            claim_lease: StdDuration::from_secs(5),
            quiet: StdDuration::from_secs(2),
            quiet_early: StdDuration::from_secs(2),
            ..Default::default()
        }),
        ..Default::default()
    });
    hold_clock.advance(1);
    let claim =
        lorebay_core::read_task_by_id(&delayed, &fixture.person, task.task_id.expose(), None)
            .await?
            .task
            .claim
            .context("lifted claim")?;
    assert!(!claim.lapsed);
    assert_eq!(claim.lapses_at, lapse_at.timestamp_millis());
    hold_clock.advance(1800);
    let renew_at = lapse_at + Duration::seconds(1);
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
    let jobs = settlement_job_with(fixture, delayed).await?;
    resolved_request_events(fixture, id).await?;
    jobs.stop().await;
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

#[tokio::test]
async fn list_feed_drops_blocking_when_held_pick_expires() {
    with_postgres(assert_feed_drops_blocking).await;
    with_sqlite(async |fixture, _| assert_feed_drops_blocking(fixture).await).await;
}

async fn assert_feed_drops_blocking(fixture: &Fixture) {
    fixture.space().await;
    let holder = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let asked = hold_question(fixture, &holder).await.unwrap();
    let id = &asked.request.details.id;
    let words = serde_json::to_value(asked.request.details.words.as_ref().unwrap()).unwrap();
    let option = words["options"][0]["id"].as_str().unwrap();
    answer(
        fixture,
        &holder,
        id,
        json!({"option": option, "hold": true}),
    )
    .await
    .unwrap();
    set_pick_deadline(fixture, id, Utc::now() + Duration::hours(1))
        .await
        .unwrap();
    let asked_event = request_event(fixture, id, "request.created").await;
    index_change_at(fixture, &asked_event, asked_event.occurred_at)
        .await
        .unwrap();

    let read_state = || async {
        let req = read_person_request(&fixture.state, &holder, SPACE, id)
            .await
            .unwrap();
        let page = list_feed(
            &fixture.state,
            &holder,
            "team",
            FeedFilters::default(),
            FeedPosition::default(),
        )
        .await
        .unwrap();
        (req.details.blocking, page.items[0].lines.clone())
    };
    let (blocking, lines) = read_state().await;
    assert!(blocking);
    assert!(lines[0].text.contains("Blocking"));

    backdate(fixture, id).await.unwrap();
    let (blocking, lines) = read_state().await;
    assert!(!blocking);
    assert_eq!(lines.len(), 1);
    assert!(!lines[0].text.contains("Blocking"));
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
async fn task_read_lists_non_blocking_questions_after_blocking() {
    with_postgres(async |fixture| task_read_order(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| task_read_order(fixture).await.unwrap()).await;
}

async fn task_read_order(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let task = fixture.task("Check deposit and staffing").await;
    let q = question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question":"Deposit amount?","task_id":task.task_id}),
    )
    .await?;
    let working = fixture.read(&task).await;
    assert_eq!(working.task.state, lorebay_core::TaskState::Working);
    assert_eq!(working.waiting_requests.len(), 1);
    assert_eq!(
        working.waiting_requests[0].expect_full().id,
        q.request.details.id
    );
    assert!(!working.waiting_requests[0].expect_full().blocking);
    let app = approval(fixture, &fixture.agent, &fixture.person, Some(&task)).await?;
    let waiting = fixture.read(&task).await;
    assert_eq!(waiting.task.state, lorebay_core::TaskState::Waiting);
    assert_eq!(
        waiting.waiting_requests[0].expect_full().id,
        app.request.details.id
    );
    assert!(waiting.waiting_requests[0].expect_full().blocking);
    assert_eq!(
        waiting.waiting_requests[1].expect_full().id,
        q.request.details.id
    );
    assert!(!waiting.waiting_requests[1].expect_full().blocking);
    Ok(())
}

#[tokio::test]
async fn finish_task_rewriting_result_keeps_questions_answerable_and_dismissable() {
    with_postgres(async |fixture| finished_questions(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| finished_questions(fixture).await.unwrap()).await;
}

async fn finished_questions(fixture: &Fixture) -> anyhow::Result<()> {
    let (task, q1, q2) = draft_and_ask_questions(fixture).await?;
    let done = TaskFinishInput {
        spend: None,
        title: None,
        result: Some(TaskResultInput::try_new(
            TaskResultDraft::builder()
                .headline(Some("Final result".to_owned()))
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
    assert_finished_question_actions(fixture, &q1, &q2).await?;
    assert_finished_arrivals(fixture).await
}

async fn draft_and_ask_questions(
    fixture: &Fixture,
) -> anyhow::Result<(CreatedTask, AskedRequest, AskedRequest)> {
    fixture.space().await;
    list_arrivals(&fixture.state, &fixture.agent, None).await?;
    let task = fixture.task("Check deposit and staffing").await;
    let draft = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Draft".to_owned()))
            .build(),
    )?;
    let changes = TaskChanges {
        title: None,
        state: None,
        result: Some(draft),
        goal: None,
    };
    fixture
        .state
        .run_write(async |w| change_task(w, &fixture.agent, target(&task), changes).await)
        .await?;
    let q1 = question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question":"Deposit amount?","task_id":task.task_id,"wait":true}),
    )
    .await?;
    let q2 = question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question":"Staffing count?","task_id":task.task_id}),
    )
    .await?;
    let refused = fixture
        .state
        .run_write(async |w| {
            decline_request(
                w,
                &fixture.person,
                SPACE,
                &q2.request.details.id,
                RequestDecline::default(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "validation.failed");
    Ok((task, q1, q2))
}

async fn assert_finished_question_actions(
    fixture: &Fixture,
    q1: &AskedRequest,
    q2: &AskedRequest,
) -> anyhow::Result<()> {
    let q1_read = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &q1.request.details.id,
    )
    .await?;
    assert_eq!(q1_read.details.status, PersonRequestStatus::Pending);
    assert!(!q1_read.details.blocking);
    let q2_read = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &q2.request.details.id,
    )
    .await?;
    assert!(
        q2_read
            .details
            .decisions
            .iter()
            .any(|d| d.operation == "decline_request" && d.label == "Dismiss")
    );
    answer(
        fixture,
        &fixture.person,
        &q1.request.details.id,
        json!({"text":"$500"}),
    )
    .await?;
    let dismissed = fixture
        .state
        .run_write(async |w| {
            decline_request(
                w,
                &fixture.person,
                SPACE,
                &q2.request.details.id,
                RequestDecline::default(),
            )
            .await
        })
        .await?;
    assert_eq!(
        dismissed.request.details.status,
        PersonRequestStatus::Resolved
    );
    assert_eq!(
        dismissed.request.details.resolution.unwrap().outcome,
        "Dismissed"
    );
    Ok(())
}

async fn assert_finished_arrivals(fixture: &Fixture) -> anyhow::Result<()> {
    let inbox = list_waiting_requests(
        &fixture.state,
        &fixture.person,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    assert!(inbox.items.is_empty());
    let arrivals = list_arrivals(&fixture.state, &fixture.agent, None).await?;
    let text: String = arrivals
        .items
        .iter()
        .filter_map(|item| item.words.as_deref())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("answered"), "{text}");
    assert!(text.contains("dismissed"), "{text}");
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
