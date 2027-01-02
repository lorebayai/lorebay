use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AgentDepartureInput, AgentListFactsRequest, AgentMembershipEffect,
    AgentMembershipError, AllowAll, Allowance, ApproveRequestOutcome, AskApproval, AskHostRequest,
    AskHostTarget, AskedRequest, CallContext, CallTarget, Caller, CallerError, CallerPolicy,
    CreatedTask, DecisionRequiredParts, ExportScope, HostApprovalValue, HostIfNoAnswer,
    HostQuestionOption, HostReason, HostRequestKind, HostRequestWords, KindDecision,
    KindDecisionAsk, KindDetails, KindFreshSignIn, KindOperation, KindReadAsk, LibraryState,
    OrgRole, PageOptions, PersonRequestError, PersonRequestFilters, PersonRequestListItem,
    PersonRequestStatus, PersonRequestTarget, Refusal, RefusalKind, RequestAnswer, RequestApproval,
    RequestDecline, RequestForm, RequestKinds, RequestText, RouteAsk, SpaceRole, StoredReason,
    TaskTextError, WaitingRequestFilters, Write, WriteOperation, add_space_member, answer_request,
    approve_request, approve_request_in_namespace, ask_approval, ask_request, decline_request,
    end_agent_work, list_arrivals, list_person_requests, list_waiting_requests,
    load_agent_list_facts, lock_tenant_for_person_change, preview_agent_departure,
    preview_person_departure, read_person_request, read_person_request_by_id, remove_agent,
    withdraw_host_request, withdraw_person_request,
};
use lorebay_http::PageSizes;
use lorebay_messages::{Message, Value as MessageValue, message};
use sea_orm::sea_query::{Alias, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::exports::{export_request_markdown, fresh_state};
use super::super::helpers::{
    Fixture, Gate, Gates, PERSON_ID, RefuseRead, SPACE, TENANT_ID, browser, messages, rm_person,
    space_uuid, wait_for_events, with_local_blob_stores, with_postgres, with_sqlite,
};
use super::questions::{change_result, request_events};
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
    /// Changes people and keeps details, as an invitation does.
    people: bool,
    pause: Option<Arc<Gate>>,
    pub(super) route_pause: Option<Arc<Gate>>,
    pub(super) routes_to: Arc<Mutex<Option<Option<Uuid>>>>,
    lifts: bool,
    fresh: bool,
}

