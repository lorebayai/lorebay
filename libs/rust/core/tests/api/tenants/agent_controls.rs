use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_core::{
    AgentIdentity, Caller, CreatedTask, NewKnowledgeEntry, NewSpace, PersonDetails,
    PersonRequestContent, PersonRequestSource, PersonRequestStatus, SpaceChanges, SpaceRole,
    TaskState, TenantKind, add_person, add_space_member, change_space, change_space_member_role,
    create_knowledge_entry, create_space_as_owner, create_task, decide_agent_join, plan_task,
    read_agent_admissions, read_person_request_by_id, remove_agent, submit_person_request,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use tokio::time::sleep;
use uuid::Uuid;

use crate::helpers::{Fixture, Gates, Pause, SPACE, page, target, title};

#[expect(
    clippy::too_many_lines,
    reason = "one scoped preview, work withdrawal and repeated removal scenario"
)]
pub(super) async fn check(fixture: &Fixture) -> Result<()> {
    let state = &fixture.state;
    let agent = fixture.agent.agent()?;
    let working = fixture.task("Work to cancel").await;
    let waiting = fixture.task("Waiting for a decision").await;
    let request = state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::WaitingTask(target(&waiting)),
                PersonRequestContent::Create(NewKnowledgeEntry::new(
                    "pending-guide".into(),
                    None,
                    "Summary".into(),
                    "Content".into(),
                )?),
            )
            .await
        })
        .await?;
    let taskless = state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create(NewKnowledgeEntry::new(
                    "pending-space-guide".into(),
                    None,
                    "Space summary".into(),
                    "Space content".into(),
                )?),
            )
            .await
        })
        .await?;
    let planned = held_plan(fixture).await?;
    let peer = fixture.agent_named(&fixture.person, "Other agent").await;
    let unrelated = new_work(fixture, &peer, SPACE, "Other agent work").await?;
    let other = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Other control space".into(), "Unaffected work".into(), None)?,
    )
    .await?;
    fixture.join_agent(&fixture.agent, &other.slug).await;
    let other_work = new_work(fixture, &fixture.agent, &other.slug, "Other space work").await?;
    let before = serde_json::to_value(fixture.read(&working).await.task)?;
    let peer_before = serde_json::to_value(fixture.read(&unrelated).await.task)?;
    let other_before =
        serde_json::to_value(fixture.read_in_space(&other.slug, &other_work).await.task)?;
    let preview = remove_agent(state, &fixture.person, SPACE, agent, false).await?;
    assert_eq!(preview.outcome, "preview");
    assert_eq!(
        (
            preview.effects.spaces,
            preview.effects.working_tasks,
            preview.effects.planned_assignments,
            preview.effects.requests
        ),
        (1, 2, 1, 2)
    );
    assert_eq!(
        serde_json::to_value(fixture.read(&working).await.task)?,
        before
    );
    let (unchanged, _) =
        read_person_request_by_id(state, &fixture.person, &request.person_request.details.id)
            .await?;
    assert_eq!(unchanged.details.status, PersonRequestStatus::Pending);
    let removed = remove_agent(state, &fixture.person, SPACE, agent, true).await?;
    assert_eq!(removed.outcome, "done");
    assert_eq!(removed.effects.working_tasks, 2);
    for task in [&working, &waiting] {
        let task = fixture.read(task).await.task;
        assert_eq!(task.state, TaskState::Canceled);
        assert_eq!(task.state_reason.as_deref(), Some("agent_removed"));
        assert!(task.holder.is_none());
        assert_eq!(task.state_changed_by.as_deref(), Some("alice"));
    }
    let (withdrawn, _) =
        read_person_request_by_id(state, &fixture.person, &request.person_request.details.id)
            .await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(withdrawn.details.cause.as_deref(), Some("agent_removed"));
    assert!(withdrawn.details.waits_on.is_none());
    assert!(withdrawn.decided_at.is_some());
    let (withdrawn, _) =
        read_person_request_by_id(state, &fixture.person, &taskless.person_request.details.id)
            .await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(withdrawn.details.cause.as_deref(), Some("agent_removed"));
    assert!(withdrawn.details.waits_on.is_none());
    assert!(withdrawn.decided_at.is_some());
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
    let planned = fixture.read(&planned).await.task;
    assert_eq!(planned.state, TaskState::Planned);
    assert!(planned.holder.is_none());
    assert!(planned.agent_name.is_none());
    assert_eq!(planned.planner_agent_id.as_deref(), Some(agent));
    assert_eq!(
        serde_json::to_value(fixture.read(&unrelated).await.task)?,
        peer_before
    );
    assert_eq!(
        serde_json::to_value(fixture.read_in_space(&other.slug, &other_work).await.task)?,
        other_before
    );
    let again = remove_agent(state, &fixture.person, SPACE, agent, true).await?;
    assert_eq!(
        serde_json::to_value(again.effects)?,
        serde_json::json!({"spaces":0,"working_tasks":0,"planned_assignments":0,"requests":0})
    );
    assert_departure_once(fixture, &other.slug).await?;
    assert_concurrent_last_two_space_removal(fixture).await?;
    assert_sponsor_departure_words(fixture).await?;
    fixture.join_agent(&peer, SPACE).await;
    pending_join_survives_demotion(fixture, &peer).await?;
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

