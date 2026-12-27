use anyhow::Context as _;
use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AgentAdmission, AgentAdmissionInput, AgentIdentity, AgentMembershipError,
    AllowAll, Allowance, ApproveRequestOutcome, AskHostRequest, CallContext, CallTarget, Caller,
    CallerPolicy, Event, HeldJoin, HostReason, HostRequestKind, HostRequestWords, KindDecision,
    KindDecisionAsk, KindOperation, LibraryState, NewSpace, PageOptions, PersonRequest,
    PersonRequestError, PersonRequestStatus, PersonRequestTarget, Refusal, RefusalKind,
    RequestApproval, RequestDecline, RequestForm, RequestKinds, RequestNotificationRead, RouteAsk,
    SpaceChanges, SpaceRole, TaskState, TenantError, TenantKind, WaitingRequestFilters, Write,
    admit_named_agent, agent_join_code, approve_host_request, approve_request_in_namespace,
    ask_approval, ask_question, ask_request, change_space, create_space, create_space_as_owner,
    decide_agent_join_in, decline_request_in_namespace, delete_tenant, list_arrivals,
    list_waiting_requests, read_agent_admissions, read_agent_session_start_spaces,
    read_person_request_by_id, read_space, record_request_opening_if_needed, remove_agent,
    withdraw_host_request, withdraw_person_request,
};
use lorebay_http::PageSizes;
use lorebay_jobs::{InProcessLeases, JobLeases, JobRunner, ProcessRole, RunnerSettings};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_storage::{DeletionLate, ErasureRegistry, Root, Settings as StorageSettings};
use lorebay_types::SystemClock;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockBehavior, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::events::{WAIT, eventually};
use crate::space_hold::hold_for_review;

use super::super::helpers::{
    Fixture, Gate, Gates, Pause, SPACE, messages, next_pid, notification_reads, wait_for_events,
    with_postgres, with_sqlite,
};
use super::super::task_claims::StepClock;
use super::reminders::{run_reminders_cursor, stored_openings};
use super::writes::{member, person};

/// The registered catalog's words in a second catalog that no state holds.
mod unregistered {
    use lorebay_messages::Catalog;

    pub use super::messages::FILES;
    pub static MESSAGES: Catalog = Catalog::new(FILES);
}

const KIND_NAME: &str = "test.held_join";
const HOST_CODE: &str = "test.held_join";
const HOST_LINE: &str = "Agent waits for host verification.";

struct TestHeldJoinKind {
    blocking: bool,
    host: Mutex<Option<Uuid>>,
    refuses: AtomicBool,
}

impl HostRequestKind for TestHeldJoinKind {
    fn name(&self) -> &'static str {
        KIND_NAME
    }

    fn form(&self) -> RequestForm {
        RequestForm::Approval
    }

    fn blocking(&self) -> bool {
        self.blocking
    }

    fn decisions(&self) -> Vec<KindDecision> {
        vec![
            KindDecision {
                operation: KindOperation::Approve,
                label: message!(messages, "test-approve"),
                required_parts: Vec::new(),
            },
            KindDecision {
                operation: KindOperation::Decline,
                label: message!(messages, "test-decline"),
                required_parts: Vec::new(),
            },
        ]
    }

    fn route<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        ask: &'a RouteAsk,
    ) -> BoxFuture<'a, anyhow::Result<Uuid>> {
        let routed = *self.host.lock().unwrap();
        Box::pin(async move { Ok(routed.unwrap_or(ask.sponsor)) })
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn check<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<Refusal>>> {
        let refuses = self.refuses.load(Ordering::SeqCst);
        Box::pin(async move {
            Ok(refuses.then(|| Refusal {
                kind: RefusalKind::Rule,
                code: "test.host_blocked",
                sentence: Message::verbatim("Blocked by host check."),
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
            assert_eq!(decision.decider.channel, ActorChannel::Web);
            Ok(())
        })
    }
}

struct HoldPolicy {
    hold: Mutex<Option<HeldJoin>>,
}

impl CallerPolicy for HoldPolicy {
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
        let held = self.hold.lock().unwrap().clone();
        Box::pin(async move {
            Ok(match (call.target, held) {
                (CallTarget::AgentJoin { .. }, Some(held))
                    if call.new_agent || held.request.is_some() =>
                {
                    Allowance::Hold(held)
                }
                (_, Some(held))
                    if call.operation
                        == lorebay_core::CallOperation::Write(
                            lorebay_core::WriteOperation::JoinOrg,
                        )
                        && (call.new_agent || held.request.is_some()) =>
                {
                    Allowance::Hold(held)
                }
                _ => Allowance::Allowed,
            })
        })
    }
}

fn held_state(
    fixture: &Fixture,
    host: Uuid,
    blocking: bool,
    request: Option<Uuid>,
) -> (LibraryState, Arc<HoldPolicy>, Arc<TestHeldJoinKind>) {
    let kind = Arc::new(TestHeldJoinKind {
        blocking,
        host: Mutex::new(Some(host)),
        refuses: AtomicBool::new(false),
    });
    let policy = Arc::new(HoldPolicy {
        hold: Mutex::new(Some(HeldJoin {
            kind: KIND_NAME.into(),
            code: HOST_CODE,
            line: message!(messages, "test-held-join"),
            request,
        })),
    });
    let state = with_held_policy(fixture, &policy, &kind, Gates::default());
    (state, policy, kind)
}

fn with_held_policy(
    fixture: &Fixture,
    policy: &Arc<HoldPolicy>,
    kind: &Arc<TestHeldJoinKind>,
    gates: Gates,
) -> LibraryState {
    fixture.state_with(Gates {
        caller_policy: Some(policy.clone()),
        request_kinds: RequestKinds::from(vec![kind.clone() as Arc<dyn HostRequestKind>]),
        ..gates
    })
}

async fn join_held_agent(
    state: &LibraryState,
    sponsor: &Caller,
    space: &str,
    (agent_id, name, new_agent): (&str, &str, bool),
) -> anyhow::Result<(Caller, AgentAdmission)> {
    let agent = AgentIdentity {
        id: agent_id.into(),
        name: name.into(),
    };
    let agent_caller = Caller {
        agent: Some(agent.clone()),
        agent_sign_in_id: Some(Uuid::now_v7().to_string()),
        ..sponsor.clone()
    };
    let admission = state
        .run_write(async |write| {
            let resolved =
                lorebay_core::resolve_space(write.transaction(), &agent_caller, space).await?;
            let code =
                agent_join_code(write.transaction(), &agent_caller.tenant_id, &resolved.id).await?;
            let held = match write
                .begin_agent_join(&agent_caller, &resolved.id, name, new_agent)
                .await?
            {
                Allowance::Hold(held) => Some(held),
                _ => None,
            };
            admit_named_agent(
                write,
                &agent_caller,
                AgentAdmissionInput {
                    graph_changed: false,
                    agent,
                    code,
                    held,
                    now: lorebay_types::now_millis().map_err(anyhow::Error::from)?,
                },
            )
            .await
        })
        .await?;
    Ok((agent_caller, admission))
}

async fn web_host(fixture: &Fixture, username: &str) -> anyhow::Result<Caller> {
    Ok(Caller {
        channel: Some(ActorChannel::Web),
        ..person(fixture, username).await?
    })
}

#[tokio::test]
async fn held_join_records_nothing_when_reason_is_from_unregistered_catalog() {
    with_postgres(async |fixture| unregistered_reason(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| unregistered_reason(fixture).await.unwrap()).await;
}

async fn unregistered_reason(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let host_id = Uuid::parse_str(&host.person_id)?;
    let (state, policy, _) = held_state(fixture, host_id, false, None);
    *policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        code: HOST_CODE,
        line: message!(unregistered, "test-held-join"),
        request: None,
    });
    let agent_id = Uuid::now_v7().to_string();

    let joined = join_held_agent(&state, &fixture.person, SPACE, (&agent_id, "Held", true)).await;

    let Err(refused) = joined else {
        anyhow::bail!("the join succeeded");
    };
    assert!(matches!(
        refused.downcast_ref(),
        Some(AgentMembershipError::Internal(_))
    ));
    for person in [&fixture.person, &host] {
        let page = PageOptions::new(None, None, PageSizes::default())?;
        let filters = WaitingRequestFilters::default();
        let inbox = list_waiting_requests(&state, person, page, filters, None).await?;
        assert!(inbox.items.is_empty());
    }
    Ok(())
}

