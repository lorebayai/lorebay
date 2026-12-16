use anyhow::{Context, Result};
use lorebay_core::{
    AgentDepartureInput, AgentMembershipEffect, CallTarget, Caller, NewSpace, PersonDetails,
    SpaceRole, TaskChanges, TaskState, TaskTarget, TenantKind, WriteOperation, add_person,
    add_space_member, change_space_member_role, change_task, claim_task, create_space_as_owner,
    create_task, end_agent_work, list_space_members, plan_task, read_task_by_id, remove_agent,
};
use uuid::Uuid;

use crate::helpers::{Fixture, Gates, Pause, next_pid, page, title};

pub(super) async fn check(fixture: &Fixture) -> Result<()> {
    let id = Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &id,
                PersonDetails::new("guardian".into(), "Guardian".into())?,
            )
            .await
        })
        .await?;
    let guardian = Caller {
        person_id: id,
        agent: None,
        agent_sign_in_id: None,
        ..fixture.person.clone()
    };
    for cause in ["agent_removed", "agent_disconnected", "sponsor_viewer"] {
        for reopen in [false, true] {
            race(fixture, &guardian, cause, reopen).await?;
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one departure barrier with planned claim or done reopen and public state readbacks"
)]
async fn race(fixture: &Fixture, guardian: &Caller, cause: &str, reopen: bool) -> Result<()> {
    let space = create_space_as_owner(
        &fixture.state,
        &fixture.person,
        NewSpace::new(format!("Guard {cause} {reopen}"), None)?,
    )
    .await?;
    add_space_member(
        &fixture.state,
        &fixture.person,
        &space.id,
        "guardian",
        SpaceRole::Contributor,
    )
    .await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        &space.id,
        "guardian",
        SpaceRole::Owner,
    )
    .await?;
    let agent = fixture
        .agent_named(&fixture.person, &format!("Guard {cause} {reopen}"))
        .await;
    fixture.join_agent(&agent, &space.id).await;
    let title = title("Membership guarded work");
    let parent = fixture
        .state
        .run_write(async |write| create_task(write, &agent, &space.id, title.clone()).await)
        .await?;
    let task = if reopen {
        parent
    } else {
        fixture
            .state
            .run_write(async |write| {
                plan_task(write, &agent, &space.id, parent.task_id.expose(), title).await
            })
            .await?
    };
    let target = TaskTarget {
        path_space: None,
        task_id: task.task_id.expose(),
    };
    if reopen {
        fixture
            .state
            .run_write(async |write| {
                change_task(
                    write,
                    &agent,
                    target,
                    TaskChanges::builder()
                        .title(None)
                        .state(Some(TaskState::Done))
                        .result(None)
                        .build(),
                )
                .await
            })
            .await?;
    }
    let before =
        read_task_by_id(&fixture.state, &fixture.person, task.task_id.expose(), None).await?;
    let pause = Pause::default();
    let state = fixture.state_with(Gates {
        before_commit: Some(pause.gate()),
        ..Gates::default()
    });
    let person = fixture.person.clone();
    let other_guardian = guardian.clone();
    let caller = agent.clone();
    let space_id = space.id.clone();
    let departure_cause = cause.to_owned();
    let departure = tokio::spawn(async move {
        match departure_cause.as_str() {
            "agent_removed" => {
                remove_agent(&state, &person, &space_id, caller.agent()?, true).await?;
            }
            "sponsor_viewer" => {
                change_space_member_role(
                    &state,
                    &other_guardian,
                    &space_id,
                    "alice",
                    SpaceRole::Viewer,
                )
                .await?;
            }
            _ => {
                state
                    .run_write(async |write| {
                        write
                            .begin_operation(
                                &person,
                                WriteOperation::DisconnectAgent,
                                CallTarget::None,
                            )
                            .await??;
                        end_agent_work(
                            write,
                            &person.tenant_id,
                            &AgentDepartureInput {
                                agent_id: caller.agent()?.into(),
                                space_id: Some(space_id),
                                cause: departure_cause,
                                reason: "disconnected by alice".into(),
                                actor_id: Some(person.person_id.clone()),
                                now: lorebay_types::now_millis()?,
                                membership: AgentMembershipEffect::Remove,
                            },
                        )
                        .await?;
                        write.record(
                            WriteOperation::DisconnectAgent,
                            &person.tenant_id,
                            Vec::new(),
                        );
                        Ok::<_, anyhow::Error>(())
                    })
                    .await?;
            }
        }
        Ok::<_, anyhow::Error>(())
    });
    pause.reached().await;
    let (writer, mut pid) = fixture.state_reporting_pid();
    let id = task.task_id.expose().to_owned();
    let caller = agent.clone();
    let mutation = tokio::spawn(async move {
        writer
            .run_write(async |write| {
                let target = TaskTarget {
                    path_space: None,
                    task_id: &id,
                };
                if reopen {
                    change_task(
                        write,
                        &caller,
                        target,
                        TaskChanges::builder()
                            .title(None)
                            .state(Some(TaskState::Working))
                            .result(None)
                            .build(),
                    )
                    .await
                    .map(|written| written.read)
                } else {
                    claim_task(write, &caller, target).await
                }
            })
            .await
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    pause.release();
    departure.await??;
    let refused = mutation
        .await?
        .err()
        .context("membership departure must refuse the task write")?;
    assert_eq!(
        refused.code(),
        if cause == "sponsor_viewer" {
            "space.permission_required"
        } else {
            "agent.disconnected"
        }
    );
    let after =
        read_task_by_id(&fixture.state, &fixture.person, task.task_id.expose(), None).await?;
    assert_eq!(
        serde_json::to_value(after.task)?,
        serde_json::to_value(before.task)?
    );
    let roster = list_space_members(&fixture.state, guardian, &space.id, page()).await?;
    let agent_row = roster
        .items
        .iter()
        .find(|row| row.agent_id.as_deref() == agent.agent().ok());
    if cause == "sponsor_viewer" {
        assert_eq!(agent_row.map(|row| row.role), Some(SpaceRole::Viewer));
    } else {
        assert!(agent_row.is_none());
    }
    Ok(())
}
