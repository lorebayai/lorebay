use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use lorebay_core::{
    AgentAdmission, AgentAdmissionInput, AgentDeparture, AgentIdentity, AgentSpace, AskQuestion,
    CallOperation, CallTarget, Caller, CancelTaskInput, CreatedTask, LibraryState,
    NewKnowledgeEntry, NewSpace, PersonDetails, PersonRequestContent, PersonRequestFilters,
    PersonRequestSource, PersonRequestStatus, PersonRequestTarget, PursuitTarget,
    RemovalConfirmation, SpaceChanges, SpaceMemberFilters, SpaceRole, TargetKind, TaskCancelCode,
    TaskCancelReason, TaskEnding, TaskFinishInput, TaskResultDraft, TaskResultInput, TaskState,
    TenantKind, WriteOperation, add_person, add_space_member, admit_named_agent, agent_join_code,
    ask_question, authorize_repeat, cancel_task, change_person, change_space, claim_task,
    create_knowledge_entry, create_space_as_owner, create_task, decide_agent_join, finish_task,
    is_admitted_agent, list_person_requests, list_space_members, plan_task, pursue_goal,
    read_agent_admissions, read_person_request, read_person_request_after_withdrawal,
    read_person_request_by_id, read_person_request_in_namespace, read_space, remove_agent,
    remove_space_member, resolve_agent_space, set_goal, submit_person_request,
    withdraw_person_request,
};
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, LockType, Order, Query};
use sea_orm::{ConnectionTrait, DbBackend, TransactionTrait};
use serde_json::Value;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::goals::input;
use crate::helpers::{
    Fixture, Gates, Pause, Records, RefuseRead, SPACE, TIMEOUT, admit_agent,
    change_space_member_role, next_pid, org_member, page, target, title, wait_for_events,
};

pub(super) async fn check(fixture: &Fixture) -> Result<()> {
    let other = removal_preview_and_repeat(fixture).await?;
    assert_last_space_departure_repeats(fixture, &other).await?;
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RemovalWork {
    tasks: [CreatedTask; 2],
    requests: [String; 2],
    planned: CreatedTask,
    cascade: [CreatedTask; 2],
    cascade_request: String,
    shared: CreatedTask,
    shared_request: String,
    peer: Caller,
    unrelated: CreatedTask,
    other: String,
    other_work: CreatedTask,
    before: [Value; 4],
}

async fn removal_preview_and_repeat(fixture: &Fixture) -> Result<String> {
    let work = removal_work(fixture).await?;
    let preview = preview_removal(fixture, &work).await?;
    remove_control_work(fixture, &work, &preview).await?;
    assert_control_isolation_and_repeat(fixture, &work).await?;
    Ok(work.other)
}

async fn removal_work(fixture: &Fixture) -> Result<RemovalWork> {
    let working = fixture.task("Work to cancel").await;
    let waiting = fixture.task("Waiting for a decision").await;
    let planned = returned_assignment(fixture).await?;
    let (cascade, cascade_request) = cascade_work(fixture, &working).await?;
    let requests = removal_requests(fixture, &planned).await?;
    let peer = fixture.agent_named(&fixture.person, "Other agent").await;
    let unrelated = new_work(fixture, &peer, SPACE, "Other agent work").await?;
    let (shared, shared_request) = shared_plan_request(fixture, &peer, &working).await?;
    let other = create_space_as_owner(
        &fixture.state,
        &fixture.person,
        NewSpace::new("Other control space".into(), None)?,
    )
    .await?;
    fixture.join_agent(&fixture.agent, &other.slug).await;
    let other_work = new_work(fixture, &fixture.agent, &other.slug, "Other space work").await?;
    pursued_goal(fixture).await?;
    let before = [
        serde_json::to_value(fixture.read(&working).await.task)?,
        serde_json::to_value(fixture.read(&unrelated).await.task)?,
        serde_json::to_value(fixture.read_in_space(&other.slug, &other_work).await.task)?,
        serde_json::to_value(fixture.read(&shared).await.task)?,
    ];
    Ok(RemovalWork::builder()
        .tasks([working, waiting])
        .requests(requests)
        .planned(planned)
        .cascade(cascade)
        .cascade_request(cascade_request)
        .shared(shared)
        .shared_request(shared_request)
        .peer(peer)
        .unrelated(unrelated)
        .other(other.slug)
        .other_work(other_work)
        .before(before)
        .build())
}

async fn pursued_goal(fixture: &Fixture) -> Result<()> {
    let at = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: "G-1",
    };
    fixture
        .state
        .run_write(async |write| set_goal(write, &fixture.person, SPACE, input()).await)
        .await?;
    fixture
        .state
        .run_write(async |write| pursue_goal(write, &fixture.agent, at).await)
        .await?;
    Ok(())
}

async fn removal_requests(fixture: &Fixture, waiting: &CreatedTask) -> Result<[String; 2]> {
    fixture.state.run_write(async |write| lorebay_core::ask_question(write, &fixture.agent, SPACE, serde_json::from_value(serde_json::json!({"to":fixture.person.person_id,"question":"Continue?","task_id":waiting.task_id,"wait":true}))?).await.map_err(anyhow::Error::from)).await?;
    let request = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(waiting)),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "pending-guide".into(),
                        None,
                        "Summary".into(),
                        "Content".into(),
                    )?,
                    rationale: Some("Publish the guide".into()),
                },
            )
            .await
        })
        .await?;
    let taskless = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "pending-space-guide".into(),
                        None,
                        "Space summary".into(),
                        "Space content".into(),
                    )?,
                    rationale: Some("Publish the guide".into()),
                },
            )
            .await
        })
        .await?;
    Ok([
        request.person_request.details.id,
        taskless.person_request.details.id,
    ])
}

async fn preview_removal(fixture: &Fixture, work: &RemovalWork) -> Result<AgentDeparture> {
    let transaction = fixture.database.begin().await?;
    let sponsor = lorebay_core::preview_sponsored_agent_departure(
        &transaction,
        &fixture.person.tenant_id,
        fixture.person.person_id(),
        (None, lorebay_core::AgentMembershipEffect::Keep),
    )
    .await?;
    transaction.rollback().await?;
    assert_eq!(
        (
            sponsor.spaces,
            sponsor.working_tasks,
            sponsor.planned_assignments
        ),
        (2, 7, 1)
    );
    let preview = remove_agent(
        &fixture.state,
        &fixture.person,
        SPACE,
        fixture.agent.agent()?,
        false,
    )
    .await?;
    assert_eq!(preview.outcome, "preview");
    assert_departure_read_policies(fixture, &preview.effects).await?;
    assert_eq!(
        (
            preview.effects.spaces,
            preview.effects.working_tasks,
            preview.effects.planned_assignments,
            preview.effects.requests
        ),
        (1, 4, 1, 4)
    );
    assert_eq!(
        serde_json::to_value(fixture.read(&work.tasks[0]).await.task)?,
        work.before[0]
    );
    let (unchanged, _) =
        read_person_request_by_id(&fixture.state, &fixture.person, &work.requests[0]).await?;
    assert_eq!(unchanged.details.status, PersonRequestStatus::Pending);
    Ok(preview.effects)
}

async fn remove_control_work(
    fixture: &Fixture,
    work: &RemovalWork,
    preview: &AgentDeparture,
) -> Result<()> {
    let state = &fixture.state;
    let removed = remove_agent(state, &fixture.person, SPACE, fixture.agent.agent()?, true).await?;
    assert_eq!(removed.outcome, "done");
    assert_departure_events(fixture, &removed.effects).await?;
    assert_cascade_work(fixture, work).await?;
    assert_eq!(
        serde_json::to_value(&removed.effects)?,
        serde_json::to_value(preview)?
    );
    assert_eq!(
        serde_json::to_value(fixture.read(&work.shared).await.task)?,
        work.before[3]
    );
    let (shared, _) =
        read_person_request_by_id(state, &fixture.person, &work.shared_request).await?;
    assert_eq!(shared.details.status, PersonRequestStatus::Pending);
    assert_eq!(removed.effects.returned_task_keys[0].key, work.planned.key);
    for task in &work.tasks {
        let task = fixture.read(task).await.task;
        assert_eq!(task.state, TaskState::Canceled);
        assert_eq!(task.state_reason.as_deref(), Some("disconnected by alice"));
        assert!(task.holder.is_none());
        assert_eq!(task.state_changed_by.as_deref(), Some("alice"));
    }
    for id in &work.requests {
        let (withdrawn, _) = read_person_request_by_id(state, &fixture.person, id).await?;
        assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
        assert_eq!(withdrawn.details.cause.as_deref(), Some("agent_removed"));
        assert_eq!(
            withdrawn.details.reason.as_deref(),
            Some("disconnected by alice")
        );
        assert!(withdrawn.details.waits_on.is_none());
        assert!(withdrawn.decided_at.is_some());
    }
    for path in ["pending-guide", "pending-space-guide"] {
        state
            .run_write(async |write| {
                create_knowledge_entry(
                    write,
                    &fixture.person,
                    SPACE,
                    NewKnowledgeEntry::new(path.into(), None, "Reusable".into(), "Content".into())?,
                )
                .await
            })
            .await?;
    }
    Ok(())
}

