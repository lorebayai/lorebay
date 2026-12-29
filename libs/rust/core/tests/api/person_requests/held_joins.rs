use crate::space_hold::hold_for_review;
use anyhow::Context as _;
use futures_util::future::BoxFuture;
use lorebay_core::SpaceHoldScope;
use lorebay_core::{
    ActorChannel, AgentAdmission, AgentAdmissionInput, AgentIdentity, AllowAll, Allowance,
    ApproveRequestOutcome, AskHostRequest, CallContext, CallTarget, Caller, CallerPolicy, Event,
    HeldJoin, HostReason, HostRequestKind, HostRequestWords, KindDecision, KindDecisionAsk,
    KindOperation, LeaveRecipients, LibraryState, NewSpace, PageOptions, PersonRequest,
    PersonRequestError, PersonRequestStatus, PersonRequestTarget, Refusal, RefusalKind,
    RemovalConfirmation, RequestApproval, RequestDecline, RequestForm, RequestKinds, RouteAsk,
    SpaceChanges, SpaceRole, SpaceVisibility, TaskState, TenantError, TenantKind,
    WaitingRequestFilters, Write, add_space_member, admit_named_agent, agent_join_code,
    approve_host_request, approve_request_in_namespace, ask_approval, ask_question, ask_request,
    change_space, create_space, create_space_as_owner, decide_agent_join_in,
    decline_request_in_namespace, delete_tenant, leave_space, list_waiting_requests,
    read_agent_admissions, read_agent_session_start_spaces, read_person_request_by_id, read_space,
    withdraw_host_request, withdraw_person_request,
};
use lorebay_http::PageSizes;
use lorebay_jobs::{InProcessLeases, JobLeases, JobRunner, ProcessRole, RunnerSettings};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_storage::{DeletionLate, ErasureRegistry, Root, Settings as StorageSettings};
use lorebay_types::SystemClock;
use sea_orm::{DatabaseTransaction, TransactionTrait};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

use crate::events::{WAIT, eventually};

use super::super::helpers::{
    Fixture, Gates, SPACE, messages, wait_for_events, with_postgres, with_sqlite,
};
use super::writes::{member, person};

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
    assert_eq!(pending.waiting_on, vec![host.person_id.clone()]);
    let r_id = pending.request.clone().unwrap();

    let (read, space) = read_person_request_by_id(&state, &host, &r_id).await?;
    assert!(space.is_none());
    assert_eq!(read.details.waits_on.unwrap().id, host.person_id);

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

    let approved = server_approves(&rig.state, &fixture.person.tenant_id, request).await?;

    assert_eq!(approved.details.status, PersonRequestStatus::Resolved);
    assert_eq!(read_space(&rig.state, &agent, SPACE).await?.slug, SPACE);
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
async fn attached_join_hold_hides_decisions_and_refuses_writes() {
    with_postgres(async |f| assert_held_attachment(f).await.unwrap()).await;
    with_sqlite(async |f, _| assert_held_attachment(f).await.unwrap()).await;
}

async fn assert_held_attachment(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    let state = &rig.state;
    let owner = &fixture.person;
    let first =
        create_space_as_owner(state, owner, NewSpace::new("First join".into(), None)?).await?;
    let attached =
        create_space_as_owner(state, owner, NewSpace::new("Attached join".into(), None)?).await?;
    let (agent, id) = join_echo(fixture, &rig, &first.id).await?;
    fixture.join_agent(&agent, SPACE).await;
    *rig.policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        code: HOST_CODE,
        line: message!(messages, "test-held-join"),
        request: Some(Uuid::parse_str(&id)?),
    });
    let (_, pending) =
        join_held_agent(state, owner, &attached.id, (agent.agent()?, "Echo", false)).await?;
    assert_eq!(pending.request.as_deref(), Some(id.as_str()));
    let (before, space) = read_person_request_by_id(state, &rig.host, &id).await?;
    assert!(space.is_none());
    assert!(!before.details.decisions.is_empty());

    let scope = SpaceHoldScope::Space(Uuid::parse_str(&attached.id)?);
    hold_for_review(state, &owner.tenant_id, scope).await?;

    assert_held_attachment_hidden(state, &rig.host, &id).await?;
    assert_held_withdrawal_hidden(state, &agent, &id).await
}

#[tokio::test]
async fn withdraw_host_request_leaves_core_approval_pending() {
    with_postgres(async |f| assert_core_withdrawal_refusal(f).await.unwrap()).await;
    with_sqlite(async |f, _| assert_core_withdrawal_refusal(f).await.unwrap()).await;
}

async fn assert_core_withdrawal_refusal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let core = ask_core_approval(&rig, fixture).await?;

    let wrong = server_withdraws(&rig.state, &fixture.person.tenant_id, core, DROPPED).await;

    assert_eq!(wrong.unwrap_err().code(), "validation.failed");
    assert_eq!(
        request_status(&rig, &rig.host, &core.to_string()).await?,
        PersonRequestStatus::Pending
    );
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
async fn withdrawn_org_approval_omits_private_space_name() {
    with_sqlite(async |f, _| assert_org_approval_hides_private_space(f).await.unwrap()).await;
    with_postgres(async |f| assert_org_approval_hides_private_space(f).await.unwrap()).await;
}

