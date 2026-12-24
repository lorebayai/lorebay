use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AgentAdmission, AgentAdmissionInput, AgentIdentity, AllowAll, Allowance,
    ApproveRequestOutcome, AskHostRequest, CallContext, CallTarget, Caller, CallerPolicy, Event,
    HeldJoin, HostReason, HostRequestKind, HostRequestWords, KindDecision, KindDecisionAsk,
    KindOperation, LibraryState, NewSpace, PageOptions, PersonRequestError, PersonRequestStatus,
    PersonRequestTarget, Refusal, RefusalKind, RequestApproval, RequestDecline, RequestForm,
    RequestKinds, RouteAsk, SpaceRole, TaskState, TenantError, TenantKind, WaitingRequestFilters,
    Write, admit_named_agent, agent_join_code, approve_request_in_namespace, ask_approval,
    ask_request, create_space, create_space_as_owner, decide_agent_join_in,
    decline_request_in_namespace, delete_tenant, list_waiting_requests, read_agent_admissions,
    read_agent_session_start_spaces, read_person_request_by_id, read_space,
    record_request_opening_if_needed, remove_agent, withdraw_host_request, withdraw_person_request,
};
use lorebay_jobs::{InProcessLeases, JobLeases, JobRunner, ProcessRole, RunnerSettings};
use lorebay_storage::{ErasureRegistry, Root};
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
    Fixture, Gate, Gates, Pause, SPACE, next_pid, wait_for_events, with_postgres, with_sqlite,
};
use super::super::task_claims::StepClock;
use super::reminders::{run_reminders_cursor, stored_openings};
use super::writes::{member, person};

