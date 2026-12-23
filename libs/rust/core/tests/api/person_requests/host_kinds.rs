use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AgentListFactsRequest, ApproveRequestOutcome, AskHostRequest, AskQuestionOption,
    AskedRequest, Caller, CallerError, CreatedTask, DecisionRequiredParts, HostRequestKind,
    HostRequestWords, HostTarget, KindDecision, KindDecisionAsk, KindOperation, LibraryState,
    PageOptions, PersonRequestError, PersonRequestFilters, PersonRequestStatus, Refusal,
    RefusalKind, RequestAnswer, RequestApproval, RequestDecline, RequestForm, RequestKinds,
    RouteAsk, SpaceRole, TaskGroup, TaskGroupQuery, TaskState, WaitingRequestFilters, Write,
    answer_request, approve_request, ask_request, decline_request, list_person_requests,
    list_task_groups, list_waiting_requests, load_agent_list_facts, read_person_request,
    read_task_by_id,
};
use sea_orm::sea_query::{Alias, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::super::helpers::{
    Fixture, Gates, PERSON_ID, Pause, SPACE, TENANT_ID, change_space_member_role, filters,
    next_pid, wait_for_events, with_postgres, with_sqlite,
};
use super::questions::{backdate, change_result, request_events, settlement_job_with};
use super::writes::{member, person};

#[derive(Default)]
pub(super) struct Counts {
    check: AtomicUsize,
    pub(super) effect: AtomicUsize,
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
                    vec![DecisionRequiredParts::OneOf {
                        one_of: vec!["reason".into()],
                    }]
                } else if operation == KindOperation::Answer {
                    vec![DecisionRequiredParts::OneOf {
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
                members: Default::default(),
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
    fn route<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        ask: &'a RouteAsk,
    ) -> BoxFuture<'a, anyhow::Result<uuid::Uuid>> {
        Box::pin(async move { Ok(ask.sponsor) })
    }
}

pub(super) fn registered(fixture: &Fixture, form: RequestForm) -> (LibraryState, Arc<Counts>) {
    registered_with(fixture, form, Gates::default())
}

pub(super) fn registered_with(
    fixture: &Fixture,
    form: RequestForm,
    gates: Gates,
) -> (LibraryState, Arc<Counts>) {
    let counts = Arc::new(Counts::default());
    let kinds: Vec<Arc<dyn HostRequestKind>> = vec![Arc::new(HostKind {
        form,
        counts: counts.clone(),
    })];
    (
        fixture.state_with(Gates {
            request_kinds: RequestKinds::from(kinds),
            ..gates
        }),
        counts,
    )
}

fn input(to: &Caller, form: RequestForm) -> AskHostRequest {
    AskHostRequest {
        kind: "ref.vendor_check".into(),
        space: Some(SPACE.into()),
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
    assert_invalid_host_target_kinds(&state, fixture).await?;
    assert_host_target_kind_constraint(fixture).await?;
    Ok(())
}

async fn assert_invalid_host_target_kinds(
    state: &LibraryState,
    fixture: &Fixture,
) -> anyhow::Result<()> {
    for bad_kind in [
        String::new(),
        "   ".into(),
        "agent\0".into(),
        "a".repeat(65),
    ] {
        let mut request = input(&fixture.person, RequestForm::Approval);
        request.target.as_mut().unwrap().kind = bad_kind;
        let error = ask(state, &fixture.agent, request).await.unwrap_err();
        assert_eq!(error.code(), "validation.failed");
        assert!(
            matches!(
                error,
                PersonRequestError::Validation {
                    field: "target.kind",
                    ..
                } | PersonRequestError::TooManyCharacters {
                    field: "target.kind",
                    limit: 64,
                    ..
                }
            ),
            "unexpected error: {error:?}"
        );
    }
    Ok(())
}

async fn assert_host_target_kind_constraint(fixture: &Fixture) -> anyhow::Result<()> {
    let tenant_id = Uuid::parse_str(TENANT_ID)?;
    let person_id = Uuid::parse_str(PERSON_ID)?;
    let target = json!({"kind": "agent", "id": "a-1", "title": "Agent"});
    let cases: [(&str, Option<Value>, Option<String>); 4] = [
        ("missing target", None, Some("agent".into())),
        ("missing kind", Some(target.clone()), None),
        ("empty kind", Some(target.clone()), Some(String::new())),
        ("overlong kind", Some(target), Some("a".repeat(65))),
    ];
    for (label, host_target, host_target_kind) in cases {
        let statement = Query::insert()
            .into_table(Alias::new("space_person_request"))
            .columns(
                [
                    "id",
                    "tenant_id",
                    "requested_by",
                    "status",
                    "kind",
                    "created_at",
                    "host_kind",
                    "host_target",
                    "host_target_kind",
                    "link_token",
                ]
                .map(Alias::new),
            )
            .values_panic([
                Uuid::now_v7().into(),
                tenant_id.into(),
                person_id.into(),
                "pending".into(),
                "approval".into(),
                Utc::now().fixed_offset().into(),
                "ref.vendor_check".into(),
                host_target.into(),
                host_target_kind.into(),
                "hostkind".into(),
            ])
            .to_owned();
        let err = fixture.database.execute(&statement).await.unwrap_err();
        assert!(
            err.to_string()
                .contains("space_person_request_host_target_kind_check"),
            "{label}: expected host_target_kind CHECK failure, got {err}"
        );
    }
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
    let quoted = RequestApproval {
        quote: Some("Yes.".into()),
        ..RequestApproval::default()
    };
    let kept = state
        .run_write(async |write| approve_request(write, &fixture.agent, SPACE, id, quoted).await)
        .await
        .unwrap_err();
    assert_eq!(kept.code(), "request.relay_not_allowed");
    assert_eq!(counts.check.load(Ordering::SeqCst), 0);
    let ApproveRequestOutcome::Done(first) = state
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
        .await?
    else {
        anyhow::bail!("expected Done outcome");
    };
    assert_eq!(first.request.details.status, PersonRequestStatus::Resolved);
    assert_eq!(counts.check.load(Ordering::SeqCst), 1);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    let ApproveRequestOutcome::Done(repeated) = state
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
        .await?
    else {
        anyhow::bail!("expected Done outcome");
    };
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
                    quote: None,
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
        wait_for_events(&fixture.database, 1, |event| event.kind
            == "request.resolved")
        .await?
        .iter()
        .filter(|event| event.kind == "request.resolved")
        .count(),
        1
    );
    decides_task_linked_at_result_v2(fixture, &state, &counts).await?;
    assert_resolved_agent_target_filtering(fixture, &state).await?;
    Ok(())
}

async fn assert_resolved_agent_target_filtering(
    fixture: &Fixture,
    state: &LibraryState,
) -> anyhow::Result<()> {
    let mut request = input(&fixture.person, RequestForm::Approval);
    request.target = Some(HostTarget {
        kind: "agent".into(),
        id: "vendor-42".into(),
        title: "Agent worker".into(),
    });
    let opened = ask(state, &fixture.agent, request).await?;
    let agent_request_id = opened.request.details.id;
    state
        .run_write(async |write| {
            approve_request(
                write,
                &fixture.person,
                SPACE,
                &agent_request_id,
                RequestApproval::default(),
            )
            .await
        })
        .await?;
    let (_, facts) = load_agent_list_facts(state, &fixture.person, async |_| {
        Ok::<_, lorebay_core::AgentListError>((
            (),
            AgentListFactsRequest::builder()
                .agent_ids(Vec::new())
                .sponsor_ids(Vec::new())
                .sponsor_filter(None)
                .space_filters(Vec::new())
                .include_resolved_requests(true)
                .build(),
        ))
    })
    .await?;
    let resolved = facts
        .resolved_requests
        .ok_or_else(|| anyhow::anyhow!("missing resolved requests"))?;
    assert_eq!(resolved.items.len(), 1);
    assert_eq!(resolved.items[0].id, agent_request_id);
    assert_eq!(
        resolved.items[0]
            .target
            .as_ref()
            .map(|target| target.kind.as_str()),
        Some("agent")
    );
    assert_eq!(resolved.private_spaces, Some(0));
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
    assert_eq!(fixture.read(&task).await.task.result_version, 0);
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
    let ApproveRequestOutcome::Done(approved) = state
        .run_write(async |write| {
            approve_request(
                write,
                &fixture.person,
                SPACE,
                &opened.request.details.id,
                RequestApproval {
                    version: Some(advertised),
                    quote: None,
                },
            )
            .await
        })
        .await?
    else {
        anyhow::bail!("expected Done outcome");
    };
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
    assert_eq!(
        wait_for_events(&fixture.database, 1, |event| event
            .kind
            .starts_with("request."))
        .await?
        .iter()
        .filter(|event| event.kind.starts_with("request."))
        .count(),
        1
    );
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

pub(super) async fn hold(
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
        wait_for_events(&fixture.database, 1, |event| event.kind
            == "request.resolved")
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
    let read = read_task_by_id(state, caller, task.task_id.expose(), None).await?;
    assert_eq!(read.task.state, TaskState::Waiting);
    assert!(read.task.claim.is_none());
    assert!(read.waiting_requests.iter().any(|request| request.id == id));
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
