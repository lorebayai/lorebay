use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AgentDepartureInput, AgentListFactsRequest, AgentMembershipEffect,
    AgentMembershipError, AllowAll, Allowance, ApprovalValue, ApproveRequestOutcome, AskApproval,
    AskHostRequest, AskQuestionOption, AskedRequest, CallContext, CallTarget, Caller, CallerError,
    CallerPolicy, CancelTaskInput, CreatedTask, DecisionPages, DecisionRequiredParts, HostReason,
    HostRequestKind, HostRequestWords, HostTarget, KindDecision, KindDecisionAsk, KindDetails,
    KindOperation, KindReadAsk, LibraryState, PageOptions, PersonRequestError,
    PersonRequestFilters, PersonRequestListItem, PersonRequestStatus, PersonRequestTarget, Refusal,
    RefusalKind, RequestAnswer, RequestApproval, RequestDecline, RequestForm, RequestKinds,
    RouteAsk, SpaceHoldScope, SpaceRole, StoredReason, TaskCancelReason, TaskGroup, TaskGroupQuery,
    TaskState, TaskTextError, WaitingRequestFilters, Write, WriteOperation, add_space_member,
    answer_request, approve_request, approve_request_in_namespace, archive_space, ask_approval,
    ask_request, cancel_task, decline_request, end_agent_work, list_arrivals, list_person_requests,
    list_task_groups, list_waiting_requests, load_agent_list_facts, lock_tenant_for_person_change,
    preview_agent_departure, preview_person_departure, read_person_request,
    read_person_request_by_id, read_task_by_id, record_agent_call, remove_agent,
    withdraw_host_request, withdraw_person_request,
};
use lorebay_http::PageSizes;
use lorebay_messages::{Message, Value as MessageValue, message};
use sea_orm::sea_query::{Alias, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, TransactionTrait};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::super::helpers::{
    Fixture, Gate, Gates, PERSON_ID, Pause, RefuseRead, SPACE, TENANT_ID, browser,
    change_space_member_role, filters, messages, next_pid, rm_person, space_uuid, target,
    wait_for_events, with_postgres, with_sqlite,
};
use super::super::space_hold::hold_for_review;
use super::super::task_claims::StepClock;
use super::questions::{approval, backdate, change_result, request_events, settlement_job_with};
use super::writes::{member, person};
use crate::request_reads::RequestReadExt;

#[derive(Default)]
pub(super) struct Counts {
    check: AtomicUsize,
    pub(super) effect: AtomicUsize,
    refuses: AtomicBool,
}

struct HostKind {
    form: RequestForm,
    counts: Arc<Counts>,
    /// Changes people and keeps details, as an invitation does.
    people: bool,
    pause: Option<Arc<Gate>>,
    lifts: bool,
}

impl HostKind {
    fn new(form: RequestForm) -> Self {
        Self {
            form,
            counts: Arc::default(),
            people: false,
            pause: None,
            lifts: false,
        }
    }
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
    fn changes_people(&self) -> bool {
        self.people
    }
    fn lifts_hold(&self) -> bool {
        self.lifts
    }
    fn details<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        read: &'a KindReadAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<KindDetails>>> {
        Box::pin(async move {
            Ok(self.people.then(|| {
                let row = |name: &str, value: &str| {
                    ApprovalValue::builder().name(name).value(value).build()
                };
                let mut values = vec![row("Email", "kim@example.com")];
                if !read.reader.is_agent() {
                    values.push(row("Last seen", "Monday"));
                }
                KindDetails::builder()
                    .values(values)
                    .already_holds(Some("Kim has already joined.".to_owned()))
                    .build()
            }))
        })
    }
    fn decisions(&self) -> Vec<KindDecision> {
        let operations = match self.form {
            RequestForm::Approval => vec![
                (
                    KindOperation::Approve,
                    message!(messages, "test-allow-vendor"),
                ),
                (
                    KindOperation::Decline,
                    message!(messages, "test-refuse-vendor"),
                ),
            ],
            RequestForm::Question => vec![(
                KindOperation::Answer,
                message!(messages, "test-choose-vendor"),
            )],
        };
        operations
            .into_iter()
            .map(|(operation, label)| KindDecision {
                operation,
                label,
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
    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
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
            if let Some(pause) = &self.pause {
                pause.hold().await?;
            }
            Ok((self.counts.refuses.load(Ordering::SeqCst)
                && (self.form == RequestForm::Approval || decision.option.is_some()))
            .then(|| Refusal {
                kind: RefusalKind::Rule,
                code: "ref.vendor_blocked",
                sentence: Message::verbatim("This vendor is blocked by the host."),
                members: Default::default(),
            }))
        })
    }
    fn effect<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            self.counts.effect.fetch_add(1, Ordering::SeqCst);
            if self.people {
                let tenant = decision.decider.tenant_id.to_string();
                // Giving a setup link takes this lock inside the effect.
                lock_tenant_for_person_change(write.transaction(), &tenant).await?;
                let given = json!([decision.request_id, decision.asking_agent]);
                let metadata = BTreeMap::from([("given".into(), given)]);
                write.record_metadata(WriteOperation::ChangeTenant, &tenant, Vec::new(), metadata);
            }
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
    registered_kind(fixture, HostKind::new(form), gates)
}

