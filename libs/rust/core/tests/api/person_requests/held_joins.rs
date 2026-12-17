use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AgentAdmission, AgentAdmissionInput, AgentIdentity, AllowAll, Allowance,
    AskHostRequest, CallContext, CallTarget, Caller, CallerPolicy, Event, HeldJoin, HostReason,
    HostRequestKind, HostRequestWords, KindDecision, KindDecisionAsk, KindOperation, LibraryState,
    NewSpace, PageOptions, PersonRequestStatus, PersonRequestTarget, Refusal, RefusalKind,
    RequestApproval, RequestDecline, RequestForm, RequestKinds, RouteAsk, SpaceChanges, SpaceRole,
    TaskState, WaitingRequestFilters, Write, admit_named_agent, agent_join_code,
    approve_request_in_namespace, ask_approval, ask_request, change_space,
    change_space_member_role, create_space_as_owner, decide_agent_join_in,
    decline_request_in_namespace, list_arrivals, list_waiting_requests, read_agent_admissions,
    read_agent_session_start_spaces, read_person_request_by_id, read_space, remove_agent,
    withdraw_host_request, withdraw_person_request,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::super::helpers::{
    Fixture, Gate, Gates, Pause, SPACE, next_pid, wait_for_events, with_postgres, with_sqlite,
};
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
    let is_declined = |event: &Event| {
        event.kind == "agent.declined"
            && event.refs.record.as_ref().map(|rec| rec.id.to_string()) == Some(agent_id.clone())
    };
    let declined_events = wait_for_events(&fixture.database, 1, is_declined)
        .await?
        .into_iter()
        .filter(is_declined)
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
    fixture.space().await;
    let host = web_host(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let host_agent = fixture.agent_named(&host, "Host watcher").await;
    let host_id = Uuid::parse_str(&host.person_id)?;
    let (state, _, _) = held_state(fixture, host_id, false, None);
    let space = create_space_as_owner(
        &state,
        &fixture.person,
        NewSpace::new("Both".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    assert!(
        list_arrivals(&state, &host_agent, None)
            .await?
            .items
            .is_empty()
    );
    let agent_id = Uuid::now_v7().to_string();
    let (applicant_caller, pending) = join_held_agent(
        &state,
        &fixture.person,
        &space.id,
        (&agent_id, "Both T10", true),
    )
    .await?;
    assert!(
        list_arrivals(&state, &applicant_caller, None)
            .await?
            .items
            .is_empty()
    );
    assert!(pending.waiting_on.contains(&fixture.person.person_id));
    assert!(pending.waiting_on.contains(&host.person_id));
    let j_id = pending.request.unwrap();

    let after_lead = state
        .run_write(async |write| decide_agent_join_in(write, &fixture.person, &j_id, true).await)
        .await?;
    assert_eq!(after_lead.state, "pending");
    assert_join_answer_arrival(&state, &applicant_caller, &j_id, "approved by").await?;

    let host_arrivals = list_arrivals(&state, &host_agent, None).await?;
    assert_eq!(host_arrivals.items.len(), 1, "{host_arrivals:?}");
    assert_eq!(host_arrivals.items[0].kind, "request");
    assert_eq!(host_arrivals.items[0].count, Some(1));

    let inbox = list_waiting_requests(
        &state,
        &host,
        PageOptions::new(None, None)?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    approve_join_and_verify_answer(
        &state,
        (&fixture.person, &host, &applicant_caller),
        (&agent_id, &j_id, &inbox.items[0].id),
    )
    .await
}

async fn approve_join_and_verify_answer(
    state: &LibraryState,
    (sponsor, host, applicant): (&Caller, &Caller, &Caller),
    (agent_id, j_id, r_id): (&str, &str, &str),
) -> anyhow::Result<()> {
    state
        .run_write(async |write| {
            approve_request_in_namespace(write, host, r_id, RequestApproval::default()).await
        })
        .await?;
    assert_eq!(
        read_agent_admissions(state, sponsor, agent_id).await?[0].state,
        "active"
    );
    let answered = list_arrivals(state, applicant, None).await?;
    assert!(
        answered
            .items
            .iter()
            .any(|item| item.kind == "answer" && item.request_id.as_deref() == Some(j_id)),
        "{answered:?}"
    );
    Ok(())
}

#[tokio::test]
async fn join_approval_rotation_and_decline_deliver_arrivals() {
    with_postgres(async |fixture| rotate_and_decline_join_arrivals(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| rotate_and_decline_join_arrivals(fixture).await.unwrap()).await;
}

async fn rotate_and_decline_join_arrivals(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Owner).await?;
    let owner_agent = fixture.agent_named(&fixture.person, "Owner watcher").await;
    let bob_agent = fixture.agent_named(&bob, "Bob watcher").await;
    let enable = SpaceChanges::new(None, None, None, Some(true), Some(SpaceRole::Viewer))?;
    fixture
        .state
        .run_write(async |write| change_space(write, &fixture.person, &space.id, enable).await)
        .await?;
    for watcher in [&owner_agent, &bob_agent] {
        assert!(
            list_arrivals(&fixture.state, watcher, None)
                .await?
                .items
                .is_empty()
        );
    }

    let space_id = Uuid::parse_str(&space.id)?;
    let applicant_id_str = Uuid::now_v7().to_string();
    let applicant_id = Uuid::parse_str(&applicant_id_str)?;
    let (applicant, pending) = join_held_agent(
        &fixture.state,
        &fixture.person,
        &space.id,
        (&applicant_id_str, "Rotating applicant", true),
    )
    .await?;
    assert!(
        list_arrivals(&fixture.state, &applicant, None)
            .await?
            .items
            .is_empty()
    );
    let j_id = Uuid::parse_str(pending.request.as_deref().unwrap())?;
    let first_waiter = pending.waiting_on[0].clone();
    let (first_caller, second_caller, second_watcher) = if first_waiter == fixture.person.person_id
    {
        (&fixture.person, &bob, &bob_agent)
    } else {
        (&bob, &fixture.person, &owner_agent)
    };
    let second_person_id = Uuid::parse_str(&second_caller.person_id)?;
    // Seed a second pending lead approval row because no public API writes two rows on one agent_join.
    seed_second_lead_approval(fixture, (space_id, applicant_id, j_id, second_person_id)).await?;
    assert_join_rotation_and_decline(
        &fixture.state,
        (first_caller, second_caller, second_watcher, &applicant),
        &j_id.to_string(),
    )
    .await?;
    assert_join_departure_admits_and_delivers_answer_arrival(fixture, &space.id, &bob).await
}

async fn assert_join_departure_admits_and_delivers_answer_arrival(
    fixture: &Fixture,
    space_id_str: &str,
    bob: &Caller,
) -> anyhow::Result<()> {
    let space_id = Uuid::parse_str(space_id_str)?;
    let applicant_id_str = Uuid::now_v7().to_string();
    let applicant_id = Uuid::parse_str(&applicant_id_str)?;
    let (applicant, pending) = join_held_agent(
        &fixture.state,
        &fixture.person,
        space_id_str,
        (&applicant_id_str, "Departure admitted applicant", true),
    )
    .await?;
    assert!(
        list_arrivals(&fixture.state, &applicant, None)
            .await?
            .items
            .is_empty()
    );
    let j_id = Uuid::parse_str(pending.request.as_deref().unwrap())?;
    let (approver, departing, departing_name) = if pending.waiting_on[0] == fixture.person.person_id
    {
        (&fixture.person, bob, "bob")
    } else {
        (bob, &fixture.person, "alice")
    };
    let departing_id = Uuid::parse_str(&departing.person_id)?;
    // Seed a second pending lead approval row because no public API writes two rows on one agent_join.
    seed_second_lead_approval(fixture, (space_id, applicant_id, j_id, departing_id)).await?;
    let after_first = fixture
        .state
        .run_write(async |write| {
            decide_agent_join_in(write, approver, &j_id.to_string(), true).await
        })
        .await?;
    assert_eq!(after_first.state, "pending");

    change_space_member_role(
        &fixture.state,
        approver,
        SPACE,
        departing_name,
        SpaceRole::Viewer,
    )
    .await?;

    let (resolved, _) =
        read_person_request_by_id(&fixture.state, approver, &j_id.to_string()).await?;
    assert_eq!(resolved.details.status, PersonRequestStatus::Resolved);
    assert_eq!(
        resolved
            .details
            .resolution
            .as_ref()
            .map(|r| r.decision.as_str()),
        Some("ok_agent")
    );
    assert_join_answer_arrival(&fixture.state, &applicant, &j_id.to_string(), "approved by").await
}

async fn assert_join_rotation_and_decline(
    state: &LibraryState,
    (first_caller, second_caller, second_watcher, applicant): (&Caller, &Caller, &Caller, &Caller),
    j_id: &str,
) -> anyhow::Result<()> {
    let after_first = state
        .run_write(async |write| decide_agent_join_in(write, first_caller, j_id, true).await)
        .await?;
    assert_eq!(after_first.state, "pending");

    let rotated = list_arrivals(state, second_watcher, None).await?;
    assert!(
        rotated
            .items
            .iter()
            .any(|item| item.kind == "request" && item.request_id.as_deref() == Some(j_id)),
        "{rotated:?}"
    );

    let after_decline = state
        .run_write(async |write| decide_agent_join_in(write, second_caller, j_id, false).await)
        .await?;
    assert_eq!(after_decline.state, "declined");
    assert_join_answer_arrival(state, applicant, j_id, "declined by").await
}

async fn assert_join_answer_arrival(
    state: &LibraryState,
    applicant: &Caller,
    j_id: &str,
    phrase: &str,
) -> anyhow::Result<()> {
    let arrival = list_arrivals(state, applicant, None).await?;
    assert!(
        arrival.items.iter().any(|item| {
            item.kind == "answer"
                && item.request_id.as_deref() == Some(j_id)
                && item
                    .words
                    .as_deref()
                    .is_some_and(|words| words.contains(phrase))
        }),
        "{arrival:?}"
    );
    Ok(())
}

async fn seed_second_lead_approval(
    fixture: &Fixture,
    (space_id, agent_id, request_id, person_id): (Uuid, Uuid, Uuid, Uuid),
) -> anyhow::Result<()> {
    let member_row = fixture
        .database
        .query_one(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("member"))
                .and_where(Expr::col(Alias::new("space_id")).eq(space_id))
                .and_where(Expr::col(Alias::new("agent_id")).eq(agent_id)),
        )
        .await?
        .ok_or_else(|| anyhow::anyhow!("missing agent space_member row"))?;
    let member_id: Uuid = member_row.try_get("", "id")?;
    let now = Utc::now().fixed_offset();
    fixture
        .database
        .execute(
            &Query::insert()
                .into_table(Alias::new("space_agent_approval"))
                .columns([
                    Alias::new("id"),
                    Alias::new("request_id"),
                    Alias::new("member_id"),
                    Alias::new("person_id"),
                    Alias::new("state"),
                    Alias::new("origin"),
                    Alias::new("created_at"),
                    Alias::new("updated_at"),
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    request_id.into(),
                    member_id.into(),
                    person_id.into(),
                    "pending".into(),
                    "lead".into(),
                    now.into(),
                    now.into(),
                ])
                .to_owned(),
        )
        .await?;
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
    let space_one = create_space_as_owner(
        &state,
        &fixture.person,
        NewSpace::new("One".into(), None)?.agent_joining(false, SpaceRole::Contributor)?,
    )
    .await?;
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

#[tokio::test]
async fn approve_and_withdraw_lock_spaces_attached_while_waiting_on_request() {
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
    let pause_attach = Pause::default();
    let pause_parent = Pause::default();
    let (tx_parent_pid, mut rx_parent_pid) = mpsc::unbounded_channel();
    let (tx_decide_pid, mut rx_decide_pid) = mpsc::unbounded_channel();
    let state_attach = race_state(fixture, policy, kind, Some(pause_attach.gate()), None);
    let state_parent = race_state(
        fixture,
        policy,
        kind,
        Some(pause_parent.gate()),
        Some(tx_parent_pid),
    );
    let state_decide = race_state(fixture, policy, kind, None, Some(tx_decide_pid));
    let (sponsor, ok_space_owned, agent_owned) = (
        fixture.person.clone(),
        ok_space_id.to_owned(),
        agent_id.to_owned(),
    );
    let attaching = tokio::spawn(async move {
        join_held_agent(
            &state_attach,
            &sponsor,
            &ok_space_owned,
            (&agent_owned, "ConcurrentAttach", false),
        )
        .await
    });
    pause_attach.reached().await;
    let parent_pid = next_pid(&mut rx_parent_pid);
    let (parent_host, parent_caller, parent_req) =
        (host.clone(), agent_caller.clone(), r_id.to_owned());
    let parent_op = tokio::spawn(async move {
        run_parent_lock_target(
            &state_parent,
            &parent_host,
            &parent_caller,
            &parent_req,
            withdraw_instead,
        )
        .await
    });
    fixture.wait_for_lock(parent_pid.await).await;
    pause_attach.release();
    let j_b = attaching.await??.1.request.unwrap();
    pause_parent.reached().await;
    verify_decide_waits_for_post_lock(
        fixture,
        (state, &state_decide),
        (&pause_parent, parent_op, &mut rx_decide_pid),
        (agent_id, &j_b, withdraw_instead),
    )
    .await
}

fn race_state(
    fixture: &Fixture,
    policy: &Arc<HoldPolicy>,
    kind: &Arc<TestHeldJoinKind>,
    before_commit: Option<Arc<Gate>>,
    report_pid: Option<mpsc::UnboundedSender<i32>>,
) -> LibraryState {
    fixture.state_with(Gates {
        caller_policy: Some(policy.clone()),
        request_kinds: RequestKinds::from(vec![kind.clone() as Arc<dyn HostRequestKind>]),
        before_commit,
        report_pid,
        ..Gates::default()
    })
}

async fn run_parent_lock_target(
    state: &LibraryState,
    host: &Caller,
    agent_caller: &Caller,
    r_id: &str,
    withdraw_instead: bool,
) -> anyhow::Result<()> {
    if withdraw_instead {
        state
            .run_write(async |write| {
                withdraw_person_request(write, agent_caller, PersonRequestTarget::Id(r_id), None)
                    .await
            })
            .await?;
    } else {
        state
            .run_write(async |write| {
                approve_request_in_namespace(write, host, r_id, RequestApproval::default()).await
            })
            .await?;
    }
    Ok(())
}

async fn verify_decide_waits_for_post_lock(
    fixture: &Fixture,
    (state, state_decide): (&LibraryState, &LibraryState),
    (pause_parent, parent_op, rx_decide_pid): (
        &Pause,
        JoinHandle<anyhow::Result<()>>,
        &mut mpsc::UnboundedReceiver<i32>,
    ),
    (agent_id, j_b, withdraw_instead): (&str, &str, bool),
) -> anyhow::Result<()> {
    let decide_pid = next_pid(rx_decide_pid);
    let (state_decide, sponsor_ok, j_b) =
        (state_decide.clone(), fixture.person.clone(), j_b.to_owned());
    let mut deciding = tokio::spawn(async move {
        state_decide
            .run_write(async |write| decide_agent_join_in(write, &sponsor_ok, &j_b, true).await)
            .await
    });
    tokio::select! {
        _ = fixture.wait_for_lock(decide_pid.await) => {}
        res = &mut deciding => {
            pause_parent.release();
            let _ = parent_op.await;
            anyhow::bail!(
                "decide_agent_join_in ran without waiting on post-lock Space B member lock: {res:?}"
            );
        }
    }
    pause_parent.release();
    parent_op.await??;
    if withdraw_instead {
        let err = deciding.await?.unwrap_err();
        assert!(
            matches!(err, lorebay_core::AgentMembershipError::Withdrawn(_)),
            "{err}"
        );
        let admissions = read_agent_admissions(state, &fixture.person, agent_id).await?;
        assert!(admissions.iter().all(|row| row.state == "removed"));
    } else {
        assert_eq!(deciding.await??.state, "active");
    }
    Ok(())
}