async fn assert_control_isolation_and_repeat(fixture: &Fixture, work: &RemovalWork) -> Result<()> {
    let planned = fixture.read(&work.planned).await.task;
    assert_eq!(planned.state, TaskState::Planned);
    assert!(planned.holder.is_none());
    assert_eq!(planned.agent_id.as_deref(), Some(fixture.agent.agent()?));
    assert_eq!(
        planned.state_reason.as_deref(),
        Some("disconnected by alice")
    );
    let claimed = fixture
        .state
        .run_write(async |write| claim_task(write, &work.peer, target(&work.planned)).await)
        .await?
        .task;
    assert_eq!(claimed.state, TaskState::Working);
    assert!(claimed.state_reason.is_none());
    assert_eq!(claimed.started_at, planned.started_at);
    assert_eq!(
        planned.planner_agent_id.as_deref(),
        Some(fixture.agent.agent()?)
    );
    assert_eq!(
        serde_json::to_value(fixture.read(&work.unrelated).await.task)?,
        work.before[1]
    );
    assert_eq!(
        serde_json::to_value(
            fixture
                .read_in_space(&work.other, &work.other_work)
                .await
                .task
        )?,
        work.before[2]
    );
    let again = remove_agent(
        &fixture.state,
        &fixture.person,
        SPACE,
        fixture.agent.agent()?,
        true,
    )
    .await?;
    assert_eq!(
        serde_json::to_value(again.effects)?,
        serde_json::json!({"spaces":0,"working_tasks":0,"planned_assignments":0,"requests":0,"released_goals":0,"canceled_task_keys":[],"returned_task_keys":[],"withdrawn_request_keys":[],"released_goal_keys":[]})
    );
    Ok(())
}

async fn new_work(
    fixture: &Fixture,
    caller: &Caller,
    space: &str,
    name: &str,
) -> Result<CreatedTask> {
    Ok(fixture
        .state
        .run_write(async |write| create_task(write, caller, space, title(name)).await)
        .await?)
}

async fn shared_plan_request(
    fixture: &Fixture,
    peer: &Caller,
    parent: &CreatedTask,
) -> Result<(CreatedTask, String)> {
    let state = &fixture.state;
    let planned = planned_assignment(fixture, parent, None).await?;
    let mut ids = Vec::new();
    for (caller, wait) in [(&fixture.agent, false), (peer, true)] {
        if wait {
            state
                .run_write(async |write| claim_task(write, peer, target(&planned)).await)
                .await?;
            state
                .run_write(async |write| {
                    ask_question(
                        write,
                        peer,
                        SPACE,
                        AskQuestion::builder()
                            .to(fixture.person.person_id.clone())
                            .question("Continue shared work?")
                            .task_id(Some(planned.task_id.clone()))
                            .wait(true)
                            .build(),
                    )
                    .await
                })
                .await?;
        }
        let source = PersonRequestSource::Task(target(&planned));
        let request = state
            .run_write(async |write| {
                submit_person_request(
                    write,
                    caller,
                    source,
                    PersonRequestContent::Create {
                        entry: NewKnowledgeEntry::new(
                            format!("shared-{wait}"),
                            None,
                            "Review".into(),
                            "Body".into(),
                        )?,
                        rationale: Some("Publish the guide".into()),
                    },
                )
                .await
            })
            .await?;
        ids.push(request.person_request.details.id);
    }
    assert_ne!(
        ids[0], ids[1],
        "a new claim opens its own batch so the earlier requester cannot withdraw it"
    );
    Ok((planned, ids.remove(0)))
}

async fn planned_assignment(
    fixture: &Fixture,
    parent: &CreatedTask,
    holder: Option<&Caller>,
) -> Result<CreatedTask> {
    let planned = planned_for(fixture, &fixture.agent, parent).await?;
    if let Some(holder) = holder {
        fixture
            .state
            .run_write(async |write| claim_task(write, holder, target(&planned)).await)
            .await?;
    }
    Ok(planned)
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PendingDemotion {
    owner: Caller,
    request: String,
    taskless: String,
    held: CreatedTask,
}

async fn demotion_owner(fixture: &Fixture) -> Result<Caller> {
    let state = &fixture.state;
    let bob = Caller {
        person_id: Uuid::now_v7().to_string(),
        ..fixture.person.clone()
    };
    state
        .run_write(async |write| {
            add_person(
                write,
                &bob.tenant_id,
                TenantKind::Org,
                &bob.person_id,
                PersonDetails::new("bob".into(), "Bob".into())?,
            )
            .await
        })
        .await?;
    add_space_member(state, &fixture.person, SPACE, "bob", SpaceRole::Contributor).await?;
    change_space_member_role(state, &fixture.person, SPACE, "bob", SpaceRole::Owner).await?;
    require_join_approval(fixture).await?;
    Ok(bob)
}

async fn require_join_approval(fixture: &Fixture) -> Result<()> {
    fixture
        .state
        .run_write(async |write| {
            change_space(
                write,
                &fixture.person,
                SPACE,
                SpaceChanges::new(None, None, None, Some(true), None)?,
            )
            .await
        })
        .await?;
    Ok(())
}

async fn assert_declined_join_unchanged(fixture: &Fixture, owner: &Caller) -> Result<()> {
    let state = &fixture.state;
    let declined = fixture
        .agent_named(&fixture.person, "Declined joiner")
        .await;
    let declined_request = pending_join_id(fixture, &declined).await?;
    decide_agent_join(state, owner, &declined_request, false).await?;
    for confirm in [false, true] {
        let effects = remove_agent(state, &fixture.person, SPACE, declined.agent()?, confirm)
            .await?
            .effects;
        assert_eq!(effects.spaces, 0);
    }
    assert_eq!(
        read_agent_admissions(state, owner, declined.agent()?)
            .await?
            .remove(0)
            .state,
        "declined"
    );
    Ok(())
}

async fn pending_join_before_demotion(fixture: &Fixture, peer: &Caller) -> Result<PendingDemotion> {
    let state = &fixture.state;
    let bob = demotion_owner(fixture).await?;
    assert_declined_join_unchanged(fixture, &bob).await?;
    let held = new_work(fixture, peer, SPACE, "Long-name departure").await?;
    let pending = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Pending joiner".into(),
        }),
        ..fixture.agent.clone()
    };
    fixture.join_agent(&pending, SPACE).await;
    let admission = read_agent_admissions(state, &fixture.person, pending.agent()?)
        .await?
        .remove(0);
    assert_eq!(admission.state, "pending");
    let request = admission.request.context("pending join request")?;
    let taskless = state
        .run_write(async |write| {
            submit_person_request(
                write,
                peer,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "demotion-guide".into(),
                        None,
                        "Summary".into(),
                        "Content".into(),
                    )?,
                    rationale: Some("Publish the guide".into()),
                },
            )
            .await
        })
        .await?;
    Ok(PendingDemotion::builder()
        .owner(bob)
        .held(held)
        .request(request)
        .taskless(taskless.person_request.details.id)
        .build())
}