async fn assert_org_approval_hides_private_space(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let rig = bob_holds(fixture).await?;
    let state = &rig.state;
    let owner = &fixture.person;
    let dana = person(fixture, "dana").await?;
    let cedar = create_space_as_owner(
        state,
        owner,
        NewSpace::new("Project Cedar".into(), None)?.with_visibility(SpaceVisibility::Private),
    )
    .await?;
    add_space_member(state, owner, &cedar.slug, "dana", SpaceRole::Contributor).await?;
    let agent_id = Uuid::now_v7().to_string();
    let (_, pending) = join_held_agent(state, &dana, &cedar.id, (&agent_id, "Echo", true)).await?;
    let request_id = pending.request.context("a pending join")?;

    leave_space(
        state,
        &dana,
        &cedar.slug,
        &LeaveRecipients::default(),
        RemovalConfirmation::Confirmed,
    )
    .await?;

    let for_bob = list_waiting_requests(
        state,
        &rig.host,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    let row = for_bob
        .resolved
        .unwrap_or_default()
        .into_iter()
        .find(|item| item.request.id == request_id)
        .context("withdrawn approval should stay under Resolved for bob")?;
    assert_eq!(row.request.status, PersonRequestStatus::Withdrawn);
    assert!(row.decided_by.is_none());
    let reason = row
        .request
        .reason
        .context("withdrawn approval should carry a reason")?;
    assert!(
        !reason.contains("Project Cedar"),
        "reason should not name the private space: {reason}"
    );
    if let Some(values) = row.request.reason_values.as_ref() {
        let serialized = values.to_string();
        assert!(
            !serialized.contains("Project Cedar"),
            "reason_values should not name the private space: {serialized}"
        );
        assert!(values.get("place").is_none());
        assert!(values.get("space").is_none());
    }
    assert_former_lead_loses_withdrawn_space_approval(fixture, &rig, &dana).await
}

async fn assert_former_lead_loses_withdrawn_space_approval(
    fixture: &Fixture,
    rig: &Rig,
    dana: &Caller,
) -> anyhow::Result<()> {
    let state = &rig.state;
    let owner = &fixture.person;
    let harbor = create_space_as_owner(
        state,
        owner,
        NewSpace::new("Old Harbor".into(), None)?
            .with_visibility(SpaceVisibility::Private)
            .agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    add_space_member(state, owner, &harbor.slug, "bob", SpaceRole::Admin).await?;
    add_space_member(state, owner, &harbor.slug, "dana", SpaceRole::Contributor).await?;
    *rig.policy.hold.lock().unwrap() = None;
    let first_id = Uuid::now_v7().to_string();
    let (_, first) = join_held_agent(state, dana, &harbor.id, (&first_id, "Skiff", true)).await?;
    assert_eq!(first.waiting_on, vec![owner.person_id.clone()]);
    let agent_id = Uuid::now_v7().to_string();
    let (agent, pending) =
        join_held_agent(state, dana, &harbor.id, (&agent_id, "Harbor", true)).await?;
    assert_eq!(pending.waiting_on, vec![rig.host.person_id.clone()]);
    let request_id = pending.request.context("a pending space join")?;
    assert!(
        read_person_request_by_id(state, &rig.host, &request_id)
            .await
            .is_ok()
    );
    state
        .run_retrying_write(async |w| {
            withdraw_person_request(w, &agent, PersonRequestTarget::Id(&request_id), None).await
        })
        .await?;
    assert_hidden_after_leave_and_rename(state, owner, &rig.host, (&harbor.slug, &request_id)).await
}

async fn assert_hidden_after_leave_and_rename(
    state: &LibraryState,
    owner: &Caller,
    host: &Caller,
    (slug, request_id): (&str, &str),
) -> anyhow::Result<()> {
    leave_space(
        state,
        host,
        slug,
        &LeaveRecipients::default(),
        RemovalConfirmation::Confirmed,
    )
    .await?;
    let renamed = SpaceChanges::new(Some("Renamed Cedar".into()), None, None, None, None)?;
    state
        .run_write(async |w| change_space(w, owner, slug, renamed).await)
        .await?;
    let after_leave = list_waiting_requests(
        state,
        host,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    assert!(after_leave.resolved.unwrap_or_default().iter().all(|item| {
        item.request.id != request_id
            && item
                .request
                .space
                .as_ref()
                .is_none_or(|space| space.name != "Renamed Cedar")
    }));
    assert!(matches!(
        read_person_request_by_id(state, host, request_id).await,
        Err(PersonRequestError::NotFound)
    ));
    Ok(())
}