async fn held_plan(fixture: &Fixture) -> Result<CreatedTask> {
    let planned = fixture
        .state
        .run_write(async |write| {
            plan_task(
                write,
                &fixture.agent,
                SPACE,
                title("Held planned assignment"),
            )
            .await
        })
        .await?;
    let agent = Uuid::parse_str(fixture.agent.agent()?)?;
    // The planning API creates unassigned work; configure the required stored assignment.
    fixture
        .database
        .execute(
            &Query::update()
                .table(Alias::new("space_task"))
                .value(Alias::new("agent_id"), agent)
                .and_where(Expr::col(Alias::new("title")).eq("Held planned assignment"))
                .to_owned(),
        )
        .await?;
    Ok(planned)
}

#[expect(
    clippy::too_many_lines,
    reason = "one demotion preserves pending admission while withdrawing taskless work"
)]
async fn pending_join_survives_demotion(fixture: &Fixture, peer: &Caller) -> Result<()> {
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
    state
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
                PersonRequestContent::Create(NewKnowledgeEntry::new(
                    "demotion-guide".into(),
                    None,
                    "Summary".into(),
                    "Content".into(),
                )?),
            )
            .await
        })
        .await?;
    change_space_member_role(state, &bob, SPACE, "alice", SpaceRole::Viewer).await?;
    let (parent, _) = read_person_request_by_id(state, &bob, &request).await?;
    assert_eq!(parent.details.status, PersonRequestStatus::Pending);
    let approved = decide_agent_join(state, &bob, &request, true).await?;
    assert_eq!(approved.state, "active");
    let (withdrawn, _) =
        read_person_request_by_id(state, &bob, &taskless.person_request.details.id).await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        withdrawn.details.cause.as_deref(),
        Some("sponsor_role_changed")
    );
    state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &bob,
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
async fn assert_departure_once(fixture: &Fixture, last_space: &str) -> Result<()> {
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
        lorebay_core::list_spaces(state, &fixture.agent, page()),
        lorebay_core::list_spaces(state, &fixture.agent, page())
    );
    let mut codes = [a.unwrap_err().code(), b.unwrap_err().code()];
    codes.sort();
    assert_eq!(codes, ["agent.disconnected", "agent.no_space"]);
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
            NewSpace::from_mcp("Unavailable".into(), None)?
        )
        .await,
        Err(lorebay_core::SpaceError::FeatureUnsupported)
    ));
    let created = lorebay_core::create_space_for_agent(
        state,
        &fixture.agent,
        NewSpace::from_mcp("Agent-owned work".into(), None)?,
    )
    .await?;
    assert_eq!(created.space.role, lorebay_core::SpaceRole::Contributor);
    assert!(created.short_link.is_none());
    assert_eq!(
        lorebay_core::read_space(state, &fixture.person, &created.space.id)
            .await?
            .role,
        lorebay_core::SpaceRole::Owner
    );
    assert_eq!(
        lorebay_core::list_spaces(state, &fixture.agent, page())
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
async fn assert_sponsor_departure_words(fixture: &Fixture) -> Result<()> {
    let state = &fixture.state;
    let observer = super::history_observer(fixture, state).await?;
    for (actor, verb) in [(&fixture.person, "left"), (&observer, "was removed from")] {
        let agent = fixture.agent_named(&fixture.person, verb).await;
        fixture.join_agent(&fixture.agent, SPACE).await;
        lorebay_core::remove_space_member(state, actor, SPACE, "alice").await?;
        let error = lorebay_core::list_spaces(
            state,
            &agent,
            lorebay_core::PageOptions::builder()
                .page_size(25_u64)
                .cursor(None)
                .build(),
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
        assert!(sentence.contains("an owner or admin of Team can add alice back."));
        assert!(!sentence.contains("Server admin"));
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
                .contains(&format!("alice {verb} Team."))
        );
        lorebay_core::add_space_member(
            state,
            &observer,
            SPACE,
            "alice",
            lorebay_core::SpaceRole::Contributor,
        )
        .await?;
        lorebay_core::change_space_member_role(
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
    lorebay_core::remove_space_member(state, &fixture.person, SPACE, &observer_person.username)
        .await?;
    Ok(())
}

async fn assert_concurrent_last_two_space_removal(fixture: &Fixture) -> Result<()> {
    let state = &fixture.state;
    let first_space = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Race A".into(), "First race space".into(), None)?,
    )
    .await?;
    let second_space = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Race B".into(), "Second race space".into(), None)?,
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
    let other = state.clone();
    let actor_b = fixture.person.clone();
    let agent_id_b = agent.agent()?.to_owned();
    let slug_b = second_space.slug.clone();
    let removing_b =
        tokio::spawn(
            async move { remove_agent(&other, &actor_b, &slug_b, &agent_id_b, true).await },
        );
    sleep(Duration::from_millis(150)).await;
    held.release();
    removing_a.await??;
    removing_b.await??;
    let first = lorebay_core::list_spaces(state, &agent, page())
        .await
        .err()
        .context("expected departure refusal")?;
    assert_eq!(first.code(), "agent.disconnected");
    let second = lorebay_core::list_spaces(state, &agent, page())
        .await
        .err()
        .context("expected no-space refusal")?;
    assert_eq!(second.code(), "agent.no_space");
    Ok(())
}