async fn pending_join_survives_demotion(
    fixture: &Fixture,
    demotion: &PendingDemotion,
) -> Result<()> {
    let state = &fixture.state;
    let owner = &fixture.person;
    let details = PersonDetails::new("alice".into(), format!("雪\r\n{}", "é".repeat(1997)))?;
    state
        .run_write(async |write| {
            change_person(write, &owner.tenant_id, owner.person_id(), details).await
        })
        .await?;
    change_space_member_role(state, &demotion.owner, SPACE, "alice", SpaceRole::Viewer).await?;
    let (parent, _) = read_person_request_by_id(state, &demotion.owner, &demotion.request).await?;
    assert_eq!(parent.details.status, PersonRequestStatus::Pending);
    let approved = decide_agent_join(state, &demotion.owner, &demotion.request, true).await?;
    assert_eq!(approved.state, "active");
    let (withdrawn, _) =
        read_person_request_by_id(state, &demotion.owner, &demotion.taskless).await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        withdrawn.details.cause.as_deref(),
        Some("sponsor_role_changed")
    );
    let reason = withdrawn.details.reason.context("bounded Viewer reason")?;
    assert_eq!(reason.chars().count(), 2000);
    assert!(reason.starts_with("雪  é"));
    assert!(reason.ends_with("… became a Viewer of Team"));
    assert!(!reason.chars().any(char::is_control));
    let held = fixture.read(&demotion.held).await.task;
    assert_eq!(held.state, TaskState::Canceled);
    assert_eq!(held.state_reason.as_deref(), Some(reason.as_str()));
    assert_viewer_cancellation(
        fixture,
        demotion,
        held.agent_id.as_deref().context("last task agent")?,
    )
    .await?;
    state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &demotion.owner,
                SPACE,
                NewKnowledgeEntry::new(
                    "demotion-guide".into(),
                    None,
                    "Released".into(),
                    "Body".into(),
                )?,
            )
            .await
        })
        .await?;
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    clippy::unwrap_used,
    reason = "one last-space removal race and recovery scenario with expected refusals"
)]
async fn assert_last_space_departure_repeats(fixture: &Fixture, last_space: &str) -> Result<()> {
    let page = || {
        lorebay_core::PageOptions::builder()
            .page_size(25_u64)
            .cursor(None)
            .build()
    };
    let state = &fixture.state;
    assert!(matches!(
        lorebay_core::read_space(state, &fixture.agent, SPACE).await,
        Err(lorebay_core::SpaceError::Access(
            lorebay_core::SpaceAccessError::AgentDisconnected { .. }
        ))
    ));
    remove_agent(
        state,
        &fixture.person,
        last_space,
        fixture.agent.agent()?,
        true,
    )
    .await?;
    let (a, b) = tokio::join!(
        lorebay_core::list_spaces(state, &fixture.agent, page(), None),
        lorebay_core::list_spaces(state, &fixture.agent, page(), None)
    );
    let (a, b) = (a.unwrap_err(), b.unwrap_err());
    assert_eq!(a.code(), "agent.disconnected");
    assert_eq!(a.to_string(), b.to_string());
    let empty =
        lorebay_core::read_agent_session_start_spaces(state, &fixture.agent, page()).await?;
    assert!(empty.items.is_empty());
    let personal = Caller {
        tenant_kind: lorebay_core::TenantKind::Personal,
        ..fixture.agent.clone()
    };
    assert!(matches!(
        lorebay_core::create_space_for_agent(
            state,
            &personal,
            NewSpace::new("Unavailable".into(), None)?,
            false
        )
        .await,
        Err(lorebay_core::SpaceError::FeatureUnsupported)
    ));
    let created = lorebay_core::create_space_for_agent(
        state,
        &fixture.agent,
        NewSpace::new("Agent-owned work".into(), None)?,
        false,
    )
    .await?;
    assert_eq!(created.space.role, lorebay_core::SpaceRole::Contributor);
    assert!(
        created
            .space
            .short_link
            .as_deref()
            .is_some_and(|link| link.contains("/s/"))
    );
    assert_eq!(
        lorebay_core::read_space(state, &fixture.person, &created.space.id)
            .await?
            .role,
        lorebay_core::SpaceRole::Owner
    );
    assert_eq!(
        lorebay_core::list_spaces(state, &fixture.agent, page(), None)
            .await?
            .items
            .len(),
        1
    );
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one leaving/removal comparison restores the shared owner fixture"
)]
async fn assert_sponsor_departure_words(fixture: &Fixture, canceled: &[String]) -> Result<()> {
    let state = &fixture.state;
    let observer = super::history_observer(fixture, state).await?;
    for (actor, verb) in [(&fixture.person, "left"), (&observer, "was removed from")] {
        let agent = fixture.agent_named(&fixture.person, verb).await;
        fixture.join_agent(&fixture.agent, SPACE).await;
        let mixed = if verb == "left" {
            None
        } else {
            Some(mixed_departure_plan(fixture, &agent, &observer).await?)
        };
        let joined = wait_for_events(&fixture.database, 1, |event| {
            event
                .actor
                .as_ref()
                .is_some_and(|actor| actor.agent_id == agent.agent_id())
        })
        .await?;
        let before = joined.last().context("new agent's join event")?.position;
        lorebay_core::remove_space_member(
            state,
            actor,
            SPACE,
            "alice",
            RemovalConfirmation::Confirmed,
        )
        .await?;
        let events = wait_for_events(&fixture.database, 1, |event| {
            event.position > before && event.kind == "member.removed"
        })
        .await?;
        let removal = events
            .iter()
            .rev()
            .find(|event| event.kind == "member.removed")
            .context("member removal event")?;
        assert_eq!(
            removal.metadata["canceled_tasks"],
            if verb == "left" {
                serde_json::json!(canceled)
            } else {
                let mut keys = mixed
                    .as_ref()
                    .context("mixed sponsor cascade")?
                    .0
                    .iter()
                    .map(|task| task.key.clone())
                    .collect::<Vec<_>>();
                keys.sort();
                serde_json::json!(keys)
            }
        );
        if let Some(([_, child], foreign, previous)) = &mixed {
            let event = events
                .iter()
                .find(|event| {
                    event.kind == "task.canceled"
                        && event
                            .refs
                            .record
                            .as_ref()
                            .and_then(|record| record.key.as_ref())
                            == Some(&child.key)
                })
                .context("returned plan cancellation")?;
            assert_eq!(event.metadata["agent"], agent.agent()?);
            assert_eq!(
                event.recipients,
                vec![Uuid::parse_str(fixture.person.person_id())?]
            );
            let facts = lorebay_core::moment_facts(
                &fixture.database,
                &lorebay_core::FactsReader::Audit {
                    tenant_id: Uuid::parse_str(&fixture.person.tenant_id)?,
                },
                &[event.id],
            )
            .await?;
            assert_eq!(
                facts[&event.id][&Uuid::parse_str(agent.agent()?)?],
                agent.agent.as_ref().context("planning agent")?.name
            );
            let task = lorebay_core::read_task(state, &observer, SPACE, &child.key, None)
                .await?
                .task;
            assert_eq!(task.agent_id.as_deref(), Some(previous.agent()?));
            assert_eq!(task.planner_agent_id.as_deref(), Some(agent.agent()?));
            assert_eq!(
                lorebay_core::read_task(state, &observer, SPACE, &foreign.key, None)
                    .await?
                    .task
                    .state,
                TaskState::Canceled
            );
        }

        let error = lorebay_core::list_spaces(
            state,
            &agent,
            lorebay_core::PageOptions::builder()
                .page_size(25_u64)
                .cursor(None)
                .build(),
            None,
        )
        .await
        .err()
        .ok_or_else(|| anyhow::anyhow!("last-space sponsor departure must refuse work"))?;
        assert_eq!(error.code(), "space.sponsor_removed");
        let sentence = error.to_string();
        assert!(
            sentence.contains(&format!("alice {verb} Team.")),
            "{sentence}"
        );
        assert_eq!(
            sentence.contains("an owner or admin of Team can add alice back."),
            verb != "left",
            "{sentence}"
        );
        assert!(!sentence.contains("Server admin"));
        if verb == "left" {
            end_remaining_memberships(fixture, &observer).await?;
            fixture.join_agent(&fixture.agent, "agent-owned-work").await;
        }
        let targeted = lorebay_core::read_space(state, &fixture.agent, SPACE)
            .await
            .err()
            .ok_or_else(|| {
                anyhow::anyhow!("non-last-space sponsor departure must refuse access")
            })?;
        assert_eq!(targeted.code(), "space.sponsor_removed");
        assert!(
            targeted
                .to_string()
                .contains(&format!("alice {verb} the space."))
        );
        lorebay_core::add_space_member(
            state,
            &observer,
            SPACE,
            "alice",
            lorebay_core::SpaceRole::Contributor,
        )
        .await?;
        change_space_member_role(
            state,
            &observer,
            SPACE,
            "alice",
            lorebay_core::SpaceRole::Owner,
        )
        .await?;
    }
    let observer_person =
        lorebay_core::person_by_id(&fixture.database, &observer.tenant_id, &observer.person_id)
            .await?
            .context("temporary space owner")?;
    lorebay_core::remove_space_member(
        state,
        &fixture.person,
        SPACE,
        &observer_person.username,
        RemovalConfirmation::Confirmed,
    )
    .await?;
    Ok(())
}

async fn end_remaining_memberships(fixture: &Fixture, actor: &Caller) -> Result<()> {
    let input = lorebay_core::AgentDepartureInput::builder()
        .agent_id(fixture.agent.agent()?)
        .space_id(None)
        .cause("agent_disconnected")
        .reason(lorebay_core::agent_work_reason(
            "an owner",
            None,
            lorebay_core::TextSettings::default().reason,
        ))
        .actor_id(Some(actor.person_id.clone()))
        .now(chrono::Utc::now().timestamp_millis())
        .membership(lorebay_core::AgentMembershipEffect::Remove)
        .build();
    let tx = fixture.database.begin().await?;
    let preview = lorebay_core::preview_agent_departure(&tx, &actor.tenant_id, &input).await?;
    tx.rollback().await?;
    assert_eq!(preview.spaces, 1);
    let applied = fixture
        .state
        .run_write(async |write| {
            write
                .begin_operation(actor, WriteOperation::RemoveAgent, CallTarget::None)
                .await??;
            let effects = lorebay_core::end_agent_work(write, &actor.tenant_id, &input).await?;
            write.record(WriteOperation::RemoveAgent, &actor.tenant_id, Vec::new());
            write.record_departure(&effects)?;
            Ok::<_, anyhow::Error>(effects)
        })
        .await?;
    assert_eq!(
        serde_json::to_value(applied)?,
        serde_json::to_value(preview)?
    );
    Ok(())
}