const KIND_NAME: &str = "test.held_join";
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
                label: "Approve".into(),
                required_parts: Vec::new(),
            },
            KindDecision {
                operation: KindOperation::Decline,
                label: "Decline".into(),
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
                sentence: "Blocked by host check.".into(),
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
            line: HOST_LINE.into(),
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
        json!({"kind":"agent","id":agent_id,"key":null,"title":"Held T7","version":1})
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
    let start_refused =
        read_agent_session_start_spaces(&state, &agent_caller, PageOptions::new(None, None)?)
            .await
            .unwrap_err();
    assert_eq!(start_refused.code(), "agent.declined");
    assert!(
        start_refused.to_string().contains("Team"),
        "{start_refused}"
    );

    assert_declined_event(fixture, &agent_id, &pending.space_id).await?;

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
    space_id: &str,
) -> anyhow::Result<()> {
    let is_declined = |event: &Event| {
        event.kind == "agent.declined"
            && event.refs.record.as_ref().map(|rec| rec.id.to_string()) == Some(agent_id.into())
    };
    let declined: Vec<_> = wait_for_events(&fixture.database, 1, is_declined)
        .await?
        .into_iter()
        .filter(is_declined)
        .collect();
    assert_eq!(declined.len(), 1);
    assert_eq!(declined[0].refs.space_id, Some(Uuid::parse_str(space_id)?));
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
async fn host_withdrawal_admits_the_join_and_resumes_held_task() {
    with_postgres(async |fixture| withdraw_host_cases(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| withdraw_host_cases(fixture).await.unwrap()).await;
}

#[expect(
    clippy::too_many_lines,
    reason = "verifies host withdrawal across host-only join, lead+host join, idempotency, 409/422, and held task resume"
)]
async fn withdraw_host_cases(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let host_id = Uuid::parse_str(&host.person_id)?;
    let (state, _, _) = held_state(fixture, host_id, true, None);
    let agent_a = Uuid::now_v7().to_string();
    let (_, pending_a) = join_held_agent(
        &state,
        &fixture.person,
        SPACE,
        (&agent_a, "HostWithdrawA", true),
    )
    .await?;
    let r1 = Uuid::parse_str(pending_a.request.as_deref().unwrap())?;
    let withdrawn = state
        .run_write(async |write| {
            withdraw_host_request(
                write,
                &fixture.person.tenant_id,
                r1,
                HostReason {
                    code: "host_cleared",
                    words: "Cleared by host.".into(),
                },
            )
            .await
        })
        .await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(withdrawn.details.cause.as_deref(), Some("host_cleared"));
    assert_eq!(
        read_agent_admissions(&state, &fixture.person, &agent_a).await?[0].state,
        "active"
    );

    let repeat = state
        .run_write(async |write| {
            withdraw_host_request(
                write,
                &fixture.person.tenant_id,
                r1,
                HostReason {
                    code: "host_cleared",
                    words: "Cleared by host.".into(),
                },
            )
            .await
        })
        .await?;
    assert_eq!(repeat.details.status, PersonRequestStatus::Withdrawn);

    let ok_space = create_space_as_owner(
        &state,
        &fixture.person,
        NewSpace::new("Lead And Host".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    let agent_b = Uuid::now_v7().to_string();
    let (_, pending_b) = join_held_agent(
        &state,
        &fixture.person,
        &ok_space.id,
        (&agent_b, "HostWithdrawB", true),
    )
    .await?;
    let j_id = pending_b.request.unwrap();
    let bob_inbox = list_waiting_requests(
        &state,
        &host,
        PageOptions::new(None, None)?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    let r2 = Uuid::parse_str(
        &bob_inbox
            .items
            .iter()
            .find(|item| item.target.as_ref().map(|target| target.id.as_str()) == Some(&agent_b))
            .unwrap()
            .id,
    )?;
    state
        .run_write(async |write| {
            withdraw_host_request(
                write,
                &fixture.person.tenant_id,
                r2,
                HostReason {
                    code: "host_cleared",
                    words: "Cleared by host.".into(),
                },
            )
            .await
        })
        .await?;
    assert_eq!(
        read_agent_admissions(&state, &fixture.person, &agent_b)
            .await?
            .into_iter()
            .find(|row| row.space_id == ok_space.id)
            .unwrap()
            .state,
        "pending"
    );
    let after_lead = state
        .run_write(async |write| decide_agent_join_in(write, &fixture.person, &j_id, true).await)
        .await?;
    assert_eq!(after_lead.state, "active");

    member(fixture, "bob", SpaceRole::Contributor).await?;
    let asked = state
        .run_write(async |write| {
            ask_request(
                write,
                &fixture.agent,
                AskHostRequest {
                    kind: KIND_NAME.into(),
                    space: Some(SPACE.into()),
                    to: host.person_id.clone(),
                    target: None,
                    words: HostRequestWords::Approval {
                        action: "Host check".into(),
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
    state
        .run_write(async |write| {
            approve_request_in_namespace(
                write,
                &host,
                &asked.request.details.id,
                RequestApproval::default(),
            )
            .await
        })
        .await?;
    let resolved_r = Uuid::parse_str(&asked.request.details.id)?;
    let conflict = state
        .run_write(async |write| {
            withdraw_host_request(
                write,
                &fixture.person.tenant_id,
                resolved_r,
                HostReason {
                    code: "too_late",
                    words: "Already approved.".into(),
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(conflict.code(), "request.already_decided");

    let core_approval = state
        .run_write(async |write| {
            ask_approval(
                write,
                &fixture.agent,
                SPACE,
                lorebay_core::AskApproval::builder()
                    .to(&host.person_id)
                    .action("Core approval")
                    .build(),
            )
            .await
        })
        .await?;
    let core_id = Uuid::parse_str(&core_approval.request.details.id)?;
    let core_err = state
        .run_write(async |write| {
            withdraw_host_request(
                write,
                &fixture.person.tenant_id,
                core_id,
                HostReason {
                    code: "wrong_kind",
                    words: "Not a host kind.".into(),
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(core_err.code(), "validation.failed");

    let task = fixture.task("Held host task").await;
    let blocking_ask = state
        .run_write(async |write| {
            ask_request(
                write,
                &fixture.agent,
                AskHostRequest {
                    kind: KIND_NAME.into(),
                    space: Some(SPACE.into()),
                    to: host.person_id.clone(),
                    target: None,
                    words: HostRequestWords::Approval {
                        action: "Blocking host check".into(),
                        values: Vec::new(),
                        meanwhile: None,
                    },
                    task_id: Some(task.task_id.clone()),
                    blocking: None,
                },
            )
            .await
        })
        .await?;
    assert_eq!(fixture.read(&task).await.task.state, TaskState::Waiting);
    let ask_id = Uuid::parse_str(&blocking_ask.request.details.id)?;
    state
        .run_write(async |write| {
            withdraw_host_request(
                write,
                &fixture.person.tenant_id,
                ask_id,
                HostReason {
                    code: "host_resumed",
                    words: "Resuming held task.".into(),
                },
            )
            .await
        })
        .await?;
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
        PageOptions::new(None, None)?,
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
        line: HOST_LINE.into(),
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
    held_attachment_timeline(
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
        line: HOST_LINE.into(),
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
        line: HOST_LINE.into(),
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
            PageOptions::new(None, None)?,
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
        line: HOST_LINE.into(),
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
        line: HOST_LINE.into(),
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
            PageOptions::new(None, None)?,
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
        line: HOST_LINE.into(),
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
    let start_refused =
        read_agent_session_start_spaces(&state, &caller_b, PageOptions::new(None, None)?)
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
) -> anyhow::Result<()> {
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
    assert_eq!(reattached.request.as_deref(), Some(id.as_str()));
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
    Ok(())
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
        line: HOST_LINE.into(),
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