#[tokio::test]
async fn record_request_opening_stores_nothing_when_attached_space_is_held() {
    with_postgres(async |fixture| open_held_join(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| open_held_join(fixture).await.unwrap()).await;
}

// The host waiter is no member of the held space, so a hold told to them reads as not found.
async fn open_held_join(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let mut host = web_host(fixture, "bob").await?;
    host.channel = Some(ActorChannel::Cli);
    let host_id = Uuid::parse_str(&host.person_id)?;
    let (state, _, _) = held_state(fixture, host_id, false, None);
    let agent_id = Uuid::now_v7().to_string();
    let (_, pending) =
        join_held_agent(&state, &fixture.person, SPACE, (&agent_id, "Held", true)).await?;
    let space = read_space(&state, &fixture.person, SPACE).await?;
    let scope = lorebay_core::SpaceHoldScope::Space(Uuid::parse_str(&space.id)?);
    hold_for_review(&state, &fixture.person.tenant_id, scope).await?;
    let request = pending.request.unwrap();
    let (read, _) = read_person_request_by_id(&state, &host, &request).await?;

    record_request_opening_if_needed(&state, &host, &read, None).await?;

    assert_eq!(stored_openings(&fixture.database).await?, 0);
    Ok(())
}

#[tokio::test]
async fn held_join_is_pending_until_its_request_is_approved() {
    with_postgres(async |fixture| pending_until_approved(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| pending_until_approved(fixture).await.unwrap()).await;
}

async fn pending_until_approved(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let host_id = Uuid::parse_str(&host.person_id)?;
    let (state, _, _) = held_state(fixture, host_id, false, None);
    let agent_id = Uuid::now_v7().to_string();
    let (agent_caller, pending) =
        join_held_agent(&state, &fixture.person, SPACE, (&agent_id, "Held T7", true)).await?;
    assert_eq!(pending.state, "pending");
    assert_eq!(pending.status.as_deref(), Some(HOST_LINE));
    assert_eq!(pending.waiting_on, vec![host.person_id.clone()]);
    let r_id = pending.request.clone().unwrap();

    let (read, space) = read_person_request_by_id(&state, &host, &r_id).await?;
    assert!(space.is_none());
    assert!(read.details.key.is_none());
    assert_eq!(
        serde_json::to_value(read.details.target)?,
        json!({"kind":"agent","id":agent_id,"key":null,"short_link":null,"title":"Held T7","version":1})
    );
    assert_eq!(read.details.waits_on.unwrap().id, host.person_id);

    let is_created = |event: &Event| {
        event.kind == "request.created"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|rec| rec.id.to_string() == r_id)
    };
    let created = wait_for_events(&fixture.database, 1, is_created)
        .await?
        .into_iter()
        .filter(is_created)
        .collect::<Vec<_>>();
    assert_eq!(created.len(), 1);
    assert!(created[0].refs.space_id.is_none());
    assert_eq!(created[0].recipients, vec![host_id]);

    let refused = read_space(&state, &agent_caller, SPACE).await.unwrap_err();
    assert_eq!(refused.code(), "agent.join_waiting");
    assert_other_agent_refused(&state, &fixture.agent, &r_id).await;

    let ApproveRequestOutcome::Done(approved) = state
        .run_write(async |write| {
            approve_request_in_namespace(write, &host, &r_id, RequestApproval::default()).await
        })
        .await?
    else {
        anyhow::bail!("expected Done");
    };
    assert_eq!(
        approved.request.details.status,
        PersonRequestStatus::Resolved
    );
    let admissions = read_agent_admissions(&state, &fixture.person, &agent_id).await?;
    assert_eq!(admissions.len(), 1);
    assert_eq!(admissions[0].state, "active");
    assert_eq!(read_space(&state, &agent_caller, SPACE).await?.slug, SPACE);
    Ok(())
}

/// A request in no space is reached only by the agent that asked it.
async fn assert_other_agent_refused(state: &LibraryState, agent: &Caller, request: &str) {
    let input = RequestApproval {
        quote: Some("Let it in.".into()),
        ..RequestApproval::default()
    };
    let error = state
        .run_write(async |write| approve_request_in_namespace(write, agent, request, input).await)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "person_request.not_found");
}

#[tokio::test]
async fn held_join_keeps_asking_agent_off_its_own_request() {
    with_postgres(async |fixture| asking_agent_refused(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| asking_agent_refused(fixture).await.unwrap()).await;
}

/// The agent is already in a space, so it reaches its request in no space.
async fn asking_agent_refused(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let dock = NewSpace::new("Dock".to_owned(), None)?;
    fixture
        .state
        .run_write(async |write| create_space(write, &fixture.person, dock).await)
        .await?;
    let host = web_host(fixture, "bob").await?;
    let (state, _, _) = held_state(fixture, Uuid::parse_str(&host.person_id)?, false, None);
    let known = fixture.agent.agent.clone().unwrap();
    let identity = (known.id.as_str(), known.name.as_str(), true);
    let (agent, pending) = join_held_agent(&state, &fixture.person, "dock", identity).await?;
    let request = pending.request.unwrap();
    let input = RequestApproval {
        quote: Some("Let me in.".into()),
        ..RequestApproval::default()
    };
    let error = state
        .run_write(async |write| approve_request_in_namespace(write, &agent, &request, input).await)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.relay_not_allowed");
    Ok(())
}

#[tokio::test]
async fn declined_held_join_disconnects_the_agent_in_the_tenant() {
    with_postgres(async |fixture| decline_disconnects(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| decline_disconnects(fixture).await.unwrap()).await;
}

async fn decline_disconnects(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let (state, _, _) = held_state(fixture, Uuid::parse_str(&host.person_id)?, false, None);
    let agent_id = Uuid::now_v7().to_string();
    let (agent_caller, pending) = join_held_agent(
        &state,
        &fixture.person,
        SPACE,
        (&agent_id, "Declined T8", true),
    )
    .await?;
    let r_id = pending.request.unwrap();
    let declined = state
        .run_write(async |write| {
            decline_request_in_namespace(write, &host, &r_id, RequestDecline::default()).await
        })
        .await?;
    assert_eq!(
        declined.request.details.status,
        PersonRequestStatus::Resolved
    );
    assert_eq!(
        read_space(&state, &agent_caller, SPACE)
            .await
            .unwrap_err()
            .code(),
        "agent.declined"
    );
    let start_refused = read_agent_session_start_spaces(
        &state,
        &agent_caller,
        PageOptions::new(None, None, PageSizes::default())?,
    )
    .await
    .unwrap_err();
    assert_eq!(start_refused.code(), "agent.declined");
    assert!(
        start_refused.to_string().contains("Team"),
        "{start_refused}"
    );

    assert_declined_event(fixture, &agent_id, Some(&pending.space_id)).await?;

    state
        .run_write(async |write| {
            let allowance = write
                .begin_agent_join(&agent_caller, SPACE, "Declined T8", true)
                .await?;
            assert!(matches!(allowance, Allowance::Hold(_)));
            write.finish_without_record();
            Ok::<_, anyhow::Error>(())
        })
        .await?;
    Ok(())
}

async fn assert_declined_event(
    fixture: &Fixture,
    agent_id: &str,
    space_id: Option<&str>,
) -> anyhow::Result<()> {
    let is_declined = |event: &Event| {
        event.kind == "agent.declined"
            && event.refs.record.as_ref().map(|rec| rec.id.to_string()) == Some(agent_id.into())
    };
    let events = wait_for_events(&fixture.database, 1, is_declined).await?;
    if space_id.is_none() {
        assert!(!events.iter().any(|event| {
            event.kind == "member.removed"
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|record| record.id.to_string() == agent_id)
        }));
    }
    let declined: Vec<_> = events.into_iter().filter(is_declined).collect();
    assert_eq!(declined.len(), 1);
    assert_eq!(
        declined[0].refs.space_id,
        space_id.map(Uuid::parse_str).transpose()?
    );
    assert_eq!(
        declined[0].recipients,
        [Uuid::parse_str(&fixture.person.person_id)?]
    );
    assert_eq!(
        declined[0].metadata.get("server_ok"),
        Some(&serde_json::json!(true))
    );
    Ok(())
}

#[tokio::test]
async fn withdraw_host_request_is_refused_for_decided_and_core_requests() {
    with_postgres(async |fixture| refuses_withdrawal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_withdrawal(fixture).await.unwrap()).await;
}

async fn refuses_withdrawal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let decided = ask_host(&rig, &fixture.agent, Some(SPACE), None).await?;
    let id = decided.to_string();
    rig.state
        .run_write(async |write| {
            approve_request_in_namespace(write, &rig.host, &id, RequestApproval::default()).await
        })
        .await?;
    let tenant = &fixture.person.tenant_id;
    let late = server_withdraws(&rig.state, tenant, decided, DROPPED).await;
    assert_eq!(late.unwrap_err().code(), "request.already_decided");

    let core = ask_core_approval(&rig, fixture).await?;
    let wrong = server_withdraws(&rig.state, tenant, core, DROPPED).await;
    assert_eq!(wrong.unwrap_err().code(), "validation.failed");
    Ok(())
}

