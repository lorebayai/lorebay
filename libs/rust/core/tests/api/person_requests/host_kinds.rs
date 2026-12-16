use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AskHostRequest, AskQuestionOption, AskedRequest, Caller, CallerError,
    CreatedTask, DecisionRequiredParts, HostRequestKind, HostRequestWords, HostTarget,
    KindDecision, KindDecisionAsk, KindOperation, LibraryState, PageOptions, PersonRequestError,
    PersonRequestFilters, PersonRequestStatus, Refusal, RefusalKind, RequestAnswer,
    RequestApproval, RequestDecline, RequestForm, RequestKinds, SpaceRole, TaskGroup,
    TaskGroupQuery, WaitingRequestFilters, Write, answer_request, approve_request, ask_request,
    change_space_member_role, decline_request, list_person_requests, list_task_groups,
    list_waiting_requests, read_person_request,
};
use sea_orm::{DatabaseTransaction, DbBackend};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use super::super::helpers::{
    Fixture, Gates, Pause, SPACE, filters, next_pid, with_postgres, with_sqlite,
};
use super::questions::{backdate, change_result, request_events, settlement_job_with};
use super::writes::{member, person};

#[derive(Default)]
struct Counts {
    check: AtomicUsize,
    effect: AtomicUsize,
    refuses: AtomicBool,
}

struct HostKind {
    form: RequestForm,
    counts: Arc<Counts>,
}

impl HostRequestKind for HostKind {
    fn name(&self) -> &'static str {
        "ref.vendor_check"
    }
    fn form(&self) -> RequestForm {
        self.form
    }
    fn blocking(&self) -> bool {
        true
    }
    fn decisions(&self) -> Vec<KindDecision> {
        let operations = match self.form {
            RequestForm::Approval => vec![
                (KindOperation::Approve, "Allow vendor"),
                (KindOperation::Decline, "Refuse vendor"),
            ],
            RequestForm::Question => vec![(KindOperation::Answer, "Choose vendor")],
        };
        operations
            .into_iter()
            .map(|(operation, label)| KindDecision {
                operation,
                label: label.into(),
                required_parts: if operation == KindOperation::Decline {
                    vec![DecisionRequiredParts {
                        one_of: vec!["reason".into()],
                    }]
                } else if operation == KindOperation::Answer {
                    vec![DecisionRequiredParts {
                        one_of: vec!["option".into(), "text".into()],
                    }]
                } else {
                    Vec::new()
                },
            })
            .collect()
    }
    fn check<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<Refusal>>> {
        Box::pin(async move {
            self.counts.check.fetch_add(1, Ordering::SeqCst);
            assert_eq!(decision.target.unwrap().id, "vendor-42");
            assert!(!decision.request_id.is_nil());
            assert!(!decision.decider.person_id.is_nil());
            assert!(!decision.decider.tenant_id.is_nil());
            Ok((self.counts.refuses.load(Ordering::SeqCst)
                && (self.form == RequestForm::Approval || decision.option.is_some()))
            .then(|| Refusal {
                kind: RefusalKind::Rule,
                code: "ref.vendor_blocked",
                sentence: "This vendor is blocked by the host.".into(),
            }))
        })
    }
    fn effect<'a>(
        &'a self,
        _write: &'a mut Write<'_>,
        decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            self.counts.effect.fetch_add(1, Ordering::SeqCst);
            if decision.operation == KindOperation::Answer {
                assert_eq!(decision.decider.channel, ActorChannel::Web);
                assert!(decision.option.is_some() || decision.text.is_some());
            }
            Ok(())
        })
    }
}

fn registered(fixture: &Fixture, form: RequestForm) -> (LibraryState, Arc<Counts>) {
    let counts = Arc::new(Counts::default());
    let kinds: Vec<Arc<dyn HostRequestKind>> = vec![Arc::new(HostKind {
        form,
        counts: counts.clone(),
    })];
    (
        fixture.state_with(Gates {
            request_kinds: RequestKinds::from(kinds),
            ..Gates::default()
        }),
        counts,
    )
}

