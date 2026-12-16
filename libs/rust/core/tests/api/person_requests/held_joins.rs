use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AgentAdmission, AgentAdmissionInput, AgentIdentity, AllowAll, Allowance,
    AskHostRequest, CallContext, CallTarget, Caller, CallerPolicy, HeldJoin, HostReason,
    HostRequestKind, HostRequestWords, KindDecision, KindDecisionAsk, KindOperation, LibraryState,
    NewSpace, PageOptions, PersonRequestStatus, PersonRequestTarget, Refusal, RefusalKind,
    RequestApproval, RequestDecline, RequestForm, RequestKinds, RouteAsk, SpaceRole, TaskState,
    WaitingRequestFilters, Write, admit_named_agent, agent_join_code, approve_request_in_namespace,
    ask_approval, ask_request, create_space_as_owner, decide_agent_join_in,
    decline_request_in_namespace, list_waiting_requests, read_agent_admissions,
    read_agent_session_start_spaces, read_person_request_by_id, read_space, remove_agent,
    withdraw_host_request, withdraw_person_request,
};
use sea_orm::DatabaseTransaction;
use serde_json::json;
use uuid::Uuid;

use super::super::helpers::{Fixture, Gates, SPACE, with_postgres, with_sqlite};
use super::questions::request_events;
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
    let state = fixture.state_with(Gates {
        caller_policy: Some(policy.clone()),
        request_kinds: RequestKinds::from(vec![kind.clone() as Arc<dyn HostRequestKind>]),
        ..Gates::default()
    });
    (state, policy, kind)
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

    let created = request_events(fixture)
        .await?
        .into_iter()
        .filter(|event| {
            event.kind == "request.created"
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|rec| rec.id.to_string() == r_id)
        })
        .collect::<Vec<_>>();
    assert_eq!(created.len(), 1);
    assert!(created[0].refs.space_id.is_none());
    assert_eq!(created[0].recipients, vec![host_id]);

    let refused = read_space(&state, &agent_caller, SPACE).await.unwrap_err();
    assert_eq!(refused.code(), "agent.join_waiting");

    let approved = state
        .run_write(async |write| {
            approve_request_in_namespace(write, &host, &r_id, RequestApproval::default()).await
        })
        .await?;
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

#[tokio::test]
async fn declined_held_join_disconnects_the_agent_in_the_tenant() {
    with_postgres(async |fixture| decline_disconnects(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| decline_disconnects(fixture).await.unwrap()).await;
}

async fn decline_disconnects(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let host_id = Uuid::parse_str(&host.person_id)?;
    let (state, _, _) = held_state(fixture, host_id, false, None);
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

    let space_refused = read_space(&state, &agent_caller, SPACE).await.unwrap_err();
    assert_eq!(space_refused.code(), "agent.declined");

    let start_refused =
        read_agent_session_start_spaces(&state, &agent_caller, PageOptions::new(None, None)?)
            .await
            .unwrap_err();
    assert_eq!(start_refused.code(), "agent.declined");
    assert!(
        start_refused.to_string().contains("Team"),
        "{start_refused}"
    );

    let (_, space_id) = ((), Uuid::parse_str(&pending.space_id)?);
    let declined_events =
        lorebay_core::read_events(&fixture.database, lorebay_core::Position::START, 500)
            .await?
            .into_iter()
            .filter(|event| {
                event.kind == "agent.declined"
                    && event.refs.record.as_ref().map(|rec| rec.id.to_string())
                        == Some(agent_id.clone())
            })
            .collect::<Vec<_>>();
    assert_eq!(declined_events.len(), 1);
    assert_eq!(declined_events[0].refs.space_id, Some(space_id));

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
    let (state, policy, _) = held_state(fixture, host_id, false, None);
    let space_one =
        create_space_as_owner(&state, &fixture.person, NewSpace::new("One".into(), None)?).await?;
    let space_two =
        create_space_as_owner(&state, &fixture.person, NewSpace::new("Two".into(), None)?).await?;

    let agent_a = Uuid::now_v7().to_string();
    let (_, first_a) = join_held_agent(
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
    assert_eq!(
        request_events(fixture)
            .await?
            .into_iter()
            .filter(|event| event.kind == "request.created"
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|rec| rec.id == r_approve))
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

    *policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        line: HOST_LINE.into(),
        request: None,
    });
    let agent_b = Uuid::now_v7().to_string();
    let (caller_b, first_b) = join_held_agent(
        &state,
        &fixture.person,
        &space_one.id,
        (&agent_b, "Attach Decline", true),
    )
    .await?;
    let r_decline = Uuid::parse_str(first_b.request.as_deref().unwrap())?;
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
            decline_request_in_namespace(
                write,
                &host,
                &r_decline.to_string(),
                RequestDecline::default(),
            )
            .await
        })
        .await?;
    let decline_spaces =
        lorebay_core::read_events(&fixture.database, lorebay_core::Position::START, 500)
            .await?
            .into_iter()
            .filter(|event| {
                event.kind == "agent.declined"
                    && event.refs.record.as_ref().map(|rec| rec.id.to_string())
                        == Some(agent_b.clone())
            })
            .filter_map(|event| event.refs.space_id.map(|id| id.to_string()))
            .collect::<Vec<_>>();
    assert_eq!(decline_spaces.len(), 2);
    assert!(decline_spaces.contains(&space_one.id));
    assert!(decline_spaces.contains(&space_two.id));
    let start_refused =
        read_agent_session_start_spaces(&state, &caller_b, PageOptions::new(None, None)?)
            .await
            .unwrap_err();
    assert_eq!(start_refused.code(), "agent.declined");
    assert!(
        start_refused.to_string().contains(&space_one.name),
        "{start_refused}"
    );
    Ok(())
}