async fn assert_concurrent_last_two_space_removal(fixture: &Fixture) -> Result<()> {
    let state = &fixture.state;
    let first_space = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Race A".into(), None)?,
    )
    .await?;
    let second_space = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Race B".into(), None)?,
    )
    .await?;
    let agent = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Two-space racer".into(),
        }),
        ..fixture.person.clone()
    };
    fixture.join_agent(&agent, &first_space.slug).await;
    fixture.join_agent(&agent, &second_space.slug).await;
    let held = Pause::default();
    let paused = fixture.state_with(Gates {
        before_commit: Some(held.gate()),
        ..Gates::default()
    });
    let actor = fixture.person.clone();
    let agent_id = agent.agent()?.to_owned();
    let slug_a = first_space.slug.clone();
    let removing_a =
        tokio::spawn(async move { remove_agent(&paused, &actor, &slug_a, &agent_id, true).await });
    held.reached().await;
    let removing_b =
        spawn_synchronized_removal(fixture, &second_space.slug, agent.agent()?).await?;
    held.release();
    removing_a.await??;
    removing_b.await??;
    assert_repeated_departure_notice(state, &agent).await
}

async fn spawn_synchronized_removal(
    fixture: &Fixture,
    slug: &str,
    agent_id: &str,
) -> Result<JoinHandle<Result<()>>> {
    let actor = fixture.person.clone();
    let target_agent = agent_id.to_owned();
    let target_slug = slug.to_owned();
    if fixture.database.get_database_backend() == DbBackend::Postgres {
        let (other, mut pid) = fixture.state_reporting_pid();
        let task = tokio::spawn(async move {
            remove_agent(&other, &actor, &target_slug, &target_agent, true).await?;
            Ok(())
        });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        Ok(task)
    } else {
        let started = Arc::new(Notify::new());
        let other = fixture.state_with(Gates {
            begin_started: Some(started.clone()),
            ..Gates::default()
        });
        let task = tokio::spawn(async move {
            remove_agent(&other, &actor, &target_slug, &target_agent, true).await?;
            Ok(())
        });
        timeout(TIMEOUT, started.notified()).await?;
        Ok(task)
    }
}

async fn assert_repeated_departure_notice(
    state: &lorebay_core::LibraryState,
    agent: &Caller,
) -> Result<()> {
    let first = lorebay_core::list_spaces(state, agent, page(), None)
        .await
        .err()
        .context("expected departure refusal")?;
    assert_eq!(first.code(), "agent.disconnected");
    let second = lorebay_core::list_spaces(state, agent, page(), None)
        .await
        .err()
        .context("expected repeated departure refusal")?;
    assert_eq!(second.to_string(), first.to_string());
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one held-first-join versus last-two-space removal race on SQLite and PostgreSQL"
)]
async fn assert_first_join_removal_race(fixture: &Fixture) -> Result<()> {
    let state = &fixture.state;
    let space_b = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Join race B".into(), None)?,
    )
    .await?;
    let space_c = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Join race C".into(), None)?,
    )
    .await?;
    let agent = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "First-join racer".into(),
        }),
        ..fixture.person.clone()
    };
    fixture.join_agent(&agent, &space_b.slug).await;
    let join_gate = Pause::default();
    let joining_state = fixture.state_with(Gates {
        before_commit: Some(join_gate.gate()),
        ..Gates::default()
    });
    let join_caller = agent.clone();
    let slug_c = space_c.slug.clone();
    let joining_c = tokio::spawn(async move {
        joining_state
            .run_write(async |write| admit_agent(write, &join_caller, &slug_c).await)
            .await
    });
    join_gate.reached().await;

    let is_postgres = fixture.database.get_database_backend() == DbBackend::Postgres;
    let remove_c_gate = Pause::default();
    let (report_pid, mut pid) = mpsc::unbounded_channel();
    let started_c = Arc::new(Notify::new());
    let paused_c = fixture.state_with(Gates {
        before_commit: Some(remove_c_gate.gate()),
        begin_started: (!is_postgres).then(|| started_c.clone()),
        report_pid: is_postgres.then_some(report_pid),
        ..Gates::default()
    });
    let actor_c = fixture.person.clone();
    let agent_id = agent.agent()?.to_owned();
    let slug_c = space_c.slug.clone();
    let mut removing_c =
        tokio::spawn(
            async move { remove_agent(&paused_c, &actor_c, &slug_c, &agent_id, true).await },
        );

    if fixture.database.get_database_backend() == DbBackend::Postgres {
        let pid_c = next_pid(&mut pid).await;
        let outcome_c = tokio::select! {
            res = &mut removing_c => Some(res?),
            () = fixture.wait_for_lock(pid_c) => None,
        };
        if let Some(outcome_c) = outcome_c {
            assert!(
                matches!(outcome_c, Err(lorebay_core::AgentMembershipError::NotFound)),
                "uncommitted join must appear absent rather than skipping sponsor lock: {outcome_c:?}"
            );
            join_gate.release();
            joining_c.await??;
            remove_agent(state, &fixture.person, &space_b.slug, agent.agent()?, true).await?;
            remove_agent(state, &fixture.person, &space_c.slug, agent.agent()?, true).await?;
        } else {
            join_gate.release();
            joining_c.await??;
            remove_c_gate.reached().await;
            remove_agent(state, &fixture.person, &space_b.slug, agent.agent()?, true).await?;
            remove_c_gate.release();
            removing_c.await??;
        }
    } else {
        timeout(TIMEOUT, started_c.notified()).await?;
        join_gate.release();
        joining_c.await??;
        remove_c_gate.reached().await;
        let started_b = Arc::new(Notify::new());
        let paused_b = fixture.state_with(Gates {
            begin_started: Some(started_b.clone()),
            ..Gates::default()
        });
        let actor_b = fixture.person.clone();
        let agent_id_b = agent.agent()?.to_owned();
        let slug_b = space_b.slug.clone();
        let removing_b = tokio::spawn(async move {
            remove_agent(&paused_b, &actor_b, &slug_b, &agent_id_b, true).await
        });
        timeout(TIMEOUT, started_b.notified()).await?;
        remove_c_gate.release();
        removing_c.await??;
        removing_b.await??;
    }

    assert_repeated_departure_notice(state, &agent).await
}

async fn setup_reclaimed_slug_race(
    fixture: &Fixture,
) -> Result<(lorebay_core::Space, lorebay_core::Space, String)> {
    let state = &fixture.state;
    let space_a = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Reclaim A".into(), Some("reclaim-a".into()))?,
    )
    .await?;
    let space_b = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Reclaim B".into(), Some("reclaim-b".into()))?,
    )
    .await?;
    state
        .run_write(async |write| {
            change_space(
                write,
                &fixture.person,
                &space_a.id,
                SpaceChanges::new(None, None, Some("reclaim-a-current".into()), None, None)?,
            )
            .await
        })
        .await?;
    let agent = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Slug racer".into(),
        }),
        ..fixture.person.clone()
    };
    fixture.join_agent(&agent, &space_a.id).await;
    fixture.join_agent(&agent, &space_b.id).await;
    let agent_id = agent.agent()?.to_owned();
    remove_agent(state, &fixture.person, &space_b.id, &agent_id, true).await?;
    Ok((space_a, space_b, agent_id))
}