fn input(to: &Caller, form: RequestForm) -> AskHostRequest {
    AskHostRequest {
        kind: "ref.vendor_check".into(),
        space: SPACE.into(),
        to: to.person_id.clone(),
        target: Some(HostTarget {
            kind: "vendor".into(),
            id: "vendor-42".into(),
            title: "Vendor 42".into(),
        }),
        words: match form {
            RequestForm::Approval => HostRequestWords::Approval {
                action: "Use this vendor".into(),
                values: Vec::new(),
                meanwhile: Some("Keep working".into()),
            },
            RequestForm::Question => HostRequestWords::Question {
                question: "Which vendor?".into(),
                options: vec![AskQuestionOption {
                    label: "Vendor 42".into(),
                    recommended: true,
                }],
                why: None,
                meanwhile: None,
                if_no_answer: None,
            },
        },
        task_id: None,
        blocking: None,
    }
}

async fn ask(
    state: &LibraryState,
    caller: &Caller,
    input: AskHostRequest,
) -> Result<AskedRequest, PersonRequestError> {
    state
        .run_write(async |write| ask_request(write, caller, input).await)
        .await
}

#[tokio::test]
async fn ask_request_opens_a_host_kind_in_a_space() {
    with_postgres(async |fixture| opens(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| opens(fixture).await.unwrap()).await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one host ask scenario verifies projection, task holding and the explicit non-blocking override"
)]
async fn opens(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let to = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let (state, _) = registered(fixture, RequestForm::Approval);
    let task = fixture.task("Evaluate vendor").await;
    let mut request = input(&to, RequestForm::Approval);
    request.task_id = Some(task.task_id.clone());
    let opened = ask(&state, &fixture.agent, request).await?;
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "waiting");
    assert!(opened.say.as_ref().is_some_and(|say| say.contains("bob")));
    assert_eq!(
        opened.request.details.waits_on.as_ref().unwrap().id,
        to.person_id
    );
    let read = read_person_request(&state, &to, SPACE, &opened.request.details.id).await?;
    let details = serde_json::to_value(read.details)?;
    assert_eq!(details["kind"], "approval");
    assert_eq!(details["words"]["action"], "Use this vendor");
    assert_eq!(details["decisions"][0]["label"], "Allow vendor");
    assert_eq!(
        details["decisions"][1]["required_parts"],
        json!([{"one_of":["reason"]}])
    );
    assert_eq!(
        details["target"],
        json!({"kind":"vendor", "id":"vendor-42", "key":null,"title":"Vendor 42", "version":1})
    );
    let waiting = list_waiting_requests(
        &state,
        &to,
        PageOptions::new(None, None)?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    assert_eq!(waiting.items.len(), 1);
    assert_eq!(waiting.items[0].decisions[0].label, "Allow vendor");
    let task = fixture.task("Continue vendor work").await;
    let mut request = input(&to, RequestForm::Approval);
    request.task_id = Some(task.task_id.clone());
    request.blocking = Some(false);
    let linked = ask(&state, &fixture.agent, request).await?;
    assert!(!linked.request.details.blocking);
    assert_eq!(
        linked.request.from_task_id.as_ref().unwrap().expose(),
        task.task_id.expose()
    );
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    let detached = ask(&state, &fixture.agent, input(&to, RequestForm::Approval)).await?;
    assert!(detached.request.details.blocking);
    assert!(detached.request.from_task_id.is_none());
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    let mut request = input(&to, RequestForm::Approval);
    request.task_id = Some(task.task_id.clone());
    let linked = ask(&state, &fixture.person, request).await?;
    assert!(!linked.request.details.blocking);
    assert_eq!(
        linked.request.from_task_id.as_ref().unwrap().expose(),
        task.task_id.expose()
    );
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    let events = request_events(fixture).await?;
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == "request.created")
            .count(),
        4
    );
    assert!(
        events
            .iter()
            .all(|event| event.metadata["kind"] == "approval")
    );
    Ok(())
}