#[tokio::test]
async fn withdraw_host_request_resumes_held_task() {
    with_postgres(async |fixture| resumes_task(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| resumes_task(fixture).await.unwrap()).await;
}

async fn resumes_task(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let task = fixture.task("Held host task").await;
    let task_id = Some(task.task_id.clone());
    let asked = ask_host(&rig, &fixture.agent, Some(SPACE), task_id).await?;
    assert_eq!(fixture.read(&task).await.task.state, TaskState::Waiting);

    server_withdraws(&rig.state, &fixture.person.tenant_id, asked, DROPPED).await?;

    let resumed = fixture.read(&task).await;
    assert_eq!(resumed.task.state, TaskState::Working);
    assert!(resumed.task.state_changed_by.is_none());
    Ok(())
}

#[tokio::test]
async fn join_needing_a_lead_and_a_host_ok_waits_for_both() {
    with_postgres(async |fixture| waits_for_both(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| waits_for_both(fixture).await.unwrap()).await;
}

async fn waits_for_both(fixture: &Fixture) -> anyhow::Result<()> {
    let host = web_host(fixture, "bob").await?;
    let host_id = Uuid::parse_str(&host.person_id)?;
    let (state, _, _) = held_state(fixture, host_id, false, None);
    let space = create_space_as_owner(
        &state,
        &fixture.person,
        NewSpace::new("Both".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    let agent_id = Uuid::now_v7().to_string();
    let (_, pending) = join_held_agent(
        &state,
        &fixture.person,
        &space.id,
        (&agent_id, "Both T10", true),
    )
    .await?;
    assert!(pending.waiting_on.contains(&fixture.person.person_id));
    assert!(pending.waiting_on.contains(&host.person_id));
    let j_id = pending.request.unwrap();

    let after_lead = state
        .run_write(async |write| decide_agent_join_in(write, &fixture.person, &j_id, true).await)
        .await?;
    assert_eq!(after_lead.state, "pending");

    let inbox = list_waiting_requests(
        &state,
        &host,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    let r_id = inbox.items[0].id.clone();
    state
        .run_write(async |write| {
            approve_request_in_namespace(write, &host, &r_id, RequestApproval::default()).await
        })
        .await?;
    assert_eq!(
        read_agent_admissions(&state, &fixture.person, &agent_id).await?[0].state,
        "active"
    );
    Ok(())
}

#[tokio::test]
async fn held_join_attaches_to_an_open_request_of_its_kind() {
    with_postgres(async |fixture| attach_existing_request(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| attach_existing_request(fixture).await.unwrap()).await;
}

#[expect(
    clippy::too_many_lines,
    reason = "tests single shared host request across two spaces for both approve and decline"
)]
async fn attach_existing_request(fixture: &Fixture) -> anyhow::Result<()> {
    let host = web_host(fixture, "bob").await?;
    let host_id = Uuid::parse_str(&host.person_id)?;
    let (_, policy, kind) = held_state(fixture, host_id, false, None);
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = with_held_policy(
        fixture,
        &policy,
        &kind,
        Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        },
    );
    let space_one = create_space_as_owner(
        &state,
        &fixture.person,
        NewSpace::new("One".into(), None)?.agent_joining(false, SpaceRole::Contributor)?,
    )
    .await?;
    let space_two =
        create_space_as_owner(&state, &fixture.person, NewSpace::new("Two".into(), None)?).await?;

    let agent_a = Uuid::now_v7().to_string();
    let (asking_agent, first_a) = join_held_agent(
        &state,
        &fixture.person,
        &space_one.id,
        (&agent_a, "Attach Approve", true),
    )
    .await?;
    let r_approve = Uuid::parse_str(first_a.request.as_deref().unwrap())?;
    *policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        code: HOST_CODE,
        line: message!(messages, "test-held-join"),
        request: Some(r_approve),
    });
    let (_, second_a) = join_held_agent(
        &state,
        &fixture.person,
        &space_two.id,
        (&agent_a, "Attach Approve", false),
    )
    .await?;
    assert_eq!(
        second_a.request.as_deref(),
        Some(r_approve.to_string().as_str())
    );
    fixture.space().await;
    fixture.join_agent(&asking_agent, SPACE).await;
    let return_request = held_attachment_timeline(
        fixture,
        &state,
        &clock,
        (&host, &asking_agent),
        (&space_two.id, r_approve),
    )
    .await?;
    let is_created = |event: &Event| {
        event.kind == "request.created"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|rec| rec.id == r_approve)
    };
    assert_eq!(
        wait_for_events(&fixture.database, 1, is_created)
            .await?
            .into_iter()
            .filter(is_created)
            .count(),
        1
    );
    state
        .run_write(async |write| {
            approve_request_in_namespace(
                write,
                &host,
                &r_approve.to_string(),
                RequestApproval::default(),
            )
            .await
        })
        .await?;
    assert!(
        read_space(&state, &asking_agent, &space_two.id)
            .await
            .is_err()
    );
    lorebay_core::decide_agent_join(&state, &fixture.person, &return_request, true).await?;
    let admissions_a = read_agent_admissions(&state, &fixture.person, &agent_a).await?;
    assert!(admissions_a.iter().all(|row| row.state == "active"));

    lorebay_core::add_space_member(
        &state,
        &fixture.person,
        &space_one.id,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    let in_space = state
        .run_write(async |write| {
            ask_request(
                write,
                &caller_a_from_space(&fixture.person, &agent_a),
                AskHostRequest {
                    kind: KIND_NAME.into(),
                    space: Some(space_one.id.clone()),
                    to: host.person_id.clone(),
                    target: None,
                    words: HostRequestWords::Approval {
                        action: "In-space host check".into(),
                        values: Vec::new(),
                        meanwhile: None,
                    },
                    task_id: None,
                    blocking: None,
                },
            )
            .await
        })
        .await?;
    let in_space_id = Uuid::parse_str(&in_space.request.details.id)?;
    let space_three = create_space_as_owner(
        &state,
        &fixture.person,
        NewSpace::new("Three".into(), None)?,
    )
    .await?;
    *policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        code: HOST_CODE,
        line: message!(messages, "test-held-join"),
        request: Some(in_space_id),
    });
    let in_space_err = join_held_agent(
        &state,
        &fixture.person,
        &space_three.id,
        (&agent_a, "Attach Approve", false),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        in_space_err.downcast_ref::<lorebay_core::AgentMembershipError>(),
        Some(lorebay_core::AgentMembershipError::Internal(_))
    ));

    let ok_space = create_space_as_owner(
        &state,
        &fixture.person,
        NewSpace::new("Ok After Depart".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    *policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        code: HOST_CODE,
        line: message!(messages, "test-held-join"),
        request: None,
    });
    let agent_b = Uuid::now_v7().to_string();
    let (caller_b, first_b) = join_held_agent(
        &state,
        &fixture.person,
        &ok_space.id,
        (&agent_b, "Attach Decline", true),
    )
    .await?;
    let j_decline = first_b.request.unwrap();
    let r_decline = Uuid::parse_str(
        &list_waiting_requests(
            &state,
            &host,
            PageOptions::new(None, None, PageSizes::default())?,
            WaitingRequestFilters::default(),
            None,
        )
        .await?
        .items
        .into_iter()
        .find(|item| item.target.as_ref().map(|target| target.id.as_str()) == Some(&agent_b))
        .unwrap()
        .id,
    )?;
    *policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        code: HOST_CODE,
        line: message!(messages, "test-held-join"),
        request: Some(r_decline),
    });
    join_held_agent(
        &state,
        &fixture.person,
        &space_two.id,
        (&agent_b, "Attach Decline", false),
    )
    .await?;
    state
        .run_write(async |write| {
            decide_agent_join_in(write, &fixture.person, &j_decline, true).await
        })
        .await?;

    *policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        code: HOST_CODE,
        line: message!(messages, "test-held-join"),
        request: None,
    });
    let agent_c = Uuid::now_v7().to_string();
    let (_, _) = join_held_agent(
        &state,
        &fixture.person,
        &ok_space.id,
        (&agent_c, "Depart Rejoin Unrelated", true),
    )
    .await?;
    let r_c = Uuid::parse_str(
        &list_waiting_requests(
            &state,
            &host,
            PageOptions::new(None, None, PageSizes::default())?,
            WaitingRequestFilters::default(),
            None,
        )
        .await?
        .items
        .into_iter()
        .find(|item| item.target.as_ref().map(|target| target.id.as_str()) == Some(&agent_c))
        .unwrap()
        .id,
    )?;
    *policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        code: HOST_CODE,
        line: message!(messages, "test-held-join"),
        request: Some(r_c),
    });
    join_held_agent(
        &state,
        &fixture.person,
        &space_two.id,
        (&agent_c, "Depart Rejoin Unrelated", false),
    )
    .await?;
    remove_agent(&state, &fixture.person, &ok_space.id, &agent_c, true).await?;
    *policy.hold.lock().unwrap() = None;
    let (_, unrelated_join) = join_held_agent(
        &state,
        &fixture.person,
        &ok_space.id,
        (&agent_c, "Depart Rejoin Unrelated", false),
    )
    .await?;
    let unrelated_j = unrelated_join.request.unwrap();

    state
        .run_write(async |write| {
            decline_request_in_namespace(write, &host, &r_c.to_string(), RequestDecline::default())
                .await
        })
        .await?;
    let unrelated_after = read_agent_admissions(&state, &fixture.person, &agent_c)
        .await?
        .into_iter()
        .find(|row| row.space_id == ok_space.id)
        .unwrap();
    assert_eq!(unrelated_after.state, "pending");
    let admitted_unrelated = state
        .run_write(async |write| {
            decide_agent_join_in(write, &fixture.person, &unrelated_j, true).await
        })
        .await?;
    assert_eq!(admitted_unrelated.state, "active");

    state
        .run_write(async |write| {
            decline_request_in_namespace(
                write,
                &host,
                &r_decline.to_string(),
                RequestDecline::default(),
            )
            .await
        })
        .await?;
    let is_declined = |event: &Event| {
        event.kind == "agent.declined"
            && event.refs.record.as_ref().map(|rec| rec.id.to_string()) == Some(agent_b.clone())
    };
    let decline_spaces = wait_for_events(&fixture.database, 2, is_declined)
        .await?
        .into_iter()
        .filter(is_declined)
        .filter_map(|event| event.refs.space_id.map(|id| id.to_string()))
        .collect::<Vec<_>>();
    assert_eq!(decline_spaces.len(), 2);
    assert!(decline_spaces.contains(&ok_space.id));
    assert!(decline_spaces.contains(&space_two.id));
    let start_refused = read_agent_session_start_spaces(
        &state,
        &caller_b,
        PageOptions::new(None, None, PageSizes::default())?,
    )
    .await
    .unwrap_err();
    assert_eq!(start_refused.code(), "agent.declined");
    assert!(
        start_refused.to_string().contains(&ok_space.name),
        "{start_refused}"
    );
    Ok(())
}

fn caller_a_from_space(sponsor: &Caller, agent_id: &str) -> Caller {
    Caller {
        agent: Some(AgentIdentity {
            id: agent_id.into(),
            name: "Attach Approve".into(),
        }),
        agent_sign_in_id: Some(Uuid::now_v7().to_string()),
        ..sponsor.clone()
    }
}

