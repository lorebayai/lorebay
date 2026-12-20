use anyhow::Context;
use lorebay_core::{
    Caller, CreatedTask, NewSpace, PersonDetails, Position, SpaceChanges, SpaceMemberFilters,
    SpaceRole, SpaceRoleCapError, SpaceRoleCapInput, SpaceRoleCapResult, TaskState, TenantKind,
    add_person, add_space_member, change_space, change_space_role_cap, create_space, create_task,
    list_space_members, read_events, read_space,
};
use lorebay_problem::PreviewItem;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::events::{WAIT, eventually};
use super::{Fixture, SPACE, page, with_postgres, with_sqlite};

#[tokio::test]
async fn change_space_role_cap_lowers_authorization_and_lifting_restores_it() {
    with_postgres(async |fixture| lowers_and_restores(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| lowers_and_restores(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn change_space_role_cap_answers_preview_when_confirm_is_missing() {
    with_postgres(async |fixture| previews_without_writing(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| previews_without_writing(fixture).await.unwrap()).await;
}

async fn lowers_and_restores(fixture: &Fixture) -> anyhow::Result<()> {
    let admin = space_with_admin(fixture).await?;
    let state = &fixture.state;
    let owner = &fixture.person;
    let before = read_space(state, owner, SPACE).await?;
    let task = fixture.task("Collect field notes").await;
    let review_task = working_in_review(fixture, &admin).await?;
    let capped = set_cap(fixture, Some(SpaceRole::Viewer), true).await?;
    assert_capped_roles(
        &capped,
        [
            (&before.name, SpaceRole::Owner),
            ("Review", SpaceRole::Admin),
        ],
    )?;
    assert_canceled_work(fixture, [(SPACE, &task), ("review", &review_task)]).await?;
    let cap = capped
        .person
        .space_role_cap
        .context("Missing cap after confirmation")?;
    assert_eq!(cap.set_by, "Team policies");

    let Err(denied) = rename_space(fixture).await else {
        anyhow::bail!("A Viewer must be refused a space rename");
    };
    assert_eq!(denied.code(), "access.role_not_allowed");
    let space = read_space(state, owner, SPACE).await?;
    assert_eq!(space.role, SpaceRole::Viewer);
    assert_eq!(space.space_role_cap.as_ref(), Some(&cap));
    let roster =
        list_space_members(state, owner, SPACE, page(), SpaceMemberFilters::default()).await?;
    let entry = roster
        .items
        .iter()
        .find(|row| row.person.id == owner.person_id)
        .context("Missing capped member from the roster")?;
    assert_eq!(entry.role, SpaceRole::Owner);
    assert_eq!(entry.space_role_cap.as_ref(), Some(&cap));
    assert_eq!(roster.counts.by_role.owner, 2);
    assert_eq!(
        read_space(state, &admin, SPACE).await?.role,
        SpaceRole::Owner
    );

    let lifted = set_cap(fixture, None, true).await?;
    assert!(lifted.person.space_role_cap.is_none());
    assert!(lifted.spaces.is_empty());
    assert_eq!(rename_space(fixture).await?.name, "Field research");
    assert_eq!(
        read_space(state, owner, SPACE).await?.role,
        SpaceRole::Owner
    );
    assert_eq!(
        read_space(state, &admin, SPACE).await?.role,
        SpaceRole::Owner
    );
    assert_eq!(
        read_space(state, owner, "review").await?.role,
        SpaceRole::Admin
    );
    assert_cap_events(fixture).await
}

fn assert_capped_roles(
    capped: &SpaceRoleCapResult,
    expected: [(&str, SpaceRole); 2],
) -> anyhow::Result<()> {
    assert_eq!(capped.spaces.len(), expected.len());
    for (name, role) in expected {
        let space = capped
            .spaces
            .iter()
            .find(|space| space.space_name == name)
            .context("Missing lowered space")?;
        assert_eq!(space.role, role);
        assert_eq!(space.capped, SpaceRole::Viewer);
    }
    Ok(())
}

async fn working_in_review(fixture: &Fixture, owner: &Caller) -> anyhow::Result<CreatedTask> {
    let state = &fixture.state;
    state
        .run_write(async |write| {
            create_space(write, owner, NewSpace::new("Review".into(), None)?).await
        })
        .await?;
    add_space_member(state, owner, "review", "alice", SpaceRole::Admin).await?;
    fixture.join_agent(&fixture.agent, "review").await;
    let title = "Review field notes".to_owned().try_into()?;
    Ok(state
        .run_write(async |write| create_task(write, &fixture.agent, "review", title).await)
        .await?)
}

async fn assert_canceled_work(
    fixture: &Fixture,
    tasks: [(&str, &CreatedTask); 2],
) -> anyhow::Result<()> {
    let person = &fixture.person;
    for (space, task) in tasks {
        let task = fixture.read_in_space(space, task).await.task;
        let space = read_space(&fixture.state, person, space).await?;
        let reason = format!("alice became a Viewer of {}", space.name);
        assert_eq!(task.state, TaskState::Canceled);
        assert_eq!(task.state_reason.as_deref(), Some(reason.as_str()));
    }
    Ok(())
}

async fn previews_without_writing(fixture: &Fixture) -> anyhow::Result<()> {
    let admin = space_with_admin(fixture).await?;
    let state = &fixture.state;
    let owner = &fixture.person;
    let space = read_space(state, owner, SPACE).await?;
    let Err(error) = set_cap(fixture, Some(SpaceRole::Viewer), false).await else {
        anyhow::bail!("A cap requires confirmation");
    };
    let problem = error.problem().context("Missing confirmation problem")?;
    assert_eq!(problem.code.code, "validation.failed");
    assert_eq!(problem.code.status, 422);
    assert_eq!(problem.code.exit_code, 2);
    assert_eq!(problem.errors[0].field, "confirm");
    assert_eq!(problem.errors[0].code, "required");
    let preview = problem.preview.context("Missing confirmation preview")?;
    let Some(PreviewItem::Record(record)) = preview.first() else {
        anyhow::bail!("Expected a space in the confirmation preview");
    };
    assert_eq!(record["kind"], "space");
    assert_eq!(record["space_id"], space.id);
    assert_eq!(record["space_name"], space.name);
    assert_eq!(record["from"], "owner");
    assert_eq!(record["to"], "viewer");
    assert_eq!(
        record["new_owners"],
        json!([{"id": admin.person_id, "username": "bob", "name": "Bob Lange"}])
    );
    let unchanged = read_space(state, owner, SPACE).await?;
    assert_eq!(unchanged.role, SpaceRole::Owner);
    assert!(unchanged.space_role_cap.is_none());
    assert_eq!(
        read_space(state, &admin, SPACE).await?.role,
        SpaceRole::Admin
    );
    Ok(())
}

async fn space_with_admin(fixture: &Fixture) -> anyhow::Result<Caller> {
    fixture.space().await;
    let owner = &fixture.person;
    let person_id = Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &owner.tenant_id,
                TenantKind::Org,
                &person_id,
                PersonDetails::new("bob".into(), "Bob Lange".into())?,
            )
            .await
        })
        .await?;
    add_space_member(&fixture.state, owner, SPACE, "bob", SpaceRole::Admin).await?;
    Ok(Caller {
        person_id,
        ..owner.clone()
    })
}

async fn set_cap(
    fixture: &Fixture,
    role: Option<SpaceRole>,
    confirm: bool,
) -> Result<SpaceRoleCapResult, SpaceRoleCapError> {
    let owner = &fixture.person;
    fixture
        .state
        .run_write(async |write| {
            change_space_role_cap(
                write,
                &owner.tenant_id,
                TenantKind::Org,
                &owner.person_id,
                SpaceRoleCapInput::new(role, " Team policies ")?,
                confirm,
            )
            .await
        })
        .await
}

async fn rename_space(fixture: &Fixture) -> Result<lorebay_core::Space, lorebay_core::SpaceError> {
    fixture
        .state
        .run_write(async |write| {
            change_space(
                write,
                &fixture.person,
                SPACE,
                SpaceChanges::new(Some("Field research".to_owned()), None, None, None, None)?,
            )
            .await
        })
        .await
}

async fn assert_cap_events(fixture: &Fixture) -> anyhow::Result<()> {
    let kind = "person.space_role_cap_changed";
    assert!(
        eventually(WAIT, async || {
            read_events(&fixture.database, Position::START, 1_000)
                .await
                .is_ok_and(|events| events.iter().filter(|event| event.kind == kind).count() == 2)
        })
        .await,
        "both transactions reached the committed event stream"
    );
    let events = read_events(&fixture.database, Position::START, 1_000).await?;
    let caps: Vec<_> = events.iter().filter(|event| event.kind == kind).collect();
    let cap = json!({"role": "viewer", "set_by": "Team policies"});
    assert_eq!(caps[0].metadata["before"]["space_role_cap"], Value::Null);
    assert_eq!(caps[0].metadata["after"]["space_role_cap"], cap);
    assert_eq!(caps[1].metadata["before"]["space_role_cap"], cap);
    assert_eq!(caps[1].metadata["after"]["space_role_cap"], Value::Null);
    Ok(())
}