#[tokio::test]
async fn ask_request_refuses_an_unregistered_kind_and_an_ineligible_person() {
    with_postgres(async |fixture| refuses_ask(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_ask(fixture).await.unwrap()).await;
}

async fn refuses_ask(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, _) = registered(fixture, RequestForm::Approval);
    let mut request = input(&fixture.person, RequestForm::Approval);
    request.kind = "ref.unknown".into();
    let error = ask(&state, &fixture.agent, request).await.unwrap_err();
    assert_eq!(error.code(), "validation.failed");
    assert!(matches!(
        error,
        PersonRequestError::Validation { field: "kind", .. }
    ));
    let to = person(fixture, "viewer").await?;
    member(fixture, "viewer", SpaceRole::Viewer).await?;
    let error = ask(&state, &fixture.agent, input(&to, RequestForm::Approval))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "validation.failed");
    assert!(matches!(
        error,
        PersonRequestError::Validation { field: "to", .. }
    ));
    assert!(
        list_person_requests(
            &state,
            &fixture.person,
            SPACE,
            PageOptions::new(None, None)?,
            PersonRequestFilters::new(None, None)?
        )
        .await?
        .items
        .is_empty()
    );
    assert!(request_events(fixture).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn host_kind_decision_runs_check_and_effect_once() {
    with_postgres(async |fixture| decides(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| decides(fixture).await.unwrap()).await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one decision lifecycle verifies required parts, first resolution, replay and conflicting decisions"
)]
async fn decides(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, counts) = registered(fixture, RequestForm::Approval);
    let opened = ask(
        &state,
        &fixture.agent,
        input(&fixture.person, RequestForm::Approval),
    )
    .await?;
    let id = &opened.request.details.id;
    let missing = state
        .run_write(async |write| {
            decline_request(write, &fixture.person, SPACE, id, RequestDecline::default()).await
        })
        .await
        .unwrap_err();
    assert_eq!(missing.code(), "validation.failed");
    assert!(matches!(
        missing,
        PersonRequestError::Validation {
            field: "reason",
            ..
        }
    ));
    assert_eq!(counts.check.load(Ordering::SeqCst), 0);
    let first = state
        .run_write(async |write| {
            approve_request(
                write,
                &fixture.person,
                SPACE,
                id,
                RequestApproval::default(),
            )
            .await
        })
        .await?;
    assert_eq!(first.request.details.status, PersonRequestStatus::Resolved);
    assert_eq!(counts.check.load(Ordering::SeqCst), 1);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    let repeated = state
        .run_write(async |write| {
            approve_request(
                write,
                &fixture.person,
                SPACE,
                id,
                RequestApproval::default(),
            )
            .await
        })
        .await?;
    assert_eq!(
        serde_json::to_value(first.request.details.resolution)?,
        serde_json::to_value(repeated.request.details.resolution)?
    );
    let late = state
        .run_write(async |write| {
            decline_request(
                write,
                &fixture.person,
                SPACE,
                id,
                RequestDecline {
                    reason: Some("No".into()),
                    version: None,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(late.code(), "request.already_decided");
    assert!(late.to_string().contains("already approved"));
    assert_eq!(counts.check.load(Ordering::SeqCst), 1);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    assert_eq!(
        request_events(fixture)
            .await?
            .iter()
            .filter(|event| event.kind == "request.resolved")
            .count(),
        1
    );
    decides_task_linked_at_result_v2(fixture, &state, &counts).await?;
    Ok(())
}

async fn decides_task_linked_at_result_v2(
    fixture: &Fixture,
    state: &LibraryState,
    counts: &Counts,
) -> anyhow::Result<()> {
    let task = fixture.task("Vendor decision at result v2").await;
    change_result(fixture, &task, "First result").await?;
    change_result(fixture, &task, "Second result").await?;
    assert_eq!(fixture.read(&task).await.task.result_version, 2);
    let mut request = input(&fixture.person, RequestForm::Approval);
    request.task_id = Some(task.task_id.clone());
    let opened = ask(state, &fixture.agent, request).await?;
    let read =
        read_person_request(state, &fixture.person, SPACE, &opened.request.details.id).await?;
    let details = serde_json::to_value(read.details)?;
    let advertised = details["target"]["version"].as_i64().unwrap();
    assert_eq!(advertised, 1);
    assert_eq!(
        details["decisions"][0]["bound"],
        json!({"version": advertised})
    );
    change_result(fixture, &task, "Third result").await?;
    assert_eq!(
        read_person_request(state, &fixture.person, SPACE, &opened.request.details.id)
            .await?
            .details
            .status,
        PersonRequestStatus::Pending
    );
    let approved = state
        .run_write(async |write| {
            approve_request(
                write,
                &fixture.person,
                SPACE,
                &opened.request.details.id,
                RequestApproval {
                    version: Some(advertised),
                },
            )
            .await
        })
        .await?;
    assert_eq!(
        approved.request.details.status,
        PersonRequestStatus::Resolved
    );
    let resolution = serde_json::to_value(approved.request.details.resolution)?;
    assert_eq!(resolution["version"], advertised);
    assert_eq!(resolution["bound"], json!({"version": advertised}));
    assert_eq!(counts.check.load(Ordering::SeqCst), 2);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 2);
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    Ok(())
}

#[tokio::test]
async fn refusing_check_records_nothing_and_keeps_the_request_open() {
    with_postgres(async |fixture| refuses_decision(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_decision(fixture).await.unwrap()).await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one refusal scenario verifies host refusal, pending readback and absent registration recovery"
)]
async fn refuses_decision(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, counts) = registered(fixture, RequestForm::Approval);
    counts.refuses.store(true, Ordering::SeqCst);
    let opened = ask(
        &state,
        &fixture.agent,
        input(&fixture.person, RequestForm::Approval),
    )
    .await?;
    let id = &opened.request.details.id;
    let error = state
        .run_write(async |write| {
            approve_request(
                write,
                &fixture.person,
                SPACE,
                id,
                RequestApproval::default(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "ref.vendor_blocked");
    assert_eq!(error.to_string(), "This vendor is blocked by the host.");
    assert!(matches!(
        error,
        PersonRequestError::Caller(CallerError::Refused(Refusal {
            kind: RefusalKind::Rule,
            ..
        }))
    ));
    assert_eq!(
        read_person_request(&state, &fixture.person, SPACE, id)
            .await?
            .details
            .status,
        PersonRequestStatus::Pending
    );
    assert_eq!(counts.check.load(Ordering::SeqCst), 1);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 0);
    assert_eq!(request_events(fixture).await?.len(), 1);
    let read = read_person_request(&fixture.state, &fixture.person, SPACE, id).await?;
    assert_eq!(read.details.decisions[0].label, "Approve");
    let error = fixture
        .state
        .run_write(async |write| {
            approve_request(
                write,
                &fixture.person,
                SPACE,
                id,
                RequestApproval::default(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "validation.failed");
    assert_eq!(
        read_person_request(&state, &fixture.person, SPACE, id)
            .await?
            .details
            .status,
        PersonRequestStatus::Pending
    );
    Ok(())
}

#[tokio::test]
async fn held_pick_on_host_question_runs_check_and_effect_on_settlement() {
    with_postgres(async |fixture| settles(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| settles(fixture).await.unwrap()).await;
}

async fn hold(
    state: &LibraryState,
    fixture: &Fixture,
    caller: &Caller,
    task: Option<&CreatedTask>,
) -> anyhow::Result<String> {
    let mut request = input(caller, RequestForm::Question);
    request.task_id = task.map(|task| task.task_id.clone());
    let opened = ask(state, &fixture.agent, request).await?;
    let words = serde_json::to_value(opened.request.details.words)?;
    let option = words["options"][0]["id"].as_str().unwrap().to_owned();
    state
        .run_write(async |write| {
            answer_request(
                write,
                caller,
                SPACE,
                &opened.request.details.id,
                RequestAnswer {
                    option: Some(option),
                    hold: Some(true),
                    ..RequestAnswer::default()
                },
            )
            .await
        })
        .await?;
    Ok(opened.request.details.id)
}

async fn settled_read(
    state: &LibraryState,
    caller: &Caller,
    id: &str,
    expected: &str,
) -> anyhow::Result<Value> {
    timeout(Duration::from_secs(20), async {
        loop {
            let read = serde_json::to_value(read_person_request(state, caller, SPACE, id).await?)?;
            if read["hold"]["state"] == expected {
                return Ok::<_, anyhow::Error>(read);
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await?
}

async fn settles(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, counts) = registered(fixture, RequestForm::Question);
    let caller = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let id = hold(&state, fixture, &caller, None).await?;
    assert_eq!(counts.check.load(Ordering::SeqCst), 0);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 0);
    backdate(fixture, &id).await?;
    let pending = read_person_request(&state, &caller, SPACE, &id).await?;
    assert_eq!(pending.details.status, PersonRequestStatus::Pending);
    assert_eq!(pending.details.hold.unwrap().state, "held");
    let waiting = list_waiting_requests(
        &state,
        &caller,
        PageOptions::new(None, None)?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    assert!(waiting.items.iter().any(|request| request.id == id));
    let jobs = settlement_job_with(fixture, state.clone()).await?;
    let resolved = settled_read(&state, &caller, &id, "settled").await?;
    jobs.stop().await;
    assert_eq!(resolved["status"], "resolved");
    assert_eq!(counts.check.load(Ordering::SeqCst), 1);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    counts.refuses.store(true, Ordering::SeqCst);
    let id = hold(&state, fixture, &caller, None).await?;
    backdate(fixture, &id).await?;
    let jobs = settlement_job_with(fixture, state.clone()).await?;
    let pending = settled_read(&state, &caller, &id, "taken_back").await?;
    jobs.stop().await;
    assert_eq!(pending["status"], "pending");
    assert_eq!(counts.check.load(Ordering::SeqCst), 2);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    let id = hold(&state, fixture, &caller, None).await?;
    backdate(fixture, &id).await?;
    let jobs = settlement_job_with(fixture, fixture.state.clone()).await?;
    let pending = settled_read(&fixture.state, &caller, &id, "taken_back").await?;
    jobs.stop().await;
    assert_eq!(pending["status"], "pending");
    assert_eq!(
        request_events(fixture)
            .await?
            .iter()
            .filter(|event| event.kind == "request.resolved")
            .count(),
        1
    );
    answers_after_refused_hold(&state, fixture, &caller).await
}

async fn answers_after_refused_hold(
    state: &LibraryState,
    fixture: &Fixture,
    caller: &Caller,
) -> anyhow::Result<()> {
    let id = hold(state, fixture, caller, None).await?;
    backdate(fixture, &id).await?;
    let answered = state
        .run_write(async |write| {
            answer_request(
                write,
                caller,
                SPACE,
                &id,
                RequestAnswer {
                    text: Some("Use another vendor".into()),
                    ..RequestAnswer::default()
                },
            )
            .await
        })
        .await?;
    assert_eq!(
        answered.request.details.status,
        PersonRequestStatus::Resolved
    );
    let read = serde_json::to_value(read_person_request(state, caller, SPACE, &id).await?)?;
    assert_eq!(read["hold"]["state"], "taken_back");
    assert!(read["hold"].get("beaten_by").is_none());
    Ok(())
}

#[tokio::test]
async fn host_kind_settlement_serializes_member_changes() {
    with_postgres(async |fixture| settlement_member_change(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| settlement_member_change(fixture).await.unwrap()).await;
}

async fn settlement_member_change(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let to = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let (state, counts) = registered(fixture, RequestForm::Question);
    let caller = Caller {
        channel: Some(ActorChannel::Web),
        ..to
    };
    let id = waiting_task_order(&state, fixture, &caller).await?;
    let paused = Pause::default();
    let settling = fixture.state_with(Gates {
        request_kinds: state.settings().request_kinds.clone(),
        before_commit_number: Some((1, paused.gate())),
        ..Gates::default()
    });
    let jobs = settlement_job_with(fixture, settling).await?;
    paused.reached().await;
    let (changing, mut pid) = if fixture.database.get_database_backend() == DbBackend::Postgres {
        let (state, pid) = fixture.state_reporting_pid();
        (state, Some(pid))
    } else {
        (fixture.state.clone(), None)
    };
    let owner = fixture.person.clone();
    let change = tokio::spawn(async move {
        change_space_member_role(&changing, &owner, SPACE, "bob", SpaceRole::Contributor).await
    });
    if let Some(pid) = &mut pid {
        fixture.wait_for_lock(next_pid(pid).await).await;
    }
    paused.release();
    timeout(Duration::from_secs(20), change).await???;
    let read = settled_read(&state, &caller, &id, "settled").await?;
    jobs.stop().await;
    assert_eq!(read["status"], "resolved");
    assert_eq!(counts.check.load(Ordering::SeqCst), 1);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    Ok(())
}

async fn waiting_task_order(
    state: &LibraryState,
    fixture: &Fixture,
    caller: &Caller,
) -> anyhow::Result<String> {
    let other = fixture.task("Wait on the owner").await;
    let mut request = input(&fixture.person, RequestForm::Question);
    request.task_id = Some(other.task_id.clone());
    ask(state, &fixture.agent, request).await?;
    let task = fixture.task("Wait on the reader's host decision").await;
    let id = hold(state, fixture, caller, Some(&task)).await?;
    backdate(fixture, &id).await?;
    let waiting = list_task_groups(
        state,
        caller,
        SPACE,
        PageOptions::new(None, None)?,
        TaskGroupQuery {
            filters: filters(None),
            group: Some(TaskGroup::WaitingOnPeople),
        },
    )
    .await?;
    assert_eq!(waiting.items.len(), 2);
    assert_eq!(waiting.items[0].task_id.expose(), task.task_id.expose());
    assert_eq!(waiting.items[1].task_id.expose(), other.task_id.expose());
    Ok(id)
}