async fn held_attachment_timeline(
    fixture: &Fixture,
    state: &LibraryState,
    clock: &StepClock,
    (host, agent): (&Caller, &Caller),
    (space, request): (&str, Uuid),
) -> anyhow::Result<String> {
    use lorebay_core::{SpaceHoldScope, change_space_hold};
    let id = request.to_string();
    let scope = SpaceHoldScope::Space(Uuid::parse_str(space)?);
    let tenant = &host.tenant_id;
    assert_eq!(
        read_person_request_by_id(state, agent, &id)
            .await?
            .0
            .details
            .status,
        PersonRequestStatus::Pending
    );
    lorebay_core::prepare_person_request_withdrawal(state, agent, PersonRequestTarget::Id(&id))
        .await?;
    clock.advance(3600);
    hold_for_review(state, tenant, scope).await?;
    assert_held_attachment_hidden(state, host, &id).await?;
    assert_held_withdrawal_hidden(state, agent, &id).await?;
    clock.advance(3600);
    change_space_hold(state, tenant, scope, None).await?;
    let agent_id = &agent.agent.as_ref().unwrap().id;
    remove_agent(state, &fixture.person, space, agent_id, true).await?;
    hold_for_review(state, tenant, scope).await?;
    clock.advance(9000);
    change_space_hold(state, tenant, scope, None).await?;
    let reattached = join_held_agent(
        state,
        &fixture.person,
        space,
        (agent_id, "Attach Approve", false),
    )
    .await?
    .1;
    let return_request = reattached.request.context("space approval for return")?;
    assert_ne!(return_request, id);
    run_reminders_cursor(state).await?;
    hold_for_review(state, tenant, scope).await?;
    clock.advance(3600);
    run_reminders_cursor(state).await?;
    let reminder = |event: &Event| {
        event.kind == "request.reminder_due"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == request)
    };
    assert!(
        !lorebay_core::read_events(&fixture.database, lorebay_core::Position::START, 1_000)
            .await?
            .iter()
            .any(reminder)
    );
    change_space_hold(state, tenant, scope, None).await?;
    clock.advance(1860);
    run_reminders_cursor(state).await?;
    wait_for_events(&fixture.database, 1, reminder).await?;
    Ok(return_request)
}

async fn assert_held_attachment_hidden(
    state: &LibraryState,
    host: &Caller,
    id: &str,
) -> anyhow::Result<()> {
    let held = read_person_request_by_id(state, host, id).await?.0;
    assert!(held.details.decisions.is_empty());
    assert!(held.details.held_space_detail.is_none());
    let refused = state
        .run_retrying_write(async |w| {
            approve_request_in_namespace(w, host, id, RequestApproval::default()).await
        })
        .await;
    assert!(matches!(
        refused,
        Err(PersonRequestError::Access(
            lorebay_core::SpaceAccessError::NotFound
        ))
    ));
    Ok(())
}

async fn assert_held_withdrawal_hidden(
    state: &LibraryState,
    agent: &Caller,
    id: &str,
) -> anyhow::Result<()> {
    let withdrawal = state
        .run_retrying_write(async |w| {
            withdraw_person_request(w, agent, PersonRequestTarget::Id(id), None).await
        })
        .await;
    assert!(
        matches!(withdrawal, Err(PersonRequestError::NotFound)),
        "{withdrawal:?}"
    );
    Ok(())
}

#[tokio::test]
async fn approve_and_withdraw_retry_when_attached_spaces_change_before_request_lock() {
    for withdraw_instead in [false, true] {
        with_postgres(async |fixture| {
            concurrent_attach_locks_after_request(fixture, withdraw_instead)
                .await
                .unwrap();
        })
        .await;
    }
}

async fn concurrent_attach_locks_after_request(
    fixture: &Fixture,
    withdraw_instead: bool,
) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let host_id = Uuid::parse_str(&host.person_id)?;
    let (state, policy, kind) = held_state(fixture, host_id, false, None);
    let ok_space = create_space_as_owner(
        &state,
        &fixture.person,
        NewSpace::new("LateAttach".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    let agent_id = Uuid::now_v7().to_string();
    let (agent_caller, pending_a) = join_held_agent(
        &state,
        &fixture.person,
        SPACE,
        (&agent_id, "ConcurrentAttach", true),
    )
    .await?;
    let r_id = pending_a.request.unwrap();
    *policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        code: HOST_CODE,
        line: message!(messages, "test-held-join"),
        request: Some(Uuid::parse_str(&r_id)?),
    });
    drive_concurrent_attach_race(
        fixture,
        (&state, &policy, &kind),
        (&host, &agent_caller, &ok_space.id, &agent_id, &r_id),
        withdraw_instead,
    )
    .await
}

async fn drive_concurrent_attach_race(
    fixture: &Fixture,
    (state, policy, kind): (&LibraryState, &Arc<HoldPolicy>, &Arc<TestHeldJoinKind>),
    (host, agent_caller, ok_space_id, agent_id, r_id): (&Caller, &Caller, &str, &str, &str),
    withdraw_instead: bool,
) -> anyhow::Result<()> {
    let attachment = Pause::default();
    let stale = Pause::default();
    let (report_pid, pids) = mpsc::unbounded_channel();
    let attach_state = with_held_policy(
        fixture,
        policy,
        kind,
        Gates {
            before_commit: Some(attachment.gate()),
            ..Gates::default()
        },
    );
    let parent_state = with_held_policy(
        fixture,
        policy,
        kind,
        Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        },
    );
    let attaching = join_held_agent(
        &attach_state,
        &fixture.person,
        ok_space_id,
        (agent_id, "ConcurrentAttach", false),
    );
    let parent = async {
        attachment.reached().await;
        run_parent_lock_target(
            &parent_state,
            (host, agent_caller, r_id),
            withdraw_instead,
            stale.gate(),
        )
        .await
    };
    let locking = check_retry_lock_order(
        fixture,
        (&attachment, &stale),
        (ok_space_id, agent_id, r_id),
        pids,
    );
    let ((_, attached), (), ()) = tokio::try_join!(attaching, parent, locking)?;
    assert_race_outcome(
        fixture,
        state,
        (agent_id, &attached.request.unwrap()),
        withdraw_instead,
    )
    .await
}

async fn run_parent_lock_target(
    state: &LibraryState,
    (host, agent, request): (&Caller, &Caller, &str),
    withdraw: bool,
    stale: Arc<Gate>,
) -> anyhow::Result<()> {
    state
        .run_retrying_write(async |write| {
            let result = if withdraw {
                withdraw_person_request(write, agent, PersonRequestTarget::Id(request), None)
                    .await
                    .map(|_| ())
            } else {
                approve_request_in_namespace(write, host, request, RequestApproval::default())
                    .await
                    .map(|_| ())
            };
            if matches!(result, Err(PersonRequestError::StalePlan)) {
                stale.hold().await?;
            }
            result
        })
        .await?;
    Ok(())
}

async fn check_retry_lock_order(
    fixture: &Fixture,
    (attachment, stale): (&Pause, &Pause),
    (space, agent, request): (&str, &str, &str),
    mut pids: mpsc::UnboundedReceiver<i32>,
) -> anyhow::Result<()> {
    fixture.wait_for_lock(next_pid(&mut pids).await).await;
    attachment.release();
    stale.reached().await;
    let blocker = fixture.database.begin().await?;
    let lock = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("member"))
        .and_where(Expr::col(Alias::new("space_id")).eq(Uuid::parse_str(space)?))
        .and_where(Expr::col(Alias::new("agent_id")).eq(Uuid::parse_str(agent)?))
        .lock_exclusive()
        .to_owned();
    assert!(blocker.query_one(&lock).await?.is_some());
    stale.release();
    fixture.wait_for_lock(next_pid(&mut pids).await).await;
    assert_parent_lockable(fixture, Uuid::parse_str(request)?).await?;
    blocker.rollback().await?;
    Ok(())
}

async fn assert_parent_lockable(fixture: &Fixture, request: Uuid) -> anyhow::Result<()> {
    let probe = fixture.database.begin().await?;
    let lock = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("space_person_request"))
        .and_where(Expr::col(Alias::new("id")).eq(request))
        .lock_with_behavior(LockType::Update, LockBehavior::Nowait)
        .to_owned();
    assert!(probe.query_one(&lock).await?.is_some());
    probe.rollback().await?;
    Ok(())
}

async fn assert_race_outcome(
    fixture: &Fixture,
    state: &LibraryState,
    (agent_id, lead_request): (&str, &str),
    withdrawn: bool,
) -> anyhow::Result<()> {
    let decision = state
        .run_write(async |write| {
            decide_agent_join_in(write, &fixture.person, lead_request, true).await
        })
        .await;
    if withdrawn {
        assert!(matches!(
            decision,
            Err(lorebay_core::AgentMembershipError::Withdrawn(_))
        ));
        let admissions = read_agent_admissions(state, &fixture.person, agent_id).await?;
        assert!(admissions.iter().all(|row| row.state == "removed"));
    } else {
        assert_eq!(decision?.state, "active");
    }
    Ok(())
}

#[tokio::test]
async fn join_request_events_carry_approval_kind_without_words() {
    with_postgres(async |fixture| join_events_scenario(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| join_events_scenario(fixture).await.unwrap()).await;
}

async fn join_events_scenario(fixture: &Fixture) -> anyhow::Result<()> {
    let (req_a, req_b) = run_join_event_lifecycle(fixture).await?;
    let events = lorebay_core::read_events(&fixture.database, lorebay_core::Position::START, 500)
        .await?
        .into_iter()
        .filter(|event| {
            event.kind.starts_with("request.")
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|r| r.id.to_string() == req_a || r.id.to_string() == req_b)
        })
        .collect::<Vec<_>>();
    let kinds: Vec<_> = events.iter().map(|e| e.kind.as_str()).collect();
    for expected in [
        "request.created",
        "request.passed_on",
        "request.withdrawn",
        "request.resolved",
    ] {
        assert!(kinds.contains(&expected), "missing {expected} in {kinds:?}");
    }
    for event in &events {
        assert_eq!(event.metadata["kind"], "approval");
        for forbidden in ["words", "text", "action", "values"] {
            assert!(
                event.metadata.get(forbidden).is_none(),
                "{forbidden} in {:?}",
                event.metadata
            );
        }
    }
    Ok(())
}