#[tokio::test]
async fn asker_withdrawal_and_departure_close_held_joins() {
    with_postgres(async |fixture| withdrawal_and_departure(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| withdrawal_and_departure(fixture).await.unwrap()).await;
}

async fn withdrawal_and_departure(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    let host_id = Uuid::parse_str(&host.person_id)?;
    let (state, policy, _) = held_state(fixture, host_id, false, None);
    asker_withdraws_held_join(fixture, &state).await?;
    departure_closes_shared_host_request(fixture, &state, &policy, &host).await
}

async fn asker_withdraws_held_join(fixture: &Fixture, state: &LibraryState) -> anyhow::Result<()> {
    let agent_a = Uuid::now_v7().to_string();
    let (caller_a, pending_a) = join_held_agent(
        state,
        &fixture.person,
        SPACE,
        (&agent_a, "AskerWithdraw", true),
    )
    .await?;
    let r_a = pending_a.request.unwrap();
    state
        .run_write(async |write| {
            withdraw_person_request(write, &caller_a, PersonRequestTarget::Id(&r_a), None).await
        })
        .await?;
    assert!(
        read_agent_admissions(state, &fixture.person, &agent_a)
            .await?
            .iter()
            .all(|row| row.state != "active" && row.state != "pending")
    );
    let space_err = read_space(state, &caller_a, SPACE).await.unwrap_err();
    assert_eq!(space_err.code(), "agent.no_space");
    Ok(())
}

async fn departure_closes_shared_host_request(
    fixture: &Fixture,
    state: &LibraryState,
    policy: &HoldPolicy,
    host: &Caller,
) -> anyhow::Result<()> {
    let space_two = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("DepartTwo".into(), None)?,
    )
    .await?;
    let agent_b = Uuid::now_v7().to_string();
    let (caller_b, pending_b) =
        join_held_agent(state, &fixture.person, SPACE, (&agent_b, "DepartB", true)).await?;
    let r_b = Uuid::parse_str(pending_b.request.as_deref().unwrap())?;
    *policy.hold.lock().unwrap() = Some(HeldJoin {
        kind: KIND_NAME.into(),
        line: HOST_LINE.into(),
        request: Some(r_b),
    });
    join_held_agent(
        state,
        &fixture.person,
        &space_two.id,
        (&agent_b, "DepartB", false),
    )
    .await?;
    let removed_one = remove_agent(state, &fixture.person, SPACE, &agent_b, true).await?;
    assert_eq!(removed_one.effects.requests, 0);
    assert_eq!(
        read_person_request_by_id(state, host, &r_b.to_string())
            .await?
            .0
            .details
            .status,
        PersonRequestStatus::Pending
    );
    let removed_two = remove_agent(state, &fixture.person, &space_two.id, &agent_b, true).await?;
    assert_eq!(removed_two.effects.requests, 0);
    let (r_after, _) = read_person_request_by_id(state, host, &r_b.to_string()).await?;
    assert_eq!(r_after.details.status, PersonRequestStatus::Withdrawn);
    let withdrawn_events = request_events(fixture)
        .await?
        .into_iter()
        .filter(|event| {
            event.kind == "request.withdrawn"
                && event.refs.record.as_ref().is_some_and(|rec| rec.id == r_b)
        })
        .collect::<Vec<_>>();
    assert_eq!(withdrawn_events.len(), 1);
    assert!(withdrawn_events[0].refs.space_id.is_none());
    let _ = caller_b;
    Ok(())
}