async fn assert_reclaimed_slug_removal_race(fixture: &Fixture) -> Result<()> {
    let state = &fixture.state;
    let (space_a, space_b, agent_id) = setup_reclaimed_slug_race(fixture).await?;

    let held = fixture.database.begin().await?;
    held.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("space_person"))
            .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(&fixture.person.person_id)?))
            .lock(LockType::NoKeyUpdate),
    )
    .await?;
    let records = Records::default();
    let (report_pid, mut pid) = mpsc::unbounded_channel();
    let tracked = fixture.state_with(Gates {
        report_pid: Some(report_pid),
        records: Some(records.clone()),
        ..Gates::default()
    });
    let actor = fixture.person.clone();
    let target_agent = agent_id.clone();
    let removing = tokio::spawn(async move {
        remove_agent(&tracked, &actor, "reclaim-a", &target_agent, true).await
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    let Err(err) = state
        .run_write(async |write| {
            change_space(
                write,
                &fixture.person,
                &space_b.id,
                SpaceChanges::new(None, None, Some("reclaim-a".into()), None, None)?,
            )
            .await
        })
        .await
    else {
        anyhow::bail!("expected SlugTaken");
    };
    assert!(
        matches!(err, lorebay_core::SpaceError::SlugTaken { ref slug, .. } if slug == "reclaim-a"),
        "{err:?}"
    );
    held.rollback().await?;

    let removal = timeout(TIMEOUT, removing).await???;
    assert_reclaimed_slug_outcome(
        fixture,
        &removal,
        (&space_a.id, &space_b.id, &agent_id),
        &records,
    )
    .await
}

async fn assert_reclaimed_slug_outcome(
    fixture: &Fixture,
    removal: &lorebay_core::AgentRemoval,
    (space_a_id, space_b_id, agent_id): (&str, &str, &str),
    records: &Records,
) -> Result<()> {
    assert_eq!(removal.space.id, space_a_id);
    assert_eq!(removal.space.slug, "reclaim-a-current");
    assert_eq!(removal.effects.spaces, 1);
    for space_id in [space_a_id, space_b_id] {
        let members = list_space_members(
            &fixture.state,
            &fixture.person,
            space_id,
            page(),
            lorebay_core::SpaceMemberFilters::default(),
        )
        .await?;
        assert!(
            members
                .items
                .iter()
                .flat_map(|m| &m.agents)
                .all(|m| m.agent.id != agent_id)
        );
    }
    let recorded = records
        .lock()
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .iter()
        .flatten()
        .find(|r| r.operation == WriteOperation::RemoveAgent)
        .cloned()
        .context("RemoveAgent record")?;
    assert_eq!(
        recorded.refs[0].space_id,
        Some(Uuid::parse_str(space_a_id)?)
    );
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one pending admission cancellation checks membership and replay"
)]
async fn cancel_pending_join(fixture: &Fixture, original: &Caller) -> Result<()> {
    let sponsor = Caller {
        person_id: Uuid::now_v7().to_string(),
        agent: None,
        agent_sign_in_id: None,
        ..original.clone()
    };
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &sponsor.tenant_id,
                TenantKind::Org,
                &sponsor.person_id,
                PersonDetails::new("canceler".into(), "Canceler".into())?,
            )
            .await
        })
        .await?;
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "canceler",
        SpaceRole::Contributor,
    )
    .await?;
    let caller = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Canceled join".into(),
        }),
        ..sponsor.clone()
    };
    fixture.join_agent(&caller, SPACE).await;
    let admission = read_agent_admissions(&fixture.state, &fixture.person, caller.agent()?)
        .await?
        .remove(0);
    let id = admission.request.context("pending request")?;
    assert_join_hidden(fixture, &caller, &id).await;
    assert!(
        read_person_request_after_withdrawal(&fixture.state, &caller, &id)
            .await
            .is_err()
    );
    let withdraw = async |proposal| {
        fixture
            .state
            .run_write(async |write| {
                withdraw_person_request(write, &caller, PersonRequestTarget::Id(&id), proposal)
                    .await
            })
            .await
    };
    assert!(
        withdraw(Some("not-a-proposal"))
            .await
            .is_err_and(|error| error.code() == "validation.failed")
    );
    let first = withdraw(None).await?;
    let repeated = withdraw(None).await?;
    assert_eq!(
        serde_json::to_value(&first)?,
        serde_json::to_value(repeated)?
    );
    assert_eq!(first.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        first
            .details
            .agent_join
            .as_ref()
            .context("join admission")?
            .state,
        "removed"
    );
    assert_eq!(
        read_agent_admissions(&fixture.state, &fixture.person, caller.agent()?)
            .await?
            .remove(0)
            .state,
        "removed"
    );
    assert_eq!(
        read_person_request_after_withdrawal(&fixture.state, &caller, &id)
            .await?
            .details
            .status,
        PersonRequestStatus::Withdrawn
    );
    assert_join_hidden(fixture, &caller, &id).await;
    authorize_repeat(
        &fixture.state,
        &caller,
        WriteOperation::WithdrawRequest,
        CallTarget::Object(TargetKind::Request, &id),
    )
    .await?;
    remove_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "canceler",
        RemovalConfirmation::Confirmed,
    )
    .await?;
    assert!(
        withdraw(None)
            .await
            .is_err_and(|error| matches!(error, lorebay_core::PersonRequestError::NotFound))
    );
    assert!(
        read_person_request_after_withdrawal(&fixture.state, &caller, &id)
            .await
            .is_err_and(|error| matches!(error, lorebay_core::PersonRequestError::NotFound))
    );
    assert!(
        authorize_repeat(
            &fixture.state,
            &caller,
            WriteOperation::WithdrawRequest,
            CallTarget::Object(TargetKind::Request, &id)
        )
        .await
        .is_err()
    );
    assert!(matches!(
        decide_agent_join(&fixture.state, &fixture.person, &id, true).await,
        Err(lorebay_core::AgentMembershipError::Withdrawn(_))
    ));
    Ok(())
}

async fn assert_join_hidden(fixture: &Fixture, caller: &Caller, id: &str) {
    for read in [
        read_person_request_by_id(&fixture.state, caller, id)
            .await
            .map(|_| ()),
        read_person_request(&fixture.state, caller, SPACE, id)
            .await
            .map(|_| ()),
        read_person_request_in_namespace(&fixture.state, caller, id)
            .await
            .map(|_| ()),
    ] {
        assert!(read.is_err());
    }
}

async fn removed_join_requests_refuse_access(fixture: &Fixture) -> Result<()> {
    let state = &fixture.state;
    let caller = fixture
        .agent_named(&fixture.person, "Removed canceler")
        .await;
    let old = pending_join_id(fixture, &caller).await?;
    state
        .run_write(async |write| {
            withdraw_person_request(write, &caller, PersonRequestTarget::Id(&old), None).await
        })
        .await?;
    let other = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Join refuge".into(), None)?,
    )
    .await?;
    fixture.join_agent(&caller, &other.slug).await;
    fixture.join_agent(&caller, SPACE).await;
    let pending = pending_join_id(fixture, &caller).await?;
    remove_agent(state, &fixture.person, SPACE, caller.agent()?, true).await?;
    let (removed, _) = read_person_request_by_id(state, &fixture.person, &pending).await?;
    assert_eq!(removed.details.cause.as_deref(), Some("agent_removed"));
    for id in [&old, &pending] {
        assert!(matches!(
            read_person_request_after_withdrawal(state, &caller, id).await,
            Err(lorebay_core::PersonRequestError::NotFound)
        ));
        assert!(matches!(
            state
                .run_write(async |write| {
                    withdraw_person_request(write, &caller, PersonRequestTarget::Id(id), None).await
                })
                .await,
            Err(lorebay_core::PersonRequestError::NotFound)
        ));
        assert!(matches!(
            authorize_repeat(
                state,
                &caller,
                WriteOperation::WithdrawRequest,
                CallTarget::Object(TargetKind::Request, id)
            )
            .await,
            Err(lorebay_core::SpaceError::Access(
                lorebay_core::SpaceAccessError::NotFound
            ))
        ));
    }
    Ok(())
}

async fn pending_join_id(fixture: &Fixture, caller: &Caller) -> Result<String> {
    read_agent_admissions(&fixture.state, &fixture.person, caller.agent()?)
        .await?
        .into_iter()
        .find(|row| row.state == "pending")
        .context("pending admission")?
        .request
        .context("pending request")
}

async fn assert_departure_events(fixture: &Fixture, effects: &AgentDeparture) -> Result<()> {
    let events = read_departure_events(fixture, effects).await?;
    for (keys, kind, after) in [
        (&effects.canceled_task_keys, "task.canceled", "canceled"),
        (&effects.returned_task_keys, "task.unclaimed", "planned"),
        (
            &effects.withdrawn_request_keys,
            "request.withdrawn",
            "withdrawn",
        ),
    ] {
        for key in keys {
            let matching = events
                .iter()
                .filter(|event| {
                    event.kind == kind
                        && event.refs.space_id.map(|id| id.to_string()).as_ref()
                            == Some(&key.space_id)
                        && event
                            .refs
                            .record
                            .as_ref()
                            .and_then(|record| record.key.as_ref())
                            == Some(&key.key)
                })
                .collect::<Vec<_>>();
            assert_eq!(matching.len(), 1);
            let event = matching[0];
            assert_eq!(event.operation, "RemoveAgent");
            let actor = event.actor.as_ref().context("departure actor")?;
            assert_eq!(actor.person_id.to_string(), fixture.person.person_id);
            assert_eq!(actor.channel, lorebay_core::ActorChannel::WebApi);
            let states = event.states.as_ref().context("departure states")?;
            if kind == "request.withdrawn" {
                assert_eq!(states.before.as_deref(), Some("pending"));
                assert_withdrawal_metadata(fixture, event).await?;
            } else {
                assert!(matches!(
                    states.before.as_deref(),
                    Some("planned" | "working" | "waiting")
                ));
            }
            assert_eq!(states.after.as_deref(), Some(after));
            assert_eq!(event.metadata["cause"], "agent_removed");
            assert!(!serde_json::to_string(event)?.contains("disconnected by"));
            assert!(event.recipients.is_empty());
        }
    }
    Ok(())
}

async fn read_departure_events(
    fixture: &Fixture,
    effects: &AgentDeparture,
) -> Result<Vec<lorebay_core::Event>> {
    let expected = effects.canceled_task_keys.len()
        + effects.returned_task_keys.len()
        + effects.withdrawn_request_keys.len();
    if expected == 0 {
        return Ok(lorebay_core::read_events(
            &fixture.database,
            lorebay_core::Position::START,
            1_000,
        )
        .await?);
    }
    wait_for_events(&fixture.database, expected, |event| {
        let key = event
            .refs
            .record
            .as_ref()
            .and_then(|record| record.key.as_ref());
        let space = event.refs.space_id.map(|id| id.to_string());
        let keys = match event.kind.as_str() {
            "task.canceled" => &effects.canceled_task_keys,
            "task.unclaimed" => &effects.returned_task_keys,
            "request.withdrawn" => &effects.withdrawn_request_keys,
            _ => return false,
        };
        keys.iter()
            .any(|k| space.as_ref() == Some(&k.space_id) && key == Some(&k.key))
    })
    .await
}