async fn join_event_space(
    fixture: &Fixture,
) -> anyhow::Result<(lorebay_core::Space, Caller, Caller, Caller)> {
    let bob = person(fixture, "bob").await?;
    let carol = person(fixture, "carol").await?;
    let dave = person(fixture, "dave").await?;
    let space = create_space_as_owner(
        &fixture.state,
        &bob,
        NewSpace::new("Events".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    lorebay_core::add_space_member(&fixture.state, &bob, &space.id, "carol", SpaceRole::Owner)
        .await?;
    lorebay_core::add_space_member(
        &fixture.state,
        &bob,
        &space.id,
        "dave",
        SpaceRole::Contributor,
    )
    .await?;
    Ok((space, bob, carol, dave))
}

async fn run_join_event_lifecycle(fixture: &Fixture) -> anyhow::Result<(String, String)> {
    let (space, bob, carol, dave) = join_event_space(fixture).await?;
    let id_a = Uuid::now_v7().to_string();
    let (asking_agent, join) =
        join_held_agent(&fixture.state, &dave, &space.id, (&id_a, "Ev A", true)).await?;
    let req_a = join.request.unwrap();
    let scope = lorebay_core::SpaceHoldScope::Space(Uuid::parse_str(&space.id)?);
    let tenant = &dave.tenant_id;
    hold_for_review(&fixture.state, tenant, scope).await?;
    assert_held_withdrawal_hidden(&fixture.state, &asking_agent, &req_a).await?;
    lorebay_core::change_space_hold(&fixture.state, tenant, scope, None).await?;
    let waiter = read_person_request_by_id(&fixture.state, &bob, &req_a)
        .await?
        .0
        .details
        .waits_on
        .unwrap();
    let (waiter_name, actor) = if waiter.id == bob.person_id {
        ("bob", carol)
    } else {
        ("carol", bob)
    };
    lorebay_core::remove_space_member(
        &fixture.state,
        &actor,
        &space.slug,
        waiter_name,
        lorebay_core::RemovalConfirmation::Confirmed,
    )
    .await?;
    remove_agent(&fixture.state, &actor, &space.slug, &id_a, true).await?;
    let id_b = Uuid::now_v7().to_string();
    let req_b = join_held_agent(&fixture.state, &dave, &space.slug, (&id_b, "Ev B", true))
        .await?
        .1
        .request
        .unwrap();
    let web_actor = Caller {
        channel: Some(ActorChannel::Web),
        ..actor
    };
    fixture
        .state
        .run_write(async |w| decide_agent_join_in(w, &web_actor, &req_b, true).await)
        .await?;
    wait_for_events(&fixture.database, 1, |e| {
        e.kind == "request.resolved"
            && e.refs
                .record
                .as_ref()
                .is_some_and(|r| r.id.to_string() == req_b)
    })
    .await?;
    Ok((req_a, req_b))
}

#[tokio::test]
async fn deleted_org_rows_are_removed_when_it_held_a_join() {
    with_postgres(async |fixture| held_join_org_removed(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| held_join_org_removed(fixture).await.unwrap()).await;
}

/// The host request names no space, and it must not keep the org's rows.
async fn held_join_org_removed(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let (state, _, _) = held_state(fixture, Uuid::parse_str(&host.person_id)?, false, None);
    let agent = Uuid::now_v7().to_string();
    let identity = (agent.as_str(), "Held", true);
    join_held_agent(&state, &fixture.person, SPACE, identity).await?;
    join_held_org(
        &state,
        &fixture.person,
        AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Harbor".into(),
        },
    )
    .await?;
    let registry = ErasureRegistry::new(lorebay_core::tenant_purge_functions(), Vec::new())?;
    let org = &fixture.person.tenant_id;
    let delete = async || {
        state
            .run_write(async |write| {
                delete_tenant(write, None, org, TenantKind::Org, &registry).await
            })
            .await
    };
    delete().await?;

    let purge = lorebay_storage::jobs(
        fixture.streams.blobs.clone(),
        registry.clone(),
        Root::new("lorebay")?,
        Arc::new(SystemClock),
        (&StorageSettings::default(), DeletionLate::default()),
    );
    let settings = RunnerSettings::builder()
        .database(fixture.runtime.clone())
        .leases(Arc::new(InProcessLeases::default()) as Arc<dyn JobLeases>)
        .roles(vec![ProcessRole::Work])
        .parts(Arc::default())
        .build();
    let runner = JobRunner::start(settings, purge).await?;
    // A repeated deletion answers not found only once the org's tenant row is gone.
    assert!(
        eventually(WAIT, async || matches!(
            delete().await,
            Err(TenantError::NotFound)
        ))
        .await
    );
    runner.stop().await;
    Ok(())
}

const SERVER_CODE: &str = "plan_covers";
const SERVER_WORDS: &str = "Acme's plan covers it now.";
const DROPPED: &str = "Acme stopped asking for this OK, so Echo can't work there.";

/// A library whose Host holds each new join for Bob's OK.
struct Rig {
    state: LibraryState,
    policy: Arc<HoldPolicy>,
    kind: Arc<TestHeldJoinKind>,
    host: Caller,
}

async fn bob_holds(fixture: &Fixture) -> anyhow::Result<Rig> {
    let host = web_host(fixture, "bob").await?;
    let (state, policy, kind) = held_state(fixture, Uuid::parse_str(&host.person_id)?, false, None);
    Ok(Rig {
        state,
        policy,
        kind,
        host,
    })
}

/// A new agent named Echo and the request its join to `space` waits on.
async fn join_echo(fixture: &Fixture, rig: &Rig, space: &str) -> anyhow::Result<(Caller, String)> {
    let id = Uuid::now_v7().to_string();
    let (agent, pending) =
        join_held_agent(&rig.state, &fixture.person, space, (&id, "Echo", true)).await?;
    Ok((agent, pending.request.context("a pending join")?))
}

/// A space whose lead OKs each agent, so a held join there waits for two.
async fn ops_space(fixture: &Fixture, rig: &Rig) -> anyhow::Result<String> {
    let space = create_space_as_owner(
        &rig.state,
        &fixture.person,
        NewSpace::new("Ops".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    Ok(space.id)
}

/// Bob's request holding the agent's join.
async fn held_request(rig: &Rig, agent: &Caller) -> anyhow::Result<Uuid> {
    let id = &agent.agent.as_ref().context("an agent")?.id;
    let inbox = list_waiting_requests(
        &rig.state,
        &rig.host,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    let item = inbox
        .items
        .into_iter()
        .find(|item| item.target.as_ref().is_some_and(|target| &target.id == id))
        .context("Bob's request for the join")?;
    Ok(Uuid::parse_str(&item.id)?)
}

async fn server_approves(
    state: &LibraryState,
    tenant: &str,
    request: Uuid,
) -> Result<PersonRequest, PersonRequestError> {
    state
        .run_retrying_write(async |write| {
            let reason = HostReason {
                code: SERVER_CODE,
                words: lorebay_messages::message!(
                    messages,
                    "plan-covers",
                    words = MessageValue::Text(SERVER_WORDS.into())
                ),
            };
            approve_host_request(write, tenant, request, reason).await
        })
        .await
}

async fn server_withdraws(
    state: &LibraryState,
    tenant: &str,
    request: Uuid,
    words: &str,
) -> Result<PersonRequest, PersonRequestError> {
    state
        .run_retrying_write(async |write| {
            let reason = HostReason {
                code: "plan_ended",
                words: lorebay_messages::message!(
                    messages,
                    "plan-ended",
                    words = MessageValue::Text(words.into())
                ),
            };
            withdraw_host_request(write, tenant, request, reason).await
        })
        .await
}

async fn agent_withdraws(
    rig: &Rig,
    agent: &Caller,
    request: &str,
) -> Result<PersonRequestStatus, PersonRequestError> {
    let withdrawn = rig
        .state
        .run_retrying_write(async |write| {
            withdraw_person_request(write, agent, PersonRequestTarget::Id(request), None).await
        })
        .await?;
    Ok(withdrawn.details.status)
}

/// A request the Host's kind asks of Bob itself, in a space or in none.
async fn ask_host(
    rig: &Rig,
    agent: &Caller,
    space: Option<&str>,
    task_id: Option<lorebay_types::Secret<String>>,
) -> anyhow::Result<Uuid> {
    let asked = rig
        .state
        .run_write(async |write| {
            let input = AskHostRequest {
                kind: KIND_NAME.into(),
                space: space.map(str::to_owned),
                to: rig.host.person_id.clone(),
                target: None,
                words: HostRequestWords::Approval {
                    action: "Host check".into(),
                    values: Vec::new(),
                    meanwhile: None,
                },
                blocking: task_id.as_ref().map(|_| true),
                task_id,
            };
            ask_request(write, agent, input).await
        })
        .await?;
    Ok(Uuid::parse_str(&asked.request.details.id)?)
}

async fn ask_core_approval(rig: &Rig, fixture: &Fixture) -> anyhow::Result<Uuid> {
    let asked = rig
        .state
        .run_write(async |write| {
            let input = lorebay_core::AskApproval::builder()
                .to(&rig.host.person_id)
                .action("Core approval")
                .build();
            ask_approval(write, &fixture.agent, SPACE, input).await
        })
        .await?;
    Ok(Uuid::parse_str(&asked.request.details.id)?)
}

async fn request_status(
    rig: &Rig,
    reader: &Caller,
    request: &str,
) -> anyhow::Result<PersonRequestStatus> {
    let (read, _) = read_person_request_by_id(&rig.state, reader, request).await?;
    Ok(read.details.status)
}

/// The state of the agent's one membership.
async fn membership(rig: &Rig, fixture: &Fixture, agent: &Caller) -> anyhow::Result<String> {
    let id = &agent.agent.as_ref().context("an agent")?.id;
    let admissions = read_agent_admissions(&rig.state, &fixture.person, id).await?;
    assert_eq!(admissions.len(), 1);
    Ok(admissions[0].state.clone())
}

async fn assert_refused(rig: &Rig, agent: &Caller, space: &str, code: &str, sentence: &str) {
    let error = read_space(&rig.state, agent, space).await.unwrap_err();
    assert_eq!((error.code(), error.to_string().as_str()), (code, sentence));
}

async fn assert_one_server_approval(fixture: &Fixture, request: Uuid) -> anyhow::Result<()> {
    let resolved = |event: &Event| {
        event.kind == "request.resolved"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == request)
    };
    let events: Vec<_> = wait_for_events(&fixture.database, 1, resolved)
        .await?
        .into_iter()
        .filter(resolved)
        .collect();
    assert_eq!(events.len(), 1);
    assert!(events[0].actor.is_none());
    assert_eq!(events[0].metadata.get("cause"), Some(&json!(SERVER_CODE)));
    Ok(())
}

#[tokio::test]
async fn approve_host_request_admits_agent_when_no_other_ok_waits() {
    with_postgres(async |fixture| server_admits(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| server_admits(fixture).await.unwrap()).await;
}

async fn server_admits(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    let (agent, request) = join_echo(fixture, &rig, SPACE).await?;
    let request = Uuid::parse_str(&request)?;
    // A kind that refuses every decision shows the server's approval asks it nothing.
    rig.kind.refuses.store(true, Ordering::SeqCst);
    // The first read opens the session's cursor, past which arrivals are delivered.
    assert!(
        list_arrivals(&rig.state, &agent, None)
            .await?
            .items
            .is_empty()
    );

    let approved = server_approves(&rig.state, &fixture.person.tenant_id, request).await?;

    assert_eq!(approved.details.status, PersonRequestStatus::Resolved);
    let resolution = approved.details.resolution.context("a resolution")?;
    assert!(resolution.by.is_none());
    assert_eq!(resolution.outcome, SERVER_WORDS);
    assert!(resolution.channel_code.is_none());
    assert!(resolution.channel_values.is_empty());
    assert_eq!(read_space(&rig.state, &agent, SPACE).await?.slug, SPACE);
    let at = resolution.resolved_at.0.format("%-I:%M %p");
    let arrivals = list_arrivals(&rig.state, &agent, None).await?;
    let words: Vec<_> = arrivals
        .items
        .iter()
        .filter_map(|item| item.words.as_deref())
        .collect();
    let told = format!("\u{201c}Allow Echo to join\u{201d} was approved at {at}: {SERVER_WORDS}");
    assert_eq!(words, [told]);
    assert_one_server_approval(fixture, request).await
}

#[tokio::test]
async fn approve_host_request_keeps_agent_waiting_when_lead_ok_is_open() {
    with_postgres(async |fixture| waits_for_lead(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| waits_for_lead(fixture).await.unwrap()).await;
}

async fn waits_for_lead(fixture: &Fixture) -> anyhow::Result<()> {
    let rig = bob_holds(fixture).await?;
    let ops = ops_space(fixture, &rig).await?;
    let (agent, lead) = join_echo(fixture, &rig, &ops).await?;
    let held = held_request(&rig, &agent).await?;

    server_approves(&rig.state, &fixture.person.tenant_id, held).await?;

    assert_eq!(membership(&rig, fixture, &agent).await?, "pending");
    rig.state
        .run_write(async |write| decide_agent_join_in(write, &fixture.person, &lead, true).await)
        .await?;
    assert_eq!(membership(&rig, fixture, &agent).await?, "active");
    Ok(())
}

#[tokio::test]
async fn approve_host_request_is_refused_when_core_did_not_open_the_request() {
    with_postgres(async |fixture| not_held_by_core(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| not_held_by_core(fixture).await.unwrap()).await;
}

async fn not_held_by_core(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let approval = ask_core_approval(&rig, fixture).await?;
    let question = ask_core_question(&rig, fixture).await?;
    let ops = ops_space(fixture, &rig).await?;
    let (_, lead) = join_echo(fixture, &rig, &ops).await?;
    let asked = ask_host(&rig, &fixture.agent, Some(SPACE), None).await?;
    let attached = ask_host_and_attach(fixture, &rig).await?;
    let person = &fixture.person;
    let rows = [
        ("an Approval", approval, person),
        ("a Question", question, person),
        ("a lead's join request", Uuid::parse_str(&lead)?, person),
        ("a Host kind's own request", asked, person),
        ("an own request a join attached to", attached, &rig.host),
    ];
    for (row, request, reader) in rows {
        let refused = server_approves(&rig.state, &person.tenant_id, request).await;
        assert_eq!(refused.unwrap_err().code(), "validation.failed", "{row}");
        let status = request_status(&rig, reader, &request.to_string()).await?;
        assert_eq!(status, PersonRequestStatus::Pending, "{row}");
    }
    Ok(())
}

async fn ask_core_question(rig: &Rig, fixture: &Fixture) -> anyhow::Result<Uuid> {
    let input = json!({"to": rig.host.person_id, "question": "Which region?"});
    let input: lorebay_core::AskQuestion = serde_json::from_value(input)?;
    let asked = rig
        .state
        .run_write(async |write| ask_question(write, &fixture.agent, SPACE, input).await)
        .await?;
    Ok(Uuid::parse_str(&asked.request.details.id)?)
}

/// The agent's own request in no space, which a later held join then names.
async fn ask_host_and_attach(fixture: &Fixture, rig: &Rig) -> anyhow::Result<Uuid> {
    let own = ask_host(rig, &fixture.agent, None, None).await?;
    *rig.policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        code: HOST_CODE,
        line: message!(messages, "test-held-join"),
        request: Some(own),
    });
    let two = create_space_as_owner(
        &rig.state,
        &fixture.person,
        NewSpace::new("Two".into(), None)?,
    )
    .await?;
    let agent = fixture.agent.agent.as_ref().context("an agent")?;
    let identity = (agent.id.as_str(), agent.name.as_str(), false);
    let (_, joined) = join_held_agent(&rig.state, &fixture.person, &two.id, identity).await?;
    assert_eq!(joined.request, Some(own.to_string()));
    Ok(own)
}

#[tokio::test]
async fn withdraw_host_request_ends_the_held_join() {
    with_postgres(async |fixture| server_ends_join(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| server_ends_join(fixture).await.unwrap()).await;
}

async fn server_ends_join(fixture: &Fixture) -> anyhow::Result<()> {
    let rig = bob_holds(fixture).await?;
    let ops = ops_space(fixture, &rig).await?;
    let (agent, lead) = join_echo(fixture, &rig, &ops).await?;
    let held = held_request(&rig, &agent).await?;
    let tenant = &fixture.person.tenant_id;

    let withdrawn = server_withdraws(&rig.state, tenant, held, DROPPED).await?;

    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(withdrawn.details.cause.as_deref(), Some("plan_ended"));
    assert_eq!(membership(&rig, fixture, &agent).await?, "removed");
    let closed = request_status(&rig, &fixture.person, &lead).await?;
    assert_eq!(closed, PersonRequestStatus::Withdrawn);
    let late = person_approves(&rig.state, &fixture.person, lead.parse()?).await;
    let late = late.unwrap_err().to_string();
    assert!(
        late.starts_with("Nothing was recorded. R-1 was withdrawn at "),
        "{late}"
    );
    let told = format!("Echo's request to join Ops was withdrawn: {DROPPED}");
    assert_refused(&rig, &agent, "ops", "agent.declined", &told).await;
    let repeat = server_withdraws(&rig.state, tenant, held, "Another reason.").await?;
    assert_eq!(repeat.details.status, PersonRequestStatus::Withdrawn);
    assert_refused(&rig, &agent, "ops", "agent.declined", &told).await;
    Ok(())
}

#[tokio::test]
async fn late_approval_of_declined_sibling_join_keeps_server_cause() {
    with_postgres(async |fixture| declined_sibling_receipt(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| declined_sibling_receipt(fixture).await.unwrap()).await;
}

async fn declined_sibling_receipt(fixture: &Fixture) -> anyhow::Result<()> {
    let rig = bob_holds(fixture).await?;
    let ops = ops_space(fixture, &rig).await?;
    let (agent, lead) = join_echo(fixture, &rig, &ops).await?;
    let held = held_request(&rig, &agent).await?;

    rig.state
        .run_write(async |write| {
            decline_request_in_namespace(write, &fixture.person, &lead, RequestDecline::default())
                .await
        })
        .await?;

    let late = person_approves(&rig.state, &rig.host, held).await;
    let message = late.unwrap_err().to_string();
    assert!(
        message.ends_with("was withdrawn: agent declined."),
        "{message}"
    );
    assert!(!message.contains("Echo withdrew"), "{message}");
    Ok(())
}

#[tokio::test]
async fn withdraw_request_by_agent_ends_the_held_join_without_a_reason() {
    with_postgres(async |fixture| agent_ends_join(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| agent_ends_join(fixture).await.unwrap()).await;
}

async fn agent_ends_join(fixture: &Fixture) -> anyhow::Result<()> {
    let rig = bob_holds(fixture).await?;
    let ops = ops_space(fixture, &rig).await?;
    let told = "Echo's request to join Ops was withdrawn.";

    let (agent, lead) = join_echo(fixture, &rig, &ops).await?;
    let held = held_request(&rig, &agent).await?.to_string();
    assert_withdraws_twice(&rig, &agent, &held).await?;
    assert_refused(&rig, &agent, "ops", "agent.declined", told).await;
    let other = request_status(&rig, &fixture.person, &lead).await?;
    assert_eq!(other, PersonRequestStatus::Withdrawn);

    let (agent, lead) = join_echo(fixture, &rig, &ops).await?;
    let held = held_request(&rig, &agent).await?.to_string();
    assert_withdraws_twice(&rig, &agent, &lead).await?;
    assert_refused(&rig, &agent, "ops", "agent.declined", told).await;
    let other = request_status(&rig, &rig.host, &held).await?;
    assert_eq!(other, PersonRequestStatus::Withdrawn);

    // A join no Host held stays what it was: the agent is simply in no space.
    *rig.policy.hold.lock().unwrap() = None;
    let (agent, lead) = join_echo(fixture, &rig, &ops).await?;
    assert_withdraws_twice(&rig, &agent, &lead).await?;
    let error = read_space(&rig.state, &agent, "ops").await.unwrap_err();
    assert_eq!(error.code(), "agent.no_space");
    Ok(())
}

async fn assert_withdraws_twice(rig: &Rig, agent: &Caller, request: &str) -> anyhow::Result<()> {
    for _ in 0..2 {
        let status = agent_withdraws(rig, agent, request).await?;
        assert_eq!(status, PersonRequestStatus::Withdrawn);
    }
    Ok(())
}

#[tokio::test]
async fn archived_space_keeps_its_refusal_when_it_ended_a_held_join() {
    with_postgres(async |fixture| archive_ends_join(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| archive_ends_join(fixture).await.unwrap()).await;
}

async fn archive_ends_join(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    let (agent, _) = join_echo(fixture, &rig, SPACE).await?;

    lorebay_core::archive_space(&rig.state, &fixture.person, SPACE, true).await?;

    let error = read_space(&rig.state, &agent, SPACE).await.unwrap_err();
    assert_eq!(error.code(), "space.archived");
    Ok(())
}

#[tokio::test]
async fn approve_host_request_admits_once_when_sent_twice() {
    with_postgres(async |fixture| {
        approves_twice(fixture).await.unwrap();
    })
    .await;
    with_postgres(async |fixture| approves_at_once(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| approves_twice(fixture).await.unwrap()).await;
}

async fn approves_twice(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    let (agent, request) = join_echo(fixture, &rig, SPACE).await?;
    let request = Uuid::parse_str(&request)?;
    let tenant = &fixture.person.tenant_id;
    let (first, second) = tokio::join!(
        server_approves(&rig.state, tenant, request),
        server_approves(&rig.state, tenant, request),
    );
    let third = server_approves(&rig.state, tenant, request).await;
    for approved in [first, second, third] {
        assert_eq!(approved?.details.status, PersonRequestStatus::Resolved);
    }
    assert_eq!(membership(&rig, fixture, &agent).await?, "active");
    assert_one_server_approval(fixture, request).await
}

/// The second approval waits on the first one's row lock.
async fn approves_at_once(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    let (_, request) = join_echo(fixture, &rig, SPACE).await?;
    let request = Uuid::parse_str(&request)?;
    let tenant = &fixture.person.tenant_id;
    let commit = Pause::default();
    let (first, second, mut pids) = race_states(fixture, &rig, &commit);
    let waiting = async {
        commit.reached().await;
        server_approves(&second, tenant, request).await
    };
    let released = async {
        fixture.wait_for_lock(next_pid(&mut pids).await).await;
        commit.release();
        Ok(())
    };
    let (first, second, ()) =
        tokio::try_join!(server_approves(&first, tenant, request), waiting, released)?;
    assert_eq!(
        first.details.decisions.len(),
        second.details.decisions.len()
    );
    assert_one_server_approval(fixture, request).await
}

/// A state whose commit waits at `commit`, and one that reports the backend it writes on.
fn race_states(
    fixture: &Fixture,
    rig: &Rig,
    commit: &Pause,
) -> (LibraryState, LibraryState, mpsc::UnboundedReceiver<i32>) {
    let (report_pid, pids) = mpsc::unbounded_channel();
    let gates = Gates {
        before_commit: Some(commit.gate()),
        ..Gates::default()
    };
    let first = with_held_policy(fixture, &rig.policy, &rig.kind, gates);
    let gates = Gates {
        report_pid: Some(report_pid),
        ..Gates::default()
    };
    let second = with_held_policy(fixture, &rig.policy, &rig.kind, gates);
    (first, second, pids)
}

#[tokio::test]
async fn approve_request_and_approve_host_request_record_one_decision() {
    for server_first in [true, false] {
        with_postgres(async |fixture| {
            person_and_server_race(fixture, server_first).await.unwrap();
        })
        .await;
        with_sqlite(async |fixture, _| {
            person_and_server_in_turn(fixture, server_first)
                .await
                .unwrap();
        })
        .await;
    }
}

async fn person_approves(
    state: &LibraryState,
    host: &Caller,
    request: Uuid,
) -> Result<(), PersonRequestError> {
    let id = request.to_string();
    state
        .run_retrying_write(async |write| {
            approve_request_in_namespace(write, host, &id, RequestApproval::default()).await
        })
        .await?;
    Ok(())
}

async fn person_and_server_in_turn(fixture: &Fixture, server_first: bool) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    let (_, request) = join_echo(fixture, &rig, SPACE).await?;
    let request = Uuid::parse_str(&request)?;
    let tenant = &fixture.person.tenant_id;
    if !server_first {
        person_approves(&rig.state, &rig.host, request).await?;
        let late = server_approves(&rig.state, tenant, request).await;
        assert_eq!(late.unwrap_err().code(), "request.already_decided");
        return Ok(());
    }
    let approved = server_approves(&rig.state, tenant, request).await?;
    let resolution = approved.details.resolution.context("a resolution")?;
    let late = person_approves(&rig.state, &rig.host, request)
        .await
        .unwrap_err();
    assert_eq!(late.code(), "request.already_decided");
    let at = resolution.resolved_at.0.format("%-I:%M %p");
    let told = format!(
        "Nothing new was recorded. \u{201c}Allow Echo to join\u{201d} was already approved at \
         {at}: '{SERVER_WORDS}'."
    );
    assert_eq!(late.to_string(), told);
    Ok(())
}

async fn person_and_server_race(fixture: &Fixture, server_first: bool) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    let (_, request) = join_echo(fixture, &rig, SPACE).await?;
    let request = Uuid::parse_str(&request)?;
    let tenant = &fixture.person.tenant_id;
    let commit = Pause::default();
    let (first, second, mut pids) = race_states(fixture, &rig, &commit);
    let decide = async |state: &LibraryState, server: bool| {
        if server {
            server_approves(state, tenant, request).await.map(|_| ())
        } else {
            person_approves(state, &rig.host, request).await
        }
    };
    let waiting = async {
        commit.reached().await;
        decide(&second, !server_first).await
    };
    let released = async {
        fixture.wait_for_lock(next_pid(&mut pids).await).await;
        commit.release();
    };
    let (won, lost, ()) = tokio::join!(decide(&first, server_first), waiting, released);
    won?;
    assert_eq!(lost.unwrap_err().code(), "request.already_decided");
    Ok(())
}

#[tokio::test]
async fn approve_host_request_admits_agent_to_original_space_after_rename() {
    with_postgres(async |fixture| reused_slug(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| reused_slug(fixture).await.unwrap()).await;
}

async fn reused_slug(fixture: &Fixture) -> anyhow::Result<()> {
    let rig = bob_holds(fixture).await?;
    let owner = &fixture.person;
    let original =
        create_space_as_owner(&rig.state, owner, NewSpace::new("Ops".into(), None)?).await?;
    let (agent, request) = join_echo(fixture, &rig, &original.id).await?;
    let renamed = SpaceChanges::new(None, None, Some("old-ops".into()), None, None)?;
    rig.state
        .run_write(async |write| change_space(write, owner, "ops", renamed).await)
        .await?;
    assert!(matches!(
        create_space_as_owner(&rig.state, owner, NewSpace::new("Ops".into(), None)?).await,
        Err(lorebay_core::SpaceError::SlugTaken { ref slug, .. }) if slug == "ops"
    ));

    let request = Uuid::parse_str(&request)?;
    server_approves(&rig.state, &owner.tenant_id, request).await?;

    let id = &agent.agent.as_ref().context("an agent")?.id;
    let admissions = read_agent_admissions(&rig.state, owner, id).await?;
    assert_eq!(admissions.len(), 1);
    assert_eq!(admissions[0].space_id, original.id);
    assert_eq!(admissions[0].state, "active");
    let retained = read_space(&rig.state, owner, "ops").await?;
    assert_eq!(retained.id, original.id);
    Ok(())
}

#[tokio::test]
async fn refusal_tells_the_latest_ending_when_agent_joined_again() {
    with_postgres(async |fixture| latest_ending(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| latest_ending(fixture).await.unwrap()).await;
}

async fn latest_ending(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    let tenant = &fixture.person.tenant_id;
    let agent_id = Uuid::now_v7().to_string();
    let identity = (agent_id.as_str(), "Echo", true);
    for words in ["Acme paused this.", "Acme ended this."] {
        let (agent, _) = join_held_agent(&rig.state, &fixture.person, SPACE, identity).await?;
        let held = held_request(&rig, &agent).await?;
        server_withdraws(&rig.state, tenant, held, words).await?;
        let told = format!("Echo's request to join Team was withdrawn: {words}");
        assert_refused(&rig, &agent, SPACE, "agent.declined", &told).await;
    }
    let (agent, pending) = join_held_agent(&rig.state, &fixture.person, SPACE, identity).await?;
    let request = pending.request.context("a pending join")?;
    rig.state
        .run_write(async |write| {
            decline_request_in_namespace(write, &rig.host, &request, RequestDecline::default())
                .await
        })
        .await?;
    let told = "Echo's join to Team was declined.";
    assert_refused(&rig, &agent, SPACE, "agent.declined", told).await;
    Ok(())
}

#[tokio::test]
async fn join_notification_names_agent_person_for_lead() {
    with_postgres(async |fixture| lead_told_of_join(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| lead_told_of_join(fixture).await.unwrap()).await;
}

async fn lead_told_of_join(fixture: &Fixture) -> anyhow::Result<()> {
    let (state, lead) = (&fixture.state, &fixture.person);
    let space = NewSpace::new("Ops".into(), None)?.agent_joining(true, SpaceRole::Viewer)?;
    let space = create_space_as_owner(state, lead, space).await?;
    let bob = person(fixture, "bob").await?;
    lorebay_core::add_space_member(state, lead, &space.id, "bob", SpaceRole::Contributor).await?;
    let agent_id = Uuid::now_v7().to_string();
    let harbor = Caller {
        agent: Some(AgentIdentity {
            id: agent_id.clone(),
            name: "Harbor".into(),
        }),
        ..bob.clone()
    };
    fixture.join_agent(&harbor, &space.id).await;
    let admission = read_agent_admissions(state, &bob, &agent_id)
        .await?
        .remove(0);
    let id = Uuid::parse_str(&admission.request.context("join request")?)?;
    let read = notification_reads(fixture, (&AllowAll, lead), &[id]).await?;
    let Some(RequestNotificationRead::Open(facts)) = read.get(&id) else {
        anyhow::bail!("{read:?}");
    };
    assert_eq!(facts.words, "bob's Harbor's request to work in Ops");
    Ok(())
}

async fn join_held_org(
    state: &LibraryState,
    sponsor: &Caller,
    agent: AgentIdentity,
) -> anyhow::Result<(Caller, lorebay_core::OrgAdmission)> {
    let caller = Caller {
        agent: Some(agent.clone()),
        agent_sign_in_id: Some(Uuid::now_v7().to_string()),
        ..sponsor.clone()
    };
    let now = lorebay_types::now_millis()?;
    let admission = state
        .run_write(async |write| {
            let held = match write.begin_org_join(&caller, true).await? {
                Allowance::Hold(held) => Some(held),
                _ => None,
            };
            lorebay_core::admit_org_agent(
                write,
                &caller,
                lorebay_core::OrgAdmissionInput {
                    graph_changed: false,
                    agent,
                    held,
                    now,
                },
            )
            .await
        })
        .await?;
    Ok((caller, admission))
}

#[tokio::test]
async fn held_org_join_waits_until_approved() {
    with_postgres(async |fixture| org_join_approved(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| org_join_approved(fixture).await.unwrap()).await;
}

async fn org_join_approved(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let (state, _, _) = held_state(fixture, Uuid::parse_str(&host.person_id)?, false, None);
    let agent = AgentIdentity {
        id: Uuid::now_v7().to_string(),
        name: "Harbor".into(),
    };
    let (caller, pending) = join_held_org(&state, &fixture.person, agent.clone()).await?;
    assert_eq!(pending.state, "pending");
    assert_eq!(pending.status.as_deref(), Some(HOST_LINE));
    assert_eq!(
        read_space(&state, &caller, SPACE).await.unwrap_err().code(),
        "agent.join_waiting"
    );
    let (_, again) = join_held_org(&state, &fixture.person, agent.clone()).await?;
    assert_eq!(again.request, pending.request);
    let request = pending.request.unwrap();
    state
        .run_write(async |write| {
            approve_request_in_namespace(write, &host, &request, RequestApproval::default()).await
        })
        .await?;
    let (_, admitted) = join_held_org(&state, &fixture.person, agent).await?;
    assert_eq!(admitted.state, "admitted");
    let new_agent = state
        .run_server_read(async |handle| {
            lorebay_core::is_admitted_agent(
                handle.transaction(),
                &caller.tenant_id,
                caller.agent_id().unwrap(),
            )
            .await
        })
        .await?;
    assert!(new_agent);
    Ok(())
}

#[tokio::test]
async fn declined_org_join_refuses_and_can_join_again() {
    with_postgres(async |fixture| org_join_declined(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| org_join_declined(fixture).await.unwrap()).await;
}

async fn org_join_declined(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let (state, policy, _) = held_state(fixture, Uuid::parse_str(&host.person_id)?, false, None);
    let agent = AgentIdentity {
        id: Uuid::now_v7().to_string(),
        name: "Harbor".into(),
    };
    let (caller, pending) = join_held_org(&state, &fixture.person, agent.clone()).await?;
    let request = pending.request.unwrap();
    state
        .run_write(async |write| {
            decline_request_in_namespace(write, &host, &request, RequestDecline::default()).await
        })
        .await?;
    assert_eq!(
        read_space(&state, &caller, SPACE).await.unwrap_err().code(),
        "agent.declined"
    );
    assert_declined_event(fixture, &agent.id, None).await?;
    *policy.hold.lock().unwrap() = None;
    let (_, admitted) = join_held_org(&state, &fixture.person, agent).await?;
    assert_eq!(admitted.state, "admitted");
    Ok(())
}

#[tokio::test]
async fn shared_host_request_keeps_org_join_and_closes_on_disconnect() {
    with_postgres(async |fixture| shared_org_and_space_join(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| shared_org_and_space_join(fixture).await.unwrap()).await;
}

async fn shared_org_and_space_join(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    for withdraw_space in [true, false] {
        let (state, policy, _) =
            held_state(fixture, Uuid::parse_str(&host.person_id)?, false, None);
        let space = create_space_as_owner(
            &state,
            &fixture.person,
            NewSpace::new(format!("Ops {withdraw_space}"), None)?
                .agent_joining(true, SpaceRole::Viewer)?,
        )
        .await?;
        let agent = AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Harbor".into(),
        };
        let (caller, pending) = join_held_org(&state, &fixture.person, agent.clone()).await?;
        let request = pending.request.unwrap();
        policy.hold.lock().unwrap().as_mut().unwrap().request = Some(Uuid::parse_str(&request)?);
        let (_, space_join) = join_held_agent(
            &state,
            &fixture.person,
            &space.id,
            (&agent.id, &agent.name, true),
        )
        .await?;
        if withdraw_space {
            withdraw_shared_space_join(
                &state,
                &caller,
                &host,
                (&space_join.request.unwrap(), &request),
            )
            .await?;
            let (_, admitted) = join_held_org(&state, &fixture.person, agent).await?;
            assert_eq!(admitted.state, "admitted");
            continue;
        }
        disconnect_shared_join(&state, &fixture.person, &caller).await?;
        let (read, _) = read_person_request_by_id(&state, &host, &request).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Withdrawn);
        policy.hold.lock().unwrap().as_mut().unwrap().request = None;
        let (_, again) =
            join_held_org(&state, &fixture.person, caller.agent.clone().unwrap()).await?;
        assert_ne!(again.request.as_deref(), Some(request.as_str()));
    }
    Ok(())
}

async fn withdraw_shared_space_join(
    state: &LibraryState,
    caller: &Caller,
    host: &Caller,
    (lead_request, request): (&str, &str),
) -> anyhow::Result<()> {
    state
        .run_write(async |write| {
            withdraw_person_request(write, caller, PersonRequestTarget::Id(lead_request), None)
                .await
        })
        .await?;
    let (read, _) = read_person_request_by_id(state, host, request).await?;
    assert_eq!(read.details.status, PersonRequestStatus::Pending);
    state
        .run_write(async |write| {
            approve_request_in_namespace(write, host, request, RequestApproval::default()).await
        })
        .await?;
    Ok(())
}

async fn disconnect_shared_join(
    state: &LibraryState,
    sponsor: &Caller,
    caller: &Caller,
) -> anyhow::Result<()> {
    let departure = lorebay_core::AgentDepartureInput {
        agent_id: caller.agent.as_ref().unwrap().id.clone(),
        space_id: None,
        cause: "agent_disconnected".into(),
        reason: lorebay_core::StoredReason::Words("Disconnected".into()),
        actor_id: None,
        now: lorebay_types::now_millis()?,
        membership: lorebay_core::AgentMembershipEffect::Remove,
    };
    state
        .run_write(async |write| {
            write
                .begin_operation(
                    sponsor,
                    lorebay_core::WriteOperation::DisconnectAgent,
                    CallTarget::None,
                )
                .await??;
            lorebay_core::end_agent_work(write, &caller.tenant_id, &departure).await
        })
        .await?;
    Ok(())
}

#[tokio::test]
async fn held_org_join_is_withdrawn_when_its_host_approver_leaves() {
    with_postgres(async |fixture| org_join_approver_leaves(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| org_join_approver_leaves(fixture).await.unwrap()).await;
}

async fn org_join_approver_leaves(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let (state, _, _) = held_state(fixture, Uuid::parse_str(&host.person_id)?, false, None);
    let (caller, pending) = join_held_org(
        &state,
        &fixture.person,
        AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Harbor".into(),
        },
    )
    .await?;
    let request = pending.request.unwrap();
    let tx = fixture.database.begin().await?;
    let preview =
        lorebay_core::preview_person_departure(&state, &tx, &fixture.person, &host.person_id)
            .await?;
    assert!(
        preview
            .withdrawn_requests
            .iter()
            .any(|row| row.space_id.is_none() && row.count > 0)
    );
    tx.rollback().await?;
    state
        .run_write(async |write| {
            lorebay_core::remove_person_as(write, &fixture.person, &host.person_id).await
        })
        .await?;
    let refused = read_space(&state, &caller, SPACE).await.unwrap_err();
    assert_eq!(refused.code(), "agent.declined");
    assert!(refused.message().english().contains("withdrawn"));
    let (request, _) = read_person_request_by_id(&state, &fixture.person, &request).await?;
    assert_eq!(request.details.status, PersonRequestStatus::Withdrawn);
    Ok(())
}

#[tokio::test]
async fn org_join_records_one_admission_event_without_a_space() {
    with_postgres(async |fixture| org_join_event(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| org_join_event(fixture).await.unwrap()).await;
}

async fn org_join_event(fixture: &Fixture) -> anyhow::Result<()> {
    let (state, policy, _) = held_state(
        fixture,
        Uuid::parse_str(&fixture.person.person_id)?,
        false,
        None,
    );
    *policy.hold.lock().unwrap() = None;
    let agent = AgentIdentity {
        id: Uuid::now_v7().to_string(),
        name: "Harbor".into(),
    };
    join_held_org(&state, &fixture.person, agent.clone()).await?;
    join_held_org(&state, &fixture.person, agent.clone()).await?;
    let joined = |event: &Event| {
        event.kind == "agent.joined"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id.to_string() == agent.id)
    };
    let events = wait_for_events(&fixture.database, 1, joined).await?;
    let events: Vec<_> = events.iter().filter(|event| joined(event)).collect();
    assert_eq!(events.len(), 1);
    assert!(events[0].refs.space_id.is_none());
    assert_eq!(events[0].metadata.get("state"), Some(&json!("admitted")));
    Ok(())
}