pub(super) fn registered_people(
    fixture: &Fixture,
    pause: Option<Arc<Gate>>,
) -> (LibraryState, Arc<Counts>) {
    let kind = HostKind {
        people: true,
        pause,
        ..HostKind::new(RequestForm::Approval)
    };
    registered_kind(fixture, kind, Gates::default())
}

fn registered_kind(fixture: &Fixture, kind: HostKind, gates: Gates) -> (LibraryState, Arc<Counts>) {
    let counts = kind.counts.clone();
    let kinds: Vec<Arc<dyn HostRequestKind>> = vec![Arc::new(kind)];
    let request_kinds = RequestKinds::from(kinds);
    (
        fixture.state_with(Gates {
            request_kinds,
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

pub(super) async fn ask_outside(
    state: &LibraryState,
    agent: &Caller,
    to: &Caller,
) -> anyhow::Result<String> {
    let mut request = input(to, RequestForm::Approval);
    request.space = None;
    Ok(ask(state, agent, request).await?.request.details.id)
}

pub(super) async fn approve_outside(
    state: &LibraryState,
    caller: &Caller,
    id: &str,
) -> Result<ApproveRequestOutcome, PersonRequestError> {
    let input = RequestApproval::default();
    state
        .run_write(async |write| approve_request_in_namespace(write, caller, id, input).await)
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
            PageOptions::new(None, None, PageSizes::default())?,
            PersonRequestFilters::new(None, None)?
        )
        .await?
        .items
        .is_empty()
    );
    let (people, _) = registered_people(fixture, None);
    let inside = input(&fixture.person, RequestForm::Approval);
    let error = ask(&people, &fixture.agent, inside).await.unwrap_err();
    assert!(matches!(
        error,
        PersonRequestError::Validation { field: "kind", .. }
    ));
    let unnamed = Caller {
        agent_sign_in_id: Some(Uuid::now_v7().to_string()),
        ..fixture.person.clone()
    };
    let error = ask_outside(&state, &unnamed, &fixture.person).await;
    let error = error.unwrap_err().to_string();
    assert_eq!(error, CallerError::AgentNotNamed.to_string());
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
                &browser(&fixture.person),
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
                &browser(&fixture.person),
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
                &browser(&fixture.person),
                SPACE,
                &agent_request_id,
                RequestApproval::default(),
            )
            .await
        })
        .await?;
    let (_, facts) = load_agent_list_facts(state, &fixture.person, async |_, _| {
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
                &browser(&fixture.person),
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
                &browser(&fixture.person),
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
    let asked = read_person_request(&state, &fixture.person, SPACE, id).await?;
    assert_eq!(asked.details.status, PersonRequestStatus::Pending);
    assert_eq!(asked.details.decisions[0].label, "Allow vendor");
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
                &browser(&fixture.person),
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
        PageOptions::new(None, None, PageSizes::default())?,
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

#[tokio::test]
async fn held_pick_settles_in_held_space_when_kind_lifts_hold() {
    with_postgres(async |fixture| settles_held(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| settles_held(fixture).await.unwrap()).await;
}

async fn settles_held(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (plain, _) = registered(fixture, RequestForm::Question);
    let kind = HostKind {
        lifts: true,
        ..HostKind::new(RequestForm::Question)
    };
    let (state, counts) = registered_kind(fixture, kind, Gates::default());
    let caller = browser(&fixture.person);
    let space = space_uuid(&state, &caller, SPACE).await;
    hold_for_review(&state, TENANT_ID, SpaceHoldScope::Space(space)).await?;
    let asked = input(&caller, RequestForm::Question);
    let refused = ask(&plain, &fixture.agent, asked).await;
    assert_eq!(refused.unwrap_err().code(), "space.held");

    let id = hold(&state, fixture, &caller, None).await?;
    backdate(fixture, &id).await?;
    let jobs = settlement_job_with(fixture, state.clone()).await?;
    let settled = settled_read(&state, &caller, &id, "settled").await?;
    jobs.stop().await;
    assert_eq!(settled["status"], "resolved");
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    Ok(())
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
    assert!(
        read.waiting_requests
            .iter()
            .any(|request| request.expect_full().id == id)
    );
    let waiting = list_task_groups(
        state,
        caller,
        SPACE,
        PageOptions::new(None, None, PageSizes::default())?,
        TaskGroupQuery {
            filters: filters(None),
            group: Some(TaskGroup::WaitingOnPeople),
            without_prompt: false,
        },
    )
    .await?;
    assert_eq!(waiting.items.len(), 2);
    assert_eq!(waiting.items[0].task_id.expose(), task.task_id.expose());
    assert_eq!(waiting.items[1].task_id.expose(), other.task_id.expose());
    Ok(id)
}

#[tokio::test]
async fn approve_request_runs_effect_once_when_kind_changes_people() {
    with_postgres(async |fixture| approves_once(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| approves_once(fixture).await.unwrap()).await;
}

async fn approves_once(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, counts) = registered_people(fixture, None);
    arrival_words(&state, &fixture.agent).await?;
    let id = ask_outside(&state, &fixture.agent, &fixture.person).await?;
    approve_outside(&state, &browser(&fixture.person), &id).await?;
    approve_outside(&state, &browser(&fixture.person), &id).await?;
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    let changed = |event: &lorebay_core::Event| event.kind == "tenant.changed";
    let events = wait_for_events(&fixture.database, 1, changed).await?;
    let effect = events.iter().find(|event| changed(event)).unwrap();
    let agent = fixture.agent.agent_id();
    assert_eq!(effect.metadata["request"], json!(id));
    assert_eq!(effect.metadata["asked_by"], json!(agent));
    assert_eq!(effect.metadata["given"], json!([id, agent]));
    let words = arrival_words(&state, &fixture.agent).await?;
    assert!(words[0].contains("“Use this vendor”"), "{words:?}");
    Ok(())
}

#[tokio::test]
async fn approve_request_names_decider_and_page_to_asking_agent() {
    with_postgres(async |fixture| names_decider(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| names_decider(fixture).await.unwrap()).await;
}

async fn names_decider(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    let (state, _) = registered_people(fixture, None);
    for (to, words) in [
        (&bob, "Only bob can decide this"),
        (&fixture.person, "Only alice can approve it"),
    ] {
        let id = ask_outside(&state, &fixture.agent, to).await?;
        let error = approve_outside(&state, &fixture.agent, &id)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "request.relay_not_allowed");
        let error = error.to_string();
        assert!(error.contains(words), "{error}");
        assert!(error.contains(&format!("&request={id}.")), "{error}");
    }
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let asked = approval(fixture, &fixture.agent, &bob, None).await?;
    let id = &asked.request.details.id;
    let error = approve_outside(&state, &fixture.agent, id)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.not_decider");
    Ok(())
}

#[tokio::test]
async fn approve_request_counts_only_click_in_person_browser() {
    with_postgres(async |fixture| counts_click_alone(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| counts_click_alone(fixture).await.unwrap()).await;
}

async fn counts_click_alone(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, counts) = registered(fixture, RequestForm::Approval);
    let other = fixture.agent_named(&fixture.person, "Other").await;
    let command_line = Caller {
        channel: Some(ActorChannel::Cli),
        ..fixture.person.clone()
    };
    let plain = json!({"to": fixture.person.person_id, "action": "Archive the plan"});
    let plain: AskApproval = serde_json::from_value(plain)?;
    let plain = state
        .run_write(async |write| ask_approval(write, &fixture.agent, SPACE, plain).await)
        .await?;
    let host = input(&fixture.person, RequestForm::Approval);
    let host = ask(&state, &fixture.agent, host).await?;
    for id in [plain.request.details.id, host.request.details.id] {
        for caller in [&fixture.agent, &other, &command_line, &fixture.person] {
            let error = approve_as(&state, caller, &id).await.unwrap_err();
            let expected = if caller.is_agent() {
                "request.relay_not_allowed"
            } else {
                "caller.browser_only"
            };
            assert_eq!(error.code(), expected);
        }
        let (read, _) = read_person_request_by_id(&state, &fixture.person, &id).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Pending);
        assert_eq!(counts.effect.load(Ordering::SeqCst), 0);
        approve_as(&state, &browser(&fixture.person), &id).await?;
        // Once its person has clicked, the agent's own approve reads as done.
        approve_as(&state, &fixture.agent, &id).await?;
    }
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    Ok(())
}

async fn approve_as(
    state: &LibraryState,
    caller: &Caller,
    id: &str,
) -> Result<ApproveRequestOutcome, PersonRequestError> {
    let input = RequestApproval {
        quote: caller.is_agent().then(|| "Yes, go ahead.".into()),
        ..RequestApproval::default()
    };
    state
        .run_write(async |write| approve_request(write, caller, SPACE, id, input).await)
        .await
}

#[tokio::test]
async fn answer_request_refuses_agent_relay_for_server_question() {
    with_postgres(async |fixture| refuses_question_relay(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_question_relay(fixture).await.unwrap()).await;
}

async fn refuses_question_relay(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, counts) = registered(fixture, RequestForm::Question);
    let question = input(&fixture.person, RequestForm::Question);
    let id = ask(&state, &fixture.agent, question)
        .await?
        .request
        .details
        .id;
    let relayed = RequestAnswer {
        text: Some("Vendor 42".into()),
        quote: Some("Yes.".into()),
        ..RequestAnswer::default()
    };
    let error = state
        .run_write(async |w| answer_request(w, &fixture.agent, SPACE, &id, relayed).await)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.relay_not_allowed");
    assert_eq!(counts.effect.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn ask_request_is_refused_when_no_page_can_approve_it() {
    with_postgres(async |fixture| refuses_unapprovable(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_unapprovable(fixture).await.unwrap()).await;
}

/// A request in no space has no page of its own, so the space pages don't count.
async fn refuses_unapprovable(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let gates = Gates {
        decision_pages: DecisionPages::builder().inbox(false).build(),
        ..Gates::default()
    };
    let (state, _) = registered_with(fixture, RequestForm::Approval, gates);
    let error = ask_outside(&state, &fixture.agent, &fixture.person).await;
    let error = error.unwrap_err().downcast::<PersonRequestError>()?;
    assert_eq!(error.code(), "server.feature_unsupported");
    assert!(request_events(fixture).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn approval_refusals_link_only_to_shown_page_when_space_pages_are_off() {
    with_postgres(async |fixture| links_shown_page(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| links_shown_page(fixture).await.unwrap()).await;
}

async fn links_shown_page(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let (state, _) = registered(fixture, RequestForm::Approval);
    let request = input(&fixture.person, RequestForm::Approval);
    let kind = ask(&state, &fixture.agent, request)
        .await?
        .request
        .details
        .id;
    let asked = approval(fixture, &fixture.agent, &bob, None).await?;
    for inbox in [true, false] {
        let pages = DecisionPages::builder().space(false).inbox(inbox).build();
        let gates = Gates {
            decision_pages: pages,
            ..Gates::default()
        };
        let (state, _) = registered_with(fixture, RequestForm::Approval, gates);
        let others = approve_outside(&state, &fixture.agent, &asked.request.details.id).await;
        let kept = state
            .run_write(async |write| {
                let input = RequestDecline::default();
                decline_request(write, &fixture.agent, SPACE, &kind, input).await
            })
            .await;
        for words in [
            others.unwrap_err().to_string(),
            kept.unwrap_err().to_string(),
        ] {
            assert_eq!(words.contains("/inbox?namespace="), inbox, "{words}");
            assert_eq!(words.contains("http"), inbox, "{words}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn approve_request_is_refused_in_space_when_kind_changes_people() {
    with_postgres(async |fixture| approves_in_space(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| approves_in_space(fixture).await.unwrap()).await;
}

async fn approves_in_space(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, _) = registered(fixture, RequestForm::Approval);
    let request = input(&fixture.person, RequestForm::Approval);
    let asked = ask(&state, &fixture.agent, request).await?;
    let id = asked.request.details.id;
    // The server now says the kind changes people, with this request still open.
    let (state, counts) = registered_people(fixture, None);
    let error = approve_outside(&state, &browser(&fixture.person), &id)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "validation.failed");
    assert_eq!(counts.effect.load(Ordering::SeqCst), 0);
    Ok(())
}

async fn arrival_words(state: &LibraryState, agent: &Caller) -> anyhow::Result<Vec<String>> {
    let arrivals = list_arrivals(state, agent, None).await?;
    Ok(arrivals
        .items
        .into_iter()
        .filter_map(|item| item.words)
        .collect())
}

#[tokio::test]
async fn read_request_shows_kind_details_to_parties_of_open_request_alone() {
    with_postgres(async |fixture| shows_details(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| shows_details(fixture).await.unwrap()).await;
}

async fn shows_details(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    let carol = person(fixture, "carol").await?;
    let (state, _) = registered_people(fixture, None);
    arrival_words(&state, &fixture.agent).await?;
    let id = ask_outside(&state, &fixture.agent, &bob).await?;
    assert_eq!(shown(&state, &bob, &id).await?, (2, true));
    let other = fixture.agent_named(&bob, "Other").await;
    assert!(shown(&state, &other, &id).await.is_err());
    let by_person = ask_outside(&state, &fixture.person, &bob).await?;
    let unnamed = Caller {
        agent_sign_in_id: Some(Uuid::now_v7().to_string()),
        ..carol.clone()
    };
    let refused = shown(&state, &unnamed, &by_person).await.unwrap_err();
    let refused = refused.downcast_ref();
    assert!(
        matches!(refused, Some(PersonRequestError::NotFound)),
        "{refused:?}"
    );
    assert_eq!(shown(&state, &fixture.person, &id).await?, (2, false));
    assert_eq!(shown(&state, &fixture.agent, &id).await?, (1, false));
    assert_eq!(shown(&state, &carol, &id).await?, (0, false));
    let page = PageOptions::new(None, None, PageSizes::default())?;
    let filters = WaitingRequestFilters::default();
    let listed = list_waiting_requests(&state, &bob, page, filters, None).await?;
    assert_eq!(rows_and_sentence(&listed.items[0])?, (0, false));
    approve_outside(&state, &browser(&bob), &id).await?;
    assert_eq!(shown(&state, &bob, &id).await?, (0, false));
    let target = PersonRequestTarget::Id(&by_person);
    state
        .run_write(async |w| withdraw_person_request(w, &fixture.person, target, None).await)
        .await?;
    assert_eq!(shown(&state, &bob, &by_person).await?, (0, false));
    let arrivals = list_arrivals(&state, &fixture.agent, None).await?;
    let decided = |event: &lorebay_core::Event| event.kind == "request.resolved";
    let events = wait_for_events(&fixture.database, 1, decided).await?;
    let told = serde_json::to_string(&(arrivals.items, events))?;
    assert!(!told.contains("kim@example.com"), "{told}");
    Ok(())
}

async fn shown(state: &LibraryState, reader: &Caller, id: &str) -> anyhow::Result<(usize, bool)> {
    let (request, _) = read_person_request_by_id(state, reader, id).await?;
    rows_and_sentence(&request.details)
}

fn rows_and_sentence(item: &PersonRequestListItem) -> anyhow::Result<(usize, bool)> {
    let words = serde_json::to_value(&item.words)?;
    let rows = words["values"].as_array().map_or(0, Vec::len);
    Ok((rows, item.already_holds.is_some()))
}

struct RefuseKind;

impl CallerPolicy for RefuseKind {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        let refusal = Refusal::builder()
            .kind(RefusalKind::Rule)
            .code("test.kind_refused")
            .sentence(Message::verbatim("You may no longer allow vendors."))
            .build();
        let allowance = match call.host_kind {
            Some(_) => Allowance::Refused(refusal),
            None => Allowance::Allowed,
        };
        Box::pin(async move { Ok(allowance) })
    }
}

#[tokio::test]
async fn approve_request_keeps_request_open_when_policy_refuses_kind() {
    with_postgres(async |fixture| policy_refuses(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| policy_refuses(fixture).await.unwrap()).await;
}

async fn policy_refuses(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let gates = Gates {
        caller_policy: Some(Arc::new(RefuseKind)),
        ..Gates::default()
    };
    let (state, counts) = registered_with(fixture, RequestForm::Approval, gates);
    let request = input(&fixture.person, RequestForm::Approval);
    let id = ask(&state, &fixture.agent, request)
        .await?
        .request
        .details
        .id;
    let approval = RequestApproval::default();
    let error = state
        .run_write(async |w| {
            approve_request(w, &browser(&fixture.person), SPACE, &id, approval).await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "test.kind_refused");
    assert_eq!(counts.check.load(Ordering::SeqCst), 0);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 0);
    let decline = RequestDecline {
        reason: Some("No".into()),
        ..RequestDecline::default()
    };
    let declined = state
        .run_write(async |w| decline_request(w, &fixture.person, SPACE, &id, decline).await)
        .await?;
    assert_eq!(
        declined.request.details.status,
        PersonRequestStatus::Resolved
    );
    Ok(())
}

#[tokio::test]
async fn withdraw_host_request_tells_asking_agent_once_in_words_of_server() {
    with_postgres(async |fixture| tells_withdrawal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| tells_withdrawal(fixture).await.unwrap()).await;
}

async fn tells_withdrawal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, _) = registered_people(fixture, None);
    arrival_words(&state, &fixture.agent).await?;
    let stale = ask_outside(&state, &fixture.agent, &fixture.person).await?;
    let own = ask_outside(&state, &fixture.agent, &fixture.person).await?;
    let own = PersonRequestTarget::Id(&own);
    state
        .run_write(async |w| withdraw_person_request(w, &fixture.agent, own, None).await)
        .await?;
    let tenant = &fixture.person.tenant_id;
    for _ in 0..2 {
        let request = Uuid::parse_str(&stale)?;
        let reason = HostReason {
            code: "ref.stale",
            words: lorebay_messages::message!(
                messages,
                "ref-stale",
                words = MessageValue::Text("it waited more than 7 days.".into())
            ),
        };
        state
            .run_write(async |w| withdraw_host_request(w, tenant, request, reason).await)
            .await?;
    }
    let said = "“Use this vendor” was withdrawn: it waited more than 7 days.";
    let told = list_arrivals(&state, &fixture.agent, None).await?.items;
    let [arrival] = told.as_slice() else {
        anyhow::bail!("expected one arrival, got {told:?}");
    };
    assert_eq!(arrival.words.as_deref(), Some(said));
    let link = format!("&request={stale}");
    assert!(arrival.address.as_ref().unwrap().ends_with(&link));
    let late = approve_outside(&state, &browser(&fixture.person), &stale)
        .await
        .unwrap_err();
    assert_eq!(late.to_string(), format!("Nothing was recorded. {said}"));
    Ok(())
}

#[tokio::test]
async fn cancel_task_tells_asking_agent_its_request_was_withdrawn() {
    with_postgres(async |fixture| tells_task_ended(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| tells_task_ended(fixture).await.unwrap()).await;
}

async fn tells_task_ended(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let gates = Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    };
    let (state, _) = registered_with(fixture, RequestForm::Approval, gates);
    arrival_words(&state, &fixture.agent).await?;
    let task = fixture.task("Use a vendor").await;
    let mut request = input(&fixture.person, RequestForm::Approval);
    request.task_id = Some(task.task_id.clone());
    let asked = ask(&state, &fixture.agent, request).await?;
    let cancel = CancelTaskInput {
        reason: TaskCancelReason::Person("Not needed".to_owned().try_into()?),
        side_effects: None,
        confirm: true,
    };
    // A person cancels only a waiting task whose agent called and then went silent.
    record_agent_call(&state, &fixture.agent).await?;
    clock.advance(7 * 86_400);
    state
        .run_write(async |w| cancel_task(w, &fixture.person, target(&task), cancel).await)
        .await?;
    let key = asked.request.details.key.unwrap();
    let said = format!("{key} was withdrawn: {} ended.", task.key);
    let words = arrival_words(&state, &fixture.agent).await?;
    assert!(words.contains(&said), "{words:?}");
    Ok(())
}

#[tokio::test]
async fn archive_space_tells_asking_agent_its_request_was_withdrawn() {
    with_postgres(async |fixture| tells_archived(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| tells_archived(fixture).await.unwrap()).await;
}

async fn tells_archived(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, _) = registered(fixture, RequestForm::Approval);
    arrival_words(&state, &fixture.agent).await?;
    let request = input(&fixture.person, RequestForm::Approval);
    let asked = ask(&state, &fixture.agent, request).await?;
    archive_space(&state, &fixture.person, SPACE, true).await?;
    let words = arrival_words(&state, &fixture.agent).await?;
    let key = asked.request.details.key.unwrap();
    let said = format!("{key} was withdrawn: Team was archived.");
    assert_eq!(words, vec![said]);
    Ok(())
}

#[tokio::test]
async fn list_arrivals_omits_withdrawal_when_policy_refuses_its_space() {
    with_postgres(async |fixture| refused_space(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refused_space(fixture).await.unwrap()).await;
}

async fn refused_space(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, _) = registered(fixture, RequestForm::Approval);
    let space = space_uuid(&state, &fixture.person, SPACE).await;
    let gates = Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "list_arrivals",
            space_id: Some(space.to_string()),
        })),
        ..Gates::default()
    };
    let (refusing, _) = registered_with(fixture, RequestForm::Approval, gates);
    arrival_words(&state, &fixture.agent).await?;
    let request = input(&fixture.person, RequestForm::Approval);
    let asked = ask(&state, &fixture.agent, request).await?;
    let id = Uuid::parse_str(&asked.request.details.id)?;
    let reason = HostReason {
        code: "ref.stale",
        words: lorebay_messages::message!(
            messages,
            "ref-stale",
            words = MessageValue::Text("it waited too long.".into())
        ),
    };
    let tenant = &fixture.person.tenant_id;
    state
        .run_write(async |w| withdraw_host_request(w, tenant, id, reason).await)
        .await?;
    assert!(arrival_words(&refusing, &fixture.agent).await?.is_empty());
    Ok(())
}

/// Asks outside any space as an agent that is then removed from its only space.
async fn ask_from_no_space(
    fixture: &Fixture,
    state: &LibraryState,
    sponsor: &Caller,
) -> anyhow::Result<(Caller, String)> {
    let loner = fixture.agent_named(sponsor, "Loner").await;
    let id = ask_outside(state, &loner, &fixture.person).await?;
    remove_agent(&fixture.state, &fixture.person, SPACE, loner.agent()?, true).await?;
    Ok((loner, id))
}

#[tokio::test]
async fn end_agent_work_withdraws_requests_outside_spaces_when_agent_is_disconnected() {
    with_postgres(async |fixture| disconnects(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| disconnects(fixture).await.unwrap()).await;
}

async fn disconnects(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, _) = registered_people(fixture, None);
    let (loner, gone) = ask_from_no_space(fixture, &state, &fixture.person).await?;
    let kept = ask_outside(&state, &fixture.agent, &fixture.person).await?;
    let departure = AgentDepartureInput {
        agent_id: loner.agent()?.into(),
        space_id: None,
        cause: "agent_disconnected".into(),
        reason: StoredReason::Words("Loner disconnected".into()),
        actor_id: None,
        now: lorebay_types::now_millis()?,
        membership: AgentMembershipEffect::Remove,
    };
    let tx = fixture.database.begin().await?;
    let preview = preview_agent_departure(&tx, TENANT_ID, &departure).await?;
    tx.rollback().await?;
    assert_eq!(preview.requests, 1);
    state
        .run_write(async |write| {
            let operation = WriteOperation::DisconnectAgent;
            write
                .begin_operation(&fixture.person, operation, CallTarget::None)
                .await??;
            end_agent_work(write, TENANT_ID, &departure).await?;
            Ok::<_, anyhow::Error>(())
        })
        .await?;
    assert_withdrawn_alone(fixture, &state, &gone, &kept).await
}

#[tokio::test]
async fn end_agent_work_refuses_reason_over_task_reason_limit() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let departure = AgentDepartureInput {
            agent_id: fixture.agent.agent().unwrap().into(),
            space_id: None,
            cause: "agent_disconnected".into(),
            reason: StoredReason::Words("r".repeat(2_001)),
            actor_id: None,
            now: lorebay_types::now_millis().unwrap(),
            membership: AgentMembershipEffect::Remove,
        };

        let refused = fixture
            .state
            .run_write(async |write| {
                let operation = WriteOperation::DisconnectAgent;
                write
                    .begin_operation(&fixture.person, operation, CallTarget::None)
                    .await??;
                end_agent_work(write, TENANT_ID, &departure).await?;
                Ok::<_, anyhow::Error>(())
            })
            .await
            .unwrap_err();

        let Some(AgentMembershipError::Internal(cause)) = refused.downcast_ref() else {
            panic!("{refused:?}");
        };
        assert!(matches!(
            cause.downcast_ref(),
            Some(TaskTextError::TooLong(lorebay_core::OverLimit {
                actual: 2_001,
                limit: 2_000
            }))
        ));
    })
    .await;
}

#[tokio::test]
async fn remove_person_withdraws_requests_outside_spaces_of_agent_in_no_space() {
    with_postgres(async |fixture| removes_sender(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| removes_sender(fixture).await.unwrap()).await;
}

async fn removes_sender(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let dana = person(fixture, "dana").await?;
    let lead = &fixture.person;
    add_space_member(&fixture.state, lead, SPACE, "dana", SpaceRole::Contributor).await?;
    let (state, _) = registered_people(fixture, None);
    let (_, gone) = ask_from_no_space(fixture, &state, &dana).await?;
    let kept = ask_outside(&state, &fixture.agent, &fixture.person).await?;
    let tx = fixture.database.begin().await?;
    let preview = preview_person_departure(&state, &tx, lead, &dana.person_id).await?;
    tx.rollback().await?;
    let outside = preview.withdrawn_requests.iter();
    let outside: Vec<_> = outside.filter(|group| group.space_id.is_none()).collect();
    assert!(matches!(outside.as_slice(), [group] if group.count == 1));
    rm_person(&state, TENANT_ID, &dana.person_id).await?;
    assert_withdrawn_alone(fixture, &state, &gone, &kept).await
}

async fn assert_withdrawn_alone(
    fixture: &Fixture,
    state: &LibraryState,
    gone: &str,
    kept: &str,
) -> anyhow::Result<()> {
    let status = async |id: &str| {
        let read = read_person_request_by_id(state, &fixture.person, id).await?;
        anyhow::Ok(read.0.details.status)
    };
    assert_eq!(status(gone).await?, PersonRequestStatus::Withdrawn);
    assert_eq!(status(kept).await?, PersonRequestStatus::Pending);
    let withdrawn = |event: &lorebay_core::Event| event.kind == "request.withdrawn";
    let events = wait_for_events(&fixture.database, 1, withdrawn).await?;
    assert_eq!(events.iter().filter(|event| withdrawn(event)).count(), 1);
    Ok(())
}

#[tokio::test]
async fn host_withdrawal_keeps_catalog_code_and_values() {
    with_postgres(async |fixture| coded_withdrawal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| coded_withdrawal(fixture).await.unwrap()).await;
}

async fn coded_withdrawal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, _) = registered_people(fixture, None);
    let request = ask_outside(&state, &fixture.agent, &fixture.person).await?;
    let request_id = Uuid::parse_str(&request)?;
    let reason = HostReason {
        code: "ref.expired",
        words: message!(messages, "ref-expired", days = MessageValue::Count(7)),
    };
    state
        .run_write(async |write| {
            withdraw_host_request(write, &fixture.person.tenant_id, request_id, reason).await
        })
        .await?;
    let (read, _) = read_person_request_by_id(&state, &fixture.person, &request).await?;
    assert_eq!(read.details.reason_code.as_deref(), Some("ref.expired"));
    assert_eq!(read.details.reason_values, Some(json!({"days": 7})));
    assert_eq!(
        read.details.reason.as_deref(),
        Some("it waited more than 7 days.")
    );
    Ok(())
}

#[tokio::test]
async fn unknown_host_withdrawal_reason_leaves_request_pending() {
    with_postgres(async |fixture| unknown_withdrawal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| unknown_withdrawal(fixture).await.unwrap()).await;
}

async fn unknown_withdrawal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, _) = registered_people(fixture, None);
    let request = ask_outside(&state, &fixture.agent, &fixture.person).await?;
    let request_id = Uuid::parse_str(&request)?;
    let reason = HostReason {
        code: "unregistered.reason",
        words: message!(messages, "ref-expired", days = MessageValue::Count(7)),
    };
    let refused = state
        .run_write(async |write| {
            withdraw_host_request(write, &fixture.person.tenant_id, request_id, reason).await
        })
        .await;
    assert!(matches!(refused, Err(PersonRequestError::Internal(_))));
    let (read, _) = read_person_request_by_id(&state, &fixture.person, &request).await?;
    assert_eq!(read.details.status, PersonRequestStatus::Pending);
    assert!(read.details.reason.is_none());
    assert!(read.details.reason_code.is_none());
    assert!(read.details.reason_values.is_none());
    Ok(())
}