async fn assert_withdrawal_metadata(fixture: &Fixture, event: &lorebay_core::Event) -> Result<()> {
    let id = event.refs.record.as_ref().context("request reference")?.id;
    let (request, _) =
        read_person_request_by_id(&fixture.state, &fixture.person, &id.to_string()).await?;
    assert_eq!(event.metadata["kind"], request.details.kind);
    assert_eq!(event.metadata["waits_on_after"], Value::Null);
    assert!(event.metadata["asker_agent"].is_string());
    assert_eq!(event.metadata["asker_sponsor"], fixture.person.person_id);
    Ok(())
}

async fn assert_viewer_cancellation(
    fixture: &Fixture,
    demotion: &PendingDemotion,
    agent: &str,
) -> Result<()> {
    let is_cancellation = |event: &lorebay_core::Event| {
        event.kind == "task.canceled"
            && event
                .refs
                .record
                .as_ref()
                .and_then(|record| record.key.as_ref())
                == Some(&demotion.held.key)
    };
    let events = wait_for_events(&fixture.database, 1, is_cancellation).await?;
    let event = events
        .iter()
        .find(|event| is_cancellation(event))
        .context("Viewer task cancellation")?;
    assert_eq!(event.operation, "ChangeMember");
    assert_eq!(
        event.recipients,
        vec![Uuid::parse_str(fixture.person.person_id())?]
    );
    assert_eq!(event.metadata["agent"], agent);
    assert_eq!(
        event
            .actor
            .as_ref()
            .context("Viewer actor")?
            .person_id
            .to_string(),
        demotion.owner.person_id
    );
    assert_eq!(event.metadata["cause"], "sponsor_role_changed");
    Ok(())
}

pub(super) async fn returned_assignment(fixture: &Fixture) -> Result<CreatedTask> {
    let parent = fixture.task("Surviving parent").await;
    let planned = planned_assignment(fixture, &parent, Some(&fixture.agent)).await?;
    fixture
        .state
        .run_write(async |write| {
            finish_task(
                write,
                &fixture.agent,
                target(&parent),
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
    Ok(planned)
}

async fn cascade_work(
    fixture: &Fixture,
    parent: &CreatedTask,
) -> Result<([CreatedTask; 2], String)> {
    let child = planned_assignment(fixture, parent, Some(&fixture.agent)).await?;
    let grandchild = planned_assignment(fixture, &child, None).await?;
    let request = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(&grandchild)),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "cascade-guide".into(),
                        None,
                        "Review".into(),
                        "Body".into(),
                    )?,
                    rationale: Some("Publish the guide".into()),
                },
            )
            .await
        })
        .await?;
    Ok(([child, grandchild], request.person_request.details.id))
}

async fn assert_cascade_work(fixture: &Fixture, work: &RemovalWork) -> Result<()> {
    for (task, parent) in [
        (&work.cascade[0], &work.tasks[0]),
        (&work.cascade[1], &work.cascade[0]),
    ] {
        let task = fixture.read(task).await.task;
        assert_eq!(task.state, TaskState::Canceled);
        assert!(task.holder.is_none());
        assert_eq!(
            task.parent.as_ref().map(|parent| &parent.key),
            Some(&parent.key)
        );
        assert_eq!(
            task.state_reason,
            Some(format!("not needed: {} was canceled", parent.key))
        );
        assert_eq!(
            task.planner_agent_id.as_deref(),
            Some(fixture.agent.agent()?)
        );
    }
    let (request, _) =
        read_person_request_by_id(&fixture.state, &fixture.person, &work.cascade_request).await?;
    assert_eq!(request.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(request.details.cause.as_deref(), Some("agent_removed"));
    assert_eq!(
        request.details.reason,
        fixture.read(&work.cascade[1]).await.task.state_reason
    );
    Ok(())
}

async fn planned_for(
    fixture: &Fixture,
    planner: &Caller,
    parent: &CreatedTask,
) -> Result<CreatedTask> {
    Ok(fixture
        .state
        .run_write(async |write| {
            plan_task(
                write,
                planner,
                SPACE,
                parent.task_id.expose(),
                title("Planned assignment"),
            )
            .await
        })
        .await?)
}

async fn mixed_departure_plan(
    fixture: &Fixture,
    planner: &Caller,
    other: &Caller,
) -> Result<([CreatedTask; 2], CreatedTask, Caller)> {
    let claimant = fixture.agent_named(other, "Previous claimant").await;
    let keeper = fixture.agent_named(other, "Keeping claimant").await;
    let parent = new_work(fixture, planner, SPACE, "Cascade parent").await?;
    let child = planned_for(fixture, planner, &parent).await?;
    fixture
        .state
        .run_write(async |write| claim_task(write, &claimant, target(&child)).await)
        .await?;
    let foreign = planned_for(fixture, &claimant, &child).await?;
    let earlier = new_work(fixture, planner, SPACE, "Earlier canceled parent").await?;
    let held = planned_for(fixture, planner, &earlier).await?;
    let sibling = planned_for(fixture, planner, &earlier).await?;
    fixture
        .state
        .run_write(async |write| claim_task(write, &claimant, target(&held)).await)
        .await?;
    fixture
        .state
        .run_write(async |write| claim_task(write, &keeper, target(&sibling)).await)
        .await?;
    let not_needed = "not needed".to_owned().try_into()?;
    fixture
        .state
        .run_write(async |write| {
            cancel_task(
                write,
                planner,
                target(&earlier),
                CancelTaskInput {
                    reason: TaskCancelReason::Agent {
                        code: TaskCancelCode::NotNeeded,
                        words: not_needed,
                        of: None,
                    },
                    side_effects: None,
                    confirm: true,
                },
            )
            .await
        })
        .await?;
    remove_agent(&fixture.state, other, SPACE, claimant.agent()?, true).await?;
    assert_eq!(fixture.read(&sibling).await.task.state, TaskState::Working);
    assert_eq!(fixture.read(&held).await.task.state, TaskState::Canceled);
    Ok(([parent, child], foreign, claimant))
}

async fn assert_departure_read_policies(fixture: &Fixture, effects: &AgentDeparture) -> Result<()> {
    for operation in ["get_task", "get_request", "get_goal"] {
        let state = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation,
                space_id: None,
            })),
            ..Gates::default()
        });
        let projected =
            lorebay_core::readable_agent_departure(&state, &fixture.person, effects.clone())
                .await?;
        assert_eq!(projected.working_tasks, effects.working_tasks);
        assert_eq!(projected.requests, effects.requests);
        assert_eq!(
            projected.canceled_task_keys.is_empty(),
            operation == "get_task"
        );
        assert_eq!(
            projected.returned_task_keys.is_empty(),
            operation == "get_task"
        );
        assert_eq!(
            projected.withdrawn_request_keys.is_empty(),
            operation == "get_request"
        );
        assert_eq!(projected.released_goals, effects.released_goals);
        assert_eq!(
            projected.released_goal_keys.is_empty(),
            operation == "get_goal"
        );
    }

    Ok(())
}

#[tokio::test]
async fn join_and_lead_answer_both_finish() {
    super::with_postgres(async |fixture| join_with_lead_answer(fixture).await.unwrap()).await;
}

async fn join_with_lead_answer(fixture: &Fixture) -> Result<()> {
    let (state, owner) = (&fixture.state, &fixture.person);
    let space = create_space_as_owner(
        state,
        owner,
        NewSpace::new("Reviewed joins".into(), None)?
            .agent_joining(true, SpaceRole::Contributor)?,
    )
    .await?;
    fixture.join_agent(&fixture.agent, &space.id).await;
    let request = read_agent_admissions(state, owner, fixture.agent.agent()?)
        .await?
        .remove(0)
        .request
        .context("pending join request")?;
    let lead = owner.clone();
    let joiner = join_with_space_write(fixture, &space.id, |state| async move {
        let decided = decide_agent_join(&state, &lead, &request, true).await?;
        assert_eq!(decided.state, "active");
        Ok(())
    })
    .await?;
    let admission = read_agent_admissions(state, owner, joiner.agent()?)
        .await?
        .remove(0);
    assert_eq!(admission.state, "pending");
    Ok(())
}

#[tokio::test]
async fn join_and_agent_removal_both_finish() {
    super::with_postgres(async |fixture| join_with_agent_removal(fixture).await.unwrap()).await;
}

async fn join_with_agent_removal(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let space = read_space(state, owner, SPACE).await?;
    let research = fixture.agent.agent()?;
    let target = research.to_owned();
    let removing = owner.clone();
    let joiner = join_with_space_write(fixture, &space.id, |state| async move {
        let removal = remove_agent(&state, &removing, SPACE, &target, true).await?;
        assert_eq!(removal.outcome, "done");
        Ok(())
    })
    .await?;
    let removed = read_agent_admissions(state, owner, research)
        .await?
        .remove(0);
    assert_eq!(removed.state, "removed");
    let admission = read_agent_admissions(state, owner, joiner.agent()?)
        .await?
        .remove(0);
    assert_eq!(admission.state, "active");
    Ok(())
}