impl HostKind {
    fn new(form: RequestForm) -> Self {
        Self {
            form,
            counts: Arc::default(),
            people: false,
            pause: None,
            route_pause: None,
            routes_to: Arc::default(),
            lifts: false,
            fresh: false,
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
    fn approval_fresh_sign_in<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<KindFreshSignIn>>> {
        Box::pin(async move {
            let target = decision
                .target
                .map_or_else(String::new, |target| target.title.clone());
            Ok(self.fresh.then(|| {
                KindFreshSignIn::builder()
                    .step("test-fresh-step")
                    .target(target)
                    .build()
            }))
        })
    }
    fn details<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        read: &'a KindReadAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<KindDetails>>> {
        Box::pin(async move {
            Ok(self.people.then(|| {
                let row = |name: &str, value: &str| {
                    HostApprovalValue::builder().name(name).value(value).build()
                };
                let mut values = vec![row("Email", "kim@example.com")];
                if !read.reader.is_agent() {
                    values.push(row("Last seen", "Monday"));
                }
                KindDetails::builder()
                    .values(values)
                    .already_holds(Some(RequestText::plain("Kim has already joined.")))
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
    ) -> BoxFuture<'a, anyhow::Result<Option<uuid::Uuid>>> {
        Box::pin(async move {
            if let Some(pause) = &self.route_pause {
                pause.hold().await?;
            }
            Ok(match *self.routes_to.lock().unwrap() {
                Some(target) => target,
                None => Some(ask.sponsor),
            })
        })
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

pub(super) fn registered_routed(
    fixture: &Fixture,
    route_pause: Option<Arc<Gate>>,
    routes_to: Arc<Mutex<Option<Option<Uuid>>>>,
) -> LibraryState {
    let kind = HostKind {
        route_pause,
        routes_to,
        ..HostKind::new(RequestForm::Approval)
    };
    registered_kind(fixture, kind, Gates::default()).0
}

pub(super) fn routed_kinds(
    route_pause: Option<Arc<Gate>>,
    routes_to: Arc<Mutex<Option<Option<Uuid>>>>,
) -> RequestKinds {
    let kind = HostKind {
        route_pause,
        routes_to,
        ..HostKind::new(RequestForm::Approval)
    };
    RequestKinds::from(vec![Arc::new(kind) as Arc<dyn HostRequestKind>])
}

fn registered_kind(fixture: &Fixture, kind: HostKind, gates: Gates) -> (LibraryState, Arc<Counts>) {
    let counts = kind.counts.clone();
    let kinds: Vec<Arc<dyn HostRequestKind>> = vec![Arc::new(kind)];
    let request_kinds = RequestKinds::from(kinds);
    let state = fixture.state_with(Gates {
        request_kinds,
        ..gates
    });
    (state, counts)
}

fn input(to: &Caller, form: RequestForm) -> AskHostRequest {
    AskHostRequest {
        kind: "ref.vendor_check".into(),
        space: Some(SPACE.into()),
        to: to.person_id.clone(),
        target: Some(AskHostTarget {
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
                options: vec![HostQuestionOption {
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
async fn namespace_export_names_the_agent_on_a_request_without_a_space() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let owner = Caller {
            org_role: Some(OrgRole::Admin),
            ..browser(&fixture.person)
        };
        let (requests, _) = registered(fixture, RequestForm::Approval);
        let id = ask_outside(&requests, &fixture.agent, &owner)
            .await
            .unwrap();
        let state = fresh_state(store, Gates::default());

        let markdown =
            export_request_markdown(store, &state, &owner, ExportScope::Namespace, &id).await;
        assert!(markdown.contains("Requested by research at "));
    })
    .await;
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
async fn host_kind_decision_refuses_missing_reason_and_agent_relay() {
    with_postgres(async |fixture| refuses_decision_inputs(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_decision_inputs(fixture).await.unwrap()).await;
}

async fn refuses_decision_inputs(fixture: &Fixture) -> anyhow::Result<()> {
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
    Ok(())
}

#[tokio::test]
async fn host_kind_decision_runs_check_and_effect_once() {
    with_postgres(async |fixture| decides(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| decides(fixture).await.unwrap()).await;
}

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
    let ApproveRequestOutcome::Done(first) =
        approve_as(&state, &browser(&fixture.person), id).await?
    else {
        anyhow::bail!("expected Done outcome");
    };
    assert_eq!(first.request.details.status, PersonRequestStatus::Resolved);
    assert_eq!(counts.check.load(Ordering::SeqCst), 1);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    let ApproveRequestOutcome::Done(repeated) =
        approve_as(&state, &browser(&fixture.person), id).await?
    else {
        anyhow::bail!("expected Done outcome");
    };
    assert_eq!(
        serde_json::to_value(first.request.details.resolution)?,
        serde_json::to_value(repeated.request.details.resolution)?
    );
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
    Ok(())
}

#[tokio::test]
async fn host_kind_decision_refuses_late_decline_after_approval() {
    with_postgres(async |fixture| refuses_late_decline(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_late_decline(fixture).await.unwrap()).await;
}

async fn refuses_late_decline(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, counts) = registered(fixture, RequestForm::Approval);
    let opened = ask(
        &state,
        &fixture.agent,
        input(&fixture.person, RequestForm::Approval),
    )
    .await?;
    let id = &opened.request.details.id;
    approve_as(&state, &browser(&fixture.person), id).await?;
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
                    held: None,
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
    Ok(())
}

#[tokio::test]
async fn host_kind_decision_binds_task_result_version() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let (state, counts) = registered(fixture, RequestForm::Approval);
        decides_task_linked_at_result_v2(fixture, &state, &counts)
            .await
            .unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (state, counts) = registered(fixture, RequestForm::Approval);
        decides_task_linked_at_result_v2(fixture, &state, &counts)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn host_kind_decision_filters_resolved_agent_target_facts() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let (state, _) = registered(fixture, RequestForm::Approval);
        assert_resolved_agent_target_filtering(fixture, &state)
            .await
            .unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (state, _) = registered(fixture, RequestForm::Approval);
        assert_resolved_agent_target_filtering(fixture, &state)
            .await
            .unwrap();
    })
    .await;
}

async fn assert_resolved_agent_target_filtering(
    fixture: &Fixture,
    state: &LibraryState,
) -> anyhow::Result<()> {
    let mut request = input(&fixture.person, RequestForm::Approval);
    request.target = Some(AskHostTarget {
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
    assert_eq!(details["decisions"][0]["bound"]["version"], advertised);
    assert!(
        details["decisions"][0]["bound"]["preview"]
            .as_str()
            .is_some_and(|preview| !preview.is_empty())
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
                    ..RequestApproval::default()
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
    assert_eq!(counts.check.load(Ordering::SeqCst), 1);
    assert_eq!(counts.effect.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    Ok(())
}

#[tokio::test]
async fn refusing_check_records_nothing_and_keeps_the_request_open() {
    with_postgres(async |fixture| refuses_decision(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_decision(fixture).await.unwrap()).await;
}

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
    Ok(())
}

#[tokio::test]
async fn approve_request_refuses_unregistered_host_kind_and_keeps_request_open() {
    with_postgres(async |fixture| unregistered_kind_decision(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| unregistered_kind_decision(fixture).await.unwrap()).await;
}

async fn unregistered_kind_decision(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, _) = registered(fixture, RequestForm::Approval);
    let opened = ask(
        &state,
        &fixture.agent,
        input(&fixture.person, RequestForm::Approval),
    )
    .await?;
    let id = &opened.request.details.id;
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
    let kind = HostKind {
        fresh: true,
        ..HostKind::new(RequestForm::Approval)
    };
    let (state, counts) = registered_kind(fixture, kind, gates);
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
    let preview =
        preview_agent_departure(&tx, TENANT_ID, &departure, &state.settings().catalogs).await?;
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

mod host_v1_messages {
    use lorebay_messages::{Catalog, File};
    pub const FILES: &[File] = &[File::new(
        "en",
        "host",
        "host-action = Allow vendor { $vendor }\n\
         host-value-name = Vendor scope\n\
         host-value-text = Read only { $scope }\n\
         host-meanwhile = Wait for { $vendor }\n\
         host-target = Partner { $vendor }\n\
         host-question = Pick { $vendor } option?\n\
         host-option = Option { $choice }\n\
         host-why = Needed for { $vendor }\n\
         host-fallback = Default to { $choice }\n",
    )];
    pub static MESSAGES: Catalog = Catalog::new(FILES);
}

mod host_v2_messages {
    use lorebay_messages::{Catalog, File};
    pub const FILES: &[File] = &[File::new(
        "en",
        "host",
        "host-action = Permit partner { $vendor } now\n\
         host-value-name = Permitted scope\n\
         host-value-text = Access to { $scope }\n\
         host-meanwhile = Pending { $vendor }\n\
         host-target = External { $vendor }\n\
         host-question = Select { $vendor } choice?\n\
         host-option = Choice { $choice }\n\
         host-why = Required by { $vendor }\n\
         host-fallback = Fall back to { $choice }\n",
    )];
    pub static MESSAGES: Catalog = Catalog::new(FILES);
}

fn host_catalog_state(
    fixture: &Fixture,
    form: RequestForm,
    catalog: &'static lorebay_messages::Catalog,
) -> LibraryState {
    let catalogs = Arc::new(lorebay_messages::Catalogs::new(&[
        &lorebay_problem::MESSAGES,
        &lorebay_http::MESSAGES,
        &lorebay_core::MESSAGES,
        &messages::MESSAGES,
        catalog,
    ]));
    registered_with(
        fixture,
        form,
        Gates {
            catalogs: Some(catalogs),
            ..Gates::default()
        },
    )
    .0
}

async fn read_details_json(
    state: &LibraryState,
    person: &Caller,
    id: &str,
) -> anyhow::Result<Value> {
    Ok(serde_json::to_value(
        read_person_request(state, person, SPACE, id).await?.details,
    )?)
}

fn coded_approval_input(to: &Caller) -> AskHostRequest {
    let text = |value: &str| MessageValue::Text(value.to_owned());
    AskHostRequest {
        kind: "ref.vendor_check".into(),
        space: Some(SPACE.into()),
        to: to.person_id.clone(),
        target: Some(AskHostTarget {
            kind: "vendor".into(),
            id: "vendor-42".into(),
            title: RequestText::coded(
                "host.target",
                message!(host_v1_messages, "host-target", vendor = text("Acme")),
            ),
        }),
        words: HostRequestWords::Approval {
            action: RequestText::coded(
                "host.action",
                message!(host_v1_messages, "host-action", vendor = text("Acme")),
            ),
            values: vec![
                HostApprovalValue::builder()
                    .name(RequestText::coded(
                        "host.value_name",
                        message!(host_v1_messages, "host-value-name"),
                    ))
                    .value(RequestText::coded(
                        "host.value_text",
                        message!(host_v1_messages, "host-value-text", scope = text("docs")),
                    ))
                    .build(),
                HostApprovalValue::builder()
                    .name(RequestText::plain("Note"))
                    .value(RequestText::plain("Person typed note"))
                    .build(),
            ],
            meanwhile: Some(RequestText::coded(
                "host.meanwhile",
                message!(host_v1_messages, "host-meanwhile", vendor = text("Acme")),
            )),
        },
        task_id: None,
        blocking: None,
    }
}

async fn assert_coded_approval_and_target(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let state_v1 = host_catalog_state(fixture, RequestForm::Approval, &host_v1_messages::MESSAGES);
    let state_v2 = host_catalog_state(fixture, RequestForm::Approval, &host_v2_messages::MESSAGES);
    let asked = ask(
        &state_v1,
        &fixture.agent,
        coded_approval_input(&fixture.person),
    )
    .await?;
    let id = asked.request.details.id.clone();
    let v1 = read_details_json(&state_v1, &fixture.person, &id).await?;
    assert_eq!(v1["words"]["action"], "Allow vendor Acme");
    assert_eq!(v1["words"]["action_code"], "host.action");
    assert_eq!(v1["words"]["values"][0]["name_code"], "host.value_name");
    assert_eq!(v1["words"]["values"][0]["value_code"], "host.value_text");
    assert_eq!(v1["words"]["values"][1]["value"], "Person typed note");
    assert!(v1["words"]["values"][1].get("value_code").is_none());
    assert_eq!(v1["target"]["title_code"], "host.target");
    assert!(v1["decisions"][0]["bound"]["preview"].as_str().is_some());
    let v2 = read_details_json(&state_v2, &fixture.person, &id).await?;
    assert_eq!(v2["words"]["action"], "Permit partner Acme now");
    assert_eq!(v2["words"]["values"][0]["name"], "Permitted scope");
    assert_eq!(v2["words"]["values"][0]["value"], "Access to docs");
    assert_eq!(v2["words"]["values"][1]["value"], "Person typed note");
    assert_eq!(v2["words"]["meanwhile"], "Pending Acme");
    assert_eq!(v2["target"]["title"], "External Acme");
    let listed = list_person_requests(
        &state_v2,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None, PageSizes::default())?,
        PersonRequestFilters::new(None, Some("Acme".into()))?,
    )
    .await?;
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].id, id);
    let departure = AgentDepartureInput {
        agent_id: fixture.agent.agent.as_ref().unwrap().id.clone(),
        space_id: Some(
            space_uuid(&state_v2, &fixture.person, SPACE)
                .await
                .to_string(),
        ),
        cause: "agent_removed".into(),
        reason: StoredReason::Words("Removed".into()),
        actor_id: None,
        now: lorebay_types::now_millis()?,
        membership: AgentMembershipEffect::Remove,
    };
    let tx = fixture.database.begin().await?;
    let preview =
        preview_agent_departure(&tx, TENANT_ID, &departure, &state_v2.settings().catalogs).await?;
    tx.rollback().await?;
    assert_eq!(
        preview.withdrawn_request_keys[0].title,
        "Permit partner Acme now"
    );
    Ok(())
}

#[tokio::test]
async fn ask_request_stores_coded_approval_and_target_without_english() {
    with_postgres(async |fixture| assert_coded_approval_and_target(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_coded_approval_and_target(fixture).await.unwrap()).await;
}

fn coded_question_input(to: &Caller) -> AskHostRequest {
    let text = |value: &str| MessageValue::Text(value.to_owned());
    AskHostRequest {
        kind: "ref.vendor_check".into(),
        space: Some(SPACE.into()),
        to: to.person_id.clone(),
        target: None,
        words: HostRequestWords::Question {
            question: RequestText::coded(
                "host.question",
                message!(host_v1_messages, "host-question", vendor = text("Acme")),
            ),
            options: vec![
                HostQuestionOption::builder()
                    .label(RequestText::coded(
                        "host.option",
                        message!(host_v1_messages, "host-option", choice = text("A")),
                    ))
                    .recommended(true)
                    .build(),
                HostQuestionOption::builder()
                    .label(RequestText::coded(
                        "host.option",
                        message!(host_v1_messages, "host-option", choice = text("B")),
                    ))
                    .build(),
            ],
            why: Some(RequestText::coded(
                "host.why",
                message!(host_v1_messages, "host-why", vendor = text("Acme")),
            )),
            meanwhile: Some(RequestText::coded(
                "host.meanwhile",
                message!(host_v1_messages, "host-meanwhile", vendor = text("Acme")),
            )),
            if_no_answer: Some(HostIfNoAnswer {
                text: RequestText::coded(
                    "host.fallback",
                    message!(host_v1_messages, "host-fallback", choice = text("A")),
                ),
                by: lorebay_http::ApiTime(Utc::now() + chrono::Duration::hours(1)),
            }),
        },
        task_id: None,
        blocking: None,
    }
}

async fn assert_coded_question_fields(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let state_v1 = host_catalog_state(fixture, RequestForm::Question, &host_v1_messages::MESSAGES);
    let state_v2 = host_catalog_state(fixture, RequestForm::Question, &host_v2_messages::MESSAGES);
    let asked = ask(
        &state_v1,
        &fixture.agent,
        coded_question_input(&fixture.person),
    )
    .await?;
    let id = asked.request.details.id.clone();
    let v1 = read_details_json(&state_v1, &fixture.person, &id).await?;
    assert_eq!(v1["words"]["question_code"], "host.question");
    assert_eq!(v1["words"]["why_code"], "host.why");
    assert_eq!(v1["words"]["meanwhile_code"], "host.meanwhile");
    assert_eq!(v1["words"]["if_no_answer"]["text_code"], "host.fallback");
    assert_eq!(v1["words"]["options"][0]["label_code"], "host.option");
    let v2 = read_details_json(&state_v2, &fixture.person, &id).await?;
    assert_eq!(v2["words"]["question"], "Select Acme choice?");
    assert_eq!(v2["words"]["why"], "Required by Acme");
    assert_eq!(v2["words"]["meanwhile"], "Pending Acme");
    assert_eq!(v2["words"]["if_no_answer"]["text"], "Fall back to A");
    assert_eq!(v2["words"]["options"][0]["label"], "Choice A");
    Ok(())
}

#[tokio::test]
async fn ask_request_stores_coded_question_fields_without_english() {
    with_postgres(async |fixture| assert_coded_question_fields(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_coded_question_fields(fixture).await.unwrap()).await;
}

async fn assert_refuses_unregistered_code(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let state = host_catalog_state(fixture, RequestForm::Approval, &host_v1_messages::MESSAGES);
    let bad = |code: &str, msg: Message| AskHostRequest {
        kind: "ref.vendor_check".into(),
        space: Some(SPACE.into()),
        to: fixture.person.person_id.clone(),
        target: None,
        words: HostRequestWords::Approval {
            action: RequestText::coded(code, msg),
            values: Vec::new(),
            meanwhile: None,
        },
        task_id: None,
        blocking: None,
    };
    let invalid_code = ask(
        &state,
        &fixture.agent,
        bad("INVALID", message!(host_v1_messages, "host-value-name")),
    )
    .await
    .unwrap_err();
    assert_eq!(invalid_code.code(), "validation.failed");
    let unknown_code = ask(
        &state,
        &fixture.agent,
        bad(
            "host.missing",
            message!(host_v1_messages, "host-value-name"),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(unknown_code.code(), "validation.failed");
    let listed = list_person_requests(
        &state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None, PageSizes::default())?,
        PersonRequestFilters::new(None, None)?,
    )
    .await?;
    assert!(listed.items.is_empty());
    Ok(())
}

#[tokio::test]
async fn ask_request_refuses_unregistered_host_message_code() {
    with_postgres(async |fixture| assert_refuses_unregistered_code(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_refuses_unregistered_code(fixture).await.unwrap()).await;
}

async fn read_action_and_preview(
    state: &LibraryState,
    person: &Caller,
    id: &str,
) -> anyhow::Result<(String, String)> {
    let details = read_details_json(state, person, id).await?;
    Ok((
        details["words"]["action"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        details["decisions"][0]["bound"]["preview"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    ))
}

async fn assert_preview_digest_ignores_language(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let state_v1 = host_catalog_state(fixture, RequestForm::Approval, &host_v1_messages::MESSAGES);
    let state_v2 = host_catalog_state(fixture, RequestForm::Approval, &host_v2_messages::MESSAGES);
    let asked = ask(
        &state_v1,
        &fixture.agent,
        coded_approval_input(&fixture.person),
    )
    .await?;
    let id = asked.request.details.id.clone();
    let (_, preview_v1) = read_action_and_preview(&state_v1, &fixture.person, &id).await?;
    let (action_v2, preview_v2) = read_action_and_preview(&state_v2, &fixture.person, &id).await?;
    assert_eq!(action_v2, "Permit partner Acme now");
    assert_eq!(preview_v1, preview_v2);
    let stale = approve_with_preview(&state_v2, &fixture.person, &id, "0000000000000000")
        .await
        .unwrap_err();
    assert_eq!(stale.code(), "request.preview_changed");
    let ok = approve_with_preview(&state_v2, &fixture.person, &id, &preview_v1).await?;
    assert!(matches!(ok, ApproveRequestOutcome::Done(_)));
    Ok(())
}

#[tokio::test]
async fn approve_request_checks_host_preview_digest_and_ignores_language() {
    with_postgres(async |fixture| {
        assert_preview_digest_ignores_language(fixture)
            .await
            .unwrap()
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_preview_digest_ignores_language(fixture)
            .await
            .unwrap()
    })
    .await;
}

async fn approve_with_preview(
    state: &LibraryState,
    person: &Caller,
    id: &str,
    preview: &str,
) -> Result<ApproveRequestOutcome, PersonRequestError> {
    state
        .run_write(async |write| {
            approve_request(
                write,
                &browser(person),
                SPACE,
                id,
                RequestApproval {
                    preview: Some(preview.to_owned()),
                    ..RequestApproval::default()
                },
            )
            .await
        })
        .await
}

async fn assert_plain_words_verbatim(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, _) = registered(fixture, RequestForm::Approval);
    let asked = ask(
        &state,
        &fixture.agent,
        input(&fixture.person, RequestForm::Approval),
    )
    .await?;
    let id = asked.request.details.id.clone();
    let details = read_details_json(&state, &fixture.person, &id).await?;
    assert_eq!(details["words"]["action"], "Use this vendor");
    assert!(details["words"].get("action_code").is_none());
    assert_eq!(details["target"]["title"], "Vendor 42");
    assert!(details["target"].get("title_code").is_none());
    Ok(())
}

#[tokio::test]
async fn ask_request_keeps_plain_words_verbatim() {
    with_postgres(async |fixture| assert_plain_words_verbatim(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_plain_words_verbatim(fixture).await.unwrap()).await;
}

struct JoinHoldPolicy(lorebay_core::HeldJoin);

impl CallerPolicy for JoinHoldPolicy {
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
        let held = self.0.clone();
        Box::pin(async move {
            Ok(match call.target {
                CallTarget::AgentJoin { .. } if call.new_agent => Allowance::Hold(held),
                _ => Allowance::Allowed,
            })
        })
    }
}

fn held_join_fixture() -> lorebay_core::HeldJoin {
    lorebay_core::HeldJoin {
        kind: "ref.vendor_check".into(),
        code: "test.held_join",
        line: message!(messages, "test-held-join"),
        request: None,
    }
}

fn held_join_state(fixture: &Fixture, held: &lorebay_core::HeldJoin) -> LibraryState {
    registered_with(
        fixture,
        RequestForm::Approval,
        Gates {
            caller_policy: Some(Arc::new(JoinHoldPolicy(held.clone()))),
            ..Gates::default()
        },
    )
    .0
}

async fn assert_personal_token_hold_coded(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let held = held_join_fixture();
    let state = held_join_state(fixture, &held);
    let token = lorebay_core::TokenIdentity::builder()
        .id(Uuid::now_v7().to_string())
        .name("Deploy token")
        .space(None)
        .can(lorebay_core::TokenGrant::Read)
        .build();
    let token_req_id = state
        .run_write(async |write| {
            write
                .begin_operation(
                    &fixture.person,
                    WriteOperation::AskApproval,
                    CallTarget::None,
                )
                .await??;
            lorebay_core::hold_personal_token(write, &fixture.person, &token, &held).await
        })
        .await?;
    let (read, _) =
        read_person_request_by_id(&state, &fixture.person, &token_req_id.to_string()).await?;
    let details = serde_json::to_value(read.details)?;
    assert_eq!(details["words"]["action_code"], "test.held_join");
    assert_eq!(details["target"]["title"], "Deploy token");
    assert!(details["target"].get("title_code").is_none());
    Ok(())
}

#[tokio::test]
async fn personal_token_hold_stores_coded_prompt() {
    with_postgres(async |fixture| assert_personal_token_hold_coded(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_personal_token_hold_coded(fixture).await.unwrap()).await;
}

async fn assert_held_agent_join_coded(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let held = held_join_fixture();
    let state = held_join_state(fixture, &held);
    let agent = lorebay_core::AgentIdentity {
        id: Uuid::now_v7().to_string(),
        name: "Scout".into(),
    };
    let agent_caller = Caller {
        agent: Some(agent.clone()),
        agent_sign_in_id: Some(Uuid::now_v7().to_string()),
        ..fixture.person.clone()
    };
    let admission = admit_held_join(&state, &agent_caller, agent).await?;
    let join_req_id = admission
        .request
        .ok_or_else(|| anyhow::anyhow!("held join opens request"))?;
    let (read, _) = read_person_request_by_id(&state, &fixture.person, &join_req_id).await?;
    let details = serde_json::to_value(read.details)?;
    assert_eq!(
        details["words"]["action_code"],
        "core.request.allow_agent_join"
    );
    assert_eq!(details["words"]["action"], "Allow Scout to join");
    assert_eq!(details["target"]["title"], "Scout");
    assert!(details["target"].get("title_code").is_none());
    Ok(())
}

#[tokio::test]
async fn held_agent_join_stores_coded_prompt() {
    with_postgres(async |fixture| assert_held_agent_join_coded(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_held_agent_join_coded(fixture).await.unwrap()).await;
}

async fn admit_held_join(
    state: &LibraryState,
    agent_caller: &Caller,
    agent: lorebay_core::AgentIdentity,
) -> anyhow::Result<lorebay_core::AgentAdmission> {
    state
        .run_write(async |write| {
            let resolved =
                lorebay_core::resolve_space(write.transaction(), agent_caller, SPACE).await?;
            let code = lorebay_core::agent_join_code(
                write.transaction(),
                &agent_caller.tenant_id,
                &resolved.id,
            )
            .await?;
            let held = match write
                .begin_agent_join(agent_caller, &resolved.id, "Scout", true)
                .await?
            {
                Allowance::Hold(held) => Some(held),
                _ => None,
            };
            Ok(lorebay_core::admit_named_agent(
                write,
                agent_caller,
                lorebay_core::AgentAdmissionInput {
                    graph_changed: false,
                    agent,
                    code,
                    held,
                    now: lorebay_types::now_millis().map_err(anyhow::Error::from)?,
                },
            )
            .await?)
        })
        .await
}
