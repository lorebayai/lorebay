use anyhow::Result;
use lorebay_core::{
    Caller, CreatedTask, NewKnowledgeEntry, NewSpace, PersonRequestContent, PersonRequestSource,
    PersonRequestStatus, TaskState, create_knowledge_entry, create_space_as_owner, create_task,
    plan_task, read_person_request_by_id, remove_agent, submit_person_request,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use uuid::Uuid;

use crate::helpers::{Fixture, SPACE, target, title};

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