async fn join_with_space_write<F>(
    fixture: &Fixture,
    space: &str,
    write: impl FnOnce(LibraryState) -> F,
) -> Result<Caller>
where
    F: Future<Output = Result<()>> + Send + 'static,
{
    let (bob, _) = org_member(
        &fixture.state,
        &Default::default(),
        &fixture.person,
        "bob",
        &[space],
    )
    .await;
    let joiner = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Second joiner".into(),
        }),
        ..bob
    };
    let blocker = fixture.database.begin().await?;
    let first_member = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("member"))
        .and_where(Expr::col(Alias::new("space_id")).eq(Uuid::parse_str(space)?))
        .order_by(Alias::new("id"), Order::Asc)
        .limit(1)
        .lock_exclusive()
        .to_owned();
    assert!(blocker.query_one(&first_member).await?.is_some());

    let (state, mut pid) = fixture.state_reporting_pid();
    let caller = joiner.clone();
    let space = space.to_owned();
    let joining = tokio::spawn(async move {
        state
            .run_write(async |write| admit_agent(write, &caller, &space).await)
            .await
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    let (state, mut pid) = fixture.state_reporting_pid();
    let competing = tokio::spawn(write(state));
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    blocker.rollback().await?;

    let (joined, competed) = timeout(TIMEOUT, async { tokio::join!(joining, competing) }).await?;
    joined?.context("agent join")?;
    competed?.context("competing space write")?;
    Ok(joiner)
}

#[tokio::test]
async fn archived_space_checks_agent_targets_without_exposing_hidden_ids() {
    super::with_postgres(async |fixture| archived_agent_targets(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| archived_agent_targets(fixture).await.unwrap()).await;
}

async fn archived_agent_targets(fixture: &Fixture) -> Result<()> {
    use crate::helpers::{org_member, rm_person};
    use lorebay_core::{archive_space, read_space};

    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let refuge = create_space_as_owner(state, owner, NewSpace::new("Refuge".into(), None)?).await?;
    let (sponsor, _) = org_member(
        state,
        &Default::default(),
        owner,
        "partner",
        &[SPACE, &refuge.id],
    )
    .await;
    let agent = fixture.agent_named(&sponsor, "Partner tool").await;
    fixture.join_agent(&agent, &refuge.id).await;
    let opened = state
        .run_write(async |write| {
            submit_person_request(
                write,
                &sponsor,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "draft.md".into(),
                        None,
                        "A draft".into(),
                        "Draft text".into(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await?;
    let hidden = opened.person_request.details.proposals[0].target.id.clone();
    archive_space(state, owner, SPACE, true).await?;
    let archived = read_space(state, &agent, SPACE)
        .await
        .err()
        .context("expected an archive refusal")?;
    assert_eq!(archived.code(), "space.archived");
    assert_eq!(
        archived.to_string(),
        "The space is archived. You can't do that here."
    );
    check_hidden_knowledge_target(state, &agent, &hidden).await?;
    rm_person(state, &sponsor.tenant_id, sponsor.person_id()).await?;
    let space = read_space(state, &agent, SPACE)
        .await
        .err()
        .context("expected refusal")?;
    assert_eq!(space.code(), "not_found.generic");
    assert!(!space.to_string().contains("Team"));
    Ok(())
}

async fn check_hidden_knowledge_target(
    state: &lorebay_core::LibraryState,
    agent: &Caller,
    hidden: &str,
) -> Result<()> {
    use lorebay_core::read_knowledge_entry_by_id;
    let unknown = Uuid::now_v7().to_string();
    let expected = read_knowledge_entry_by_id(state, agent, &unknown)
        .await
        .err()
        .context("expected refusal")?;
    let hidden = read_knowledge_entry_by_id(state, agent, hidden)
        .await
        .err()
        .context("expected refusal")?;
    assert_eq!(hidden.code(), expected.code());
    assert_eq!(hidden.to_string(), expected.to_string());
    Ok(())
}

#[tokio::test]
async fn join_space_keeps_admission_when_removed_agent_waits() {
    super::with_postgres(async |fixture| waiting_rejoin(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| waiting_rejoin(fixture).await.unwrap()).await;
}

async fn waiting_rejoin(fixture: &Fixture) -> Result<()> {
    let agent = wait_to_rejoin(fixture).await?;
    let notice = lorebay_core::read_departure_notice(&fixture.state, &fixture.agent).await?;
    assert!(notice.is_none(), "{notice:?}");
    assert_eq!(listed_joined_at(fixture, agent, false).await?, Some(None));
    let transaction = fixture.database.begin().await?;
    let tenant = &fixture.person.tenant_id;
    assert!(is_admitted_agent(&transaction, tenant, Uuid::parse_str(agent)?).await?);
    Ok(())
}

#[tokio::test]
async fn removed_agent_returns_as_viewer_after_lead_approval() {
    super::with_postgres(async |fixture| approve_viewer_return(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| approve_viewer_return(fixture).await.unwrap()).await;
}

async fn approve_viewer_return(fixture: &Fixture) -> Result<()> {
    let (state, owner, agent) = (&fixture.state, &fixture.person, &fixture.agent);
    let space = create_space_as_owner(
        state,
        owner,
        NewSpace::new("Review".into(), None)?.agent_joining(false, SpaceRole::Contributor)?,
    )
    .await?;
    fixture.join_agent(agent, &space.id).await;
    let transaction = fixture.database.begin().await?;
    let code = agent_join_code(&transaction, &agent.tenant_id, &space.id).await?;
    transaction.commit().await?;
    remove_agent(state, owner, &space.id, agent.agent()?, true).await?;
    assert!(read_space(state, agent, &space.id).await.is_err());
    let defaults = SpaceChanges::new(None, None, None, None, Some(SpaceRole::Viewer))?;
    state
        .run_write(async |write| change_space(write, owner, &space.id, defaults).await)
        .await?;

    let first = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(first.state, "pending");
    assert_eq!(first.waiting_on.as_slice(), from_ref(&owner.person_id));
    let first_request = first.request.context("return request")?;
    let repeated = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(repeated.request.as_deref(), Some(first_request.as_str()));
    let pending = PersonRequestFilters::new(Some(PersonRequestStatus::Pending), None)?;
    let requests = list_person_requests(state, owner, &space.id, page(), pending).await?;
    assert_eq!(requests.items.len(), 1);
    assert!(read_space(state, agent, &space.id).await.is_err());
    decide_agent_join(state, owner, &first_request, false).await?;
    assert!(read_space(state, agent, &space.id).await.is_err());

    let retry = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(retry.state, "pending");
    let retry_request = retry.request.context("retry request")?;
    assert_ne!(retry_request, first_request);
    remove_agent(state, owner, &space.id, agent.agent()?, true).await?;
    let defaults = SpaceChanges::new(None, None, None, None, Some(SpaceRole::Contributor))?;
    state
        .run_write(async |write| change_space(write, owner, &space.id, defaults).await)
        .await?;
    let returning = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(returning.state, "pending");
    let return_request = returning.request.context("request after second removal")?;
    decide_agent_join(state, owner, &return_request, true).await?;
    let returned = read_space(state, agent, &space.id).await?;
    assert_eq!(returned.role, SpaceRole::Viewer);
    Ok(())
}

async fn return_with_code(fixture: &Fixture, space: &str, code: &str) -> Result<AgentAdmission> {
    let caller = &fixture.agent;
    let input = AgentAdmissionInput::builder()
        .agent(caller.agent.clone().context("named agent")?)
        .code(code)
        .now(lorebay_types::now_millis()?)
        .build();
    fixture
        .state
        .run_write(async |write| {
            write
                .begin_agent_join(caller, space, &input.agent.name, false)
                .await?;
            Ok(admit_named_agent(write, caller, input).await?)
        })
        .await
}

#[tokio::test]
async fn remove_agent_lists_no_former_agent_when_rejoin_waits() {
    super::with_postgres(async |fixture| removed_rejoin(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| removed_rejoin(fixture).await.unwrap()).await;
}

async fn removed_rejoin(fixture: &Fixture) -> Result<()> {
    let agent = wait_to_rejoin(fixture).await?;
    remove_agent(&fixture.state, &fixture.person, SPACE, agent, true).await?;
    assert_eq!(listed_joined_at(fixture, agent, true).await?, None);
    Ok(())
}

/// Removes the admitted agent, then leaves it waiting for a lead's OK to rejoin.
async fn wait_to_rejoin(fixture: &Fixture) -> Result<&str> {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let agent = fixture.agent.agent()?;
    let ask = SpaceChanges::new(None, None, None, Some(true), None)?;
    state
        .run_write(async |write| change_space(write, owner, SPACE, ask).await)
        .await?;
    remove_agent(state, owner, SPACE, agent, true).await?;
    fixture.join_agent(&fixture.agent, SPACE).await;
    Ok(agent)
}

/// The listed agent's `joined_at`; `None` when the list leaves the agent out.
async fn listed_joined_at(
    fixture: &Fixture,
    agent: &str,
    former: bool,
) -> Result<Option<Option<i64>>> {
    let filters = SpaceMemberFilters {
        former,
        ..Default::default()
    };
    let members =
        list_space_members(&fixture.state, &fixture.person, SPACE, page(), filters).await?;
    let mut agents = members.items.iter().flat_map(|row| &row.agents);
    Ok(agents
        .find(|row| row.agent.id == agent)
        .map(|row| row.joined_at))
}

async fn run_sponsor_departure_words(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let task = fixture.task("Sponsor departure work").await;
    let other = create_space_as_owner(
        &fixture.state,
        &fixture.person,
        NewSpace::new("Agent-owned work".into(), None)?,
    )
    .await?;
    fixture.join_agent(&fixture.agent, &other.slug).await;
    assert_sponsor_departure_words(fixture, &[task.key]).await
}

async fn run_pending_demotion(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let peer = fixture.agent_named(&fixture.person, "Other agent").await;
    let demotion = pending_join_before_demotion(fixture, &peer).await?;
    pending_join_survives_demotion(fixture, &demotion).await
}

async fn run_cancel_pending_join(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    require_join_approval(fixture).await?;
    cancel_pending_join(fixture, &fixture.agent).await
}

async fn run_removed_join_requests_refuse_access(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    require_join_approval(fixture).await?;
    removed_join_requests_refuse_access(fixture).await
}

#[tokio::test]
async fn removing_pending_return_keeps_renamed_space_unnamed() {
    super::with_postgres(async |fixture| assert_removed_return(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| assert_removed_return(fixture).await.unwrap()).await;
}

async fn assert_removed_return(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let (state, owner, agent) = (&fixture.state, &fixture.person, &fixture.agent);
    let space = read_space(state, owner, SPACE).await?;
    let space = rename_after_removing_agent(fixture, &space.id, "Renamed team").await?;
    let transaction = fixture.database.begin().await?;
    let code = agent_join_code(&transaction, &agent.tenant_id, &space.id).await?;
    transaction.commit().await?;
    let returning = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(returning.state, "pending");

    remove_agent(state, owner, &space.id, agent.agent()?, true).await?;
    let notice = lorebay_core::read_departure_notice(state, agent)
        .await?
        .context("expected a departure notice")?;
    assert_eq!(notice.code, "agent.disconnected");
    let refusal = read_space(state, agent, &space.id)
        .await
        .err()
        .context("expected a removal refusal")?;
    assert_eq!(refusal.code(), notice.code);
    for sentence in [notice.sentence, refusal.to_string()] {
        assert!(sentence.contains("removed from the space"), "{sentence}");
        assert!(!sentence.contains(&space.name), "{sentence}");
    }
    Ok(())
}

#[tokio::test]
async fn removed_agent_refusal_omits_renamed_space_without_departure_notice() {
    super::with_postgres(async |fixture| removed_agent_refusal(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| removed_agent_refusal(fixture).await.unwrap()).await;
}

async fn removed_agent_refusal(fixture: &Fixture) -> Result<()> {
    let (space, _) = removed_agent_with_other_space(fixture).await?;
    let (state, agent) = (&fixture.state, &fixture.agent);

    let refusal = read_space(state, agent, &space.id)
        .await
        .err()
        .context("expected a removal refusal")?;
    assert_eq!(refusal.code(), "agent.disconnected");
    assert!(refusal.to_string().contains("was removed from the space"));
    assert_eq!(space.name, "Renamed after removal");
    Ok(())
}

#[tokio::test]
async fn pending_return_omits_renamed_space_for_agent() {
    super::with_postgres(async |fixture| assert_pending_return(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| assert_pending_return(fixture).await.unwrap()).await;
}

async fn assert_pending_return(fixture: &Fixture) -> Result<()> {
    let (space, other) = removed_agent_with_other_space(fixture).await?;
    let (state, owner, agent) = (&fixture.state, &fixture.person, &fixture.agent);
    let transaction = fixture.database.begin().await?;
    let code = agent_join_code(&transaction, &agent.tenant_id, &space.id).await?;
    transaction.commit().await?;

    let returning = return_with_code(fixture, &space.id, &code).await?;
    let status = returning.status.context("pending return status")?;
    assert!(status.contains("admin of the space"), "{status}");
    for (caller, expected) in [(agent, "the space"), (owner, space.name.as_str())] {
        let status = read_agent_admissions(state, caller, agent.agent()?)
            .await?
            .into_iter()
            .find(|admission| admission.space_id == space.id)
            .and_then(|admission| admission.status)
            .context("admission status")?;
        assert!(status.contains(&format!("admin of {expected}")), "{status}");
    }
    let AgentSpace::Ambiguous(choices) =
        resolve_agent_space(state, agent, CallOperation::Read("list_tasks"), None).await?
    else {
        anyhow::bail!("expected a space choice");
    };
    let [unnamed, active] = choices.as_slice() else {
        anyhow::bail!("expected two space choices");
    };
    assert_eq!(unnamed.id, space.id);
    assert!(unnamed.waiting && unnamed.name.is_empty());
    assert_eq!((&active.id, &active.name), (&other.id, &other.name));
    Ok(())
}

async fn removed_agent_with_other_space(
    fixture: &Fixture,
) -> Result<(lorebay_core::Space, lorebay_core::Space)> {
    fixture.space().await;
    let (state, owner, agent) = (&fixture.state, &fixture.person, &fixture.agent);
    let other = create_space_as_owner(state, owner, NewSpace::new("Other".into(), None)?).await?;
    fixture.join_agent(agent, &other.id).await;
    let space = read_space(state, owner, SPACE).await?;
    let renamed = rename_after_removing_agent(fixture, &space.id, "Renamed after removal").await?;
    Ok((renamed, other))
}

async fn rename_after_removing_agent(
    fixture: &Fixture,
    space: &str,
    name: &str,
) -> Result<lorebay_core::Space> {
    let (state, owner, agent) = (&fixture.state, &fixture.person, &fixture.agent);
    remove_agent(state, owner, space, agent.agent()?, true).await?;
    let changes = SpaceChanges::new(Some(name.into()), None, None, None, None)?;
    Ok(state
        .run_write(async |write| change_space(write, owner, space, changes).await)
        .await?)
}

#[tokio::test]
async fn sponsor_removal_omits_name_from_earlier_departure() {
    super::with_postgres(async |fixture| assert_latest_departure(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| assert_latest_departure(fixture).await.unwrap()).await;
}

async fn assert_latest_departure(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let (sponsor, _) = org_member(state, &Default::default(), owner, "partner", &[SPACE]).await;
    let agent = fixture.agent_named(&sponsor, "Partner tool").await;
    let space = read_space(state, owner, SPACE).await?;
    lorebay_core::leave_space(
        state,
        &sponsor,
        &space.id,
        &Default::default(),
        RemovalConfirmation::Confirmed,
    )
    .await?;
    add_space_member(state, owner, &space.id, "partner", SpaceRole::Contributor).await?;
    let changes = SpaceChanges::new(Some("New name".into()), None, None, None, None)?;
    state
        .run_write(async |write| change_space(write, owner, &space.id, changes).await)
        .await?;
    remove_space_member(
        state,
        owner,
        &space.id,
        "partner",
        RemovalConfirmation::Confirmed,
    )
    .await?;

    let transaction = fixture.database.begin().await?;
    let code = agent_join_code(&transaction, &agent.tenant_id, &space.id).await?;
    let refusal = lorebay_core::space_for_join(&transaction, &agent, &code, "Partner tool")
        .await
        .err()
        .context("expected a sponsor removal refusal")?;
    assert!(
        refusal
            .to_string()
            .starts_with("partner was removed from the space.")
    );
    transaction.commit().await?;
    Ok(())
}

#[tokio::test]
async fn concurrent_last_two_space_removal_keeps_departure_notice() {
    super::with_postgres(async |fixture| {
        assert_concurrent_last_two_space_removal(fixture)
            .await
            .unwrap();
    })
    .await;
    super::with_sqlite(async |fixture, _| {
        assert_concurrent_last_two_space_removal(fixture)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn reclaimed_slug_removal_race_removes_original_space() {
    super::with_postgres(async |fixture| {
        assert_reclaimed_slug_removal_race(fixture).await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn first_join_removal_race_settles_pending_admission() {
    super::with_postgres(async |fixture| {
        assert_first_join_removal_race(fixture).await.unwrap();
    })
    .await;
    super::with_sqlite(async |fixture, _| {
        assert_first_join_removal_race(fixture).await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn withdraw_pending_agent_join_hides_request_and_removes_admission() {
    super::with_postgres(async |fixture| run_cancel_pending_join(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| run_cancel_pending_join(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn sponsor_departure_words_compare_leave_and_removal() {
    super::with_postgres(async |fixture| run_sponsor_departure_words(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| run_sponsor_departure_words(fixture).await.unwrap())
        .await;
}

#[tokio::test]
async fn sponsor_demotion_settles_work_and_keeps_pending_join() {
    super::with_postgres(async |fixture| run_pending_demotion(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| run_pending_demotion(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn removed_agent_join_requests_refuse_access() {
    super::with_postgres(async |fixture| {
        run_removed_join_requests_refuse_access(fixture)
            .await
            .unwrap();
    })
    .await;
    super::with_sqlite(async |fixture, _| {
        run_removed_join_requests_refuse_access(fixture)
            .await
            .unwrap();
    })
    .await;
}
