use anyhow::Context;
use lorebay_core::restore_space;
use lorebay_core::{
    Caller, CreatedTask, NewSpace, OrgRole, PageOptions, PeopleListOptions, PersonDetails,
    Position, RemovalConfirmation, SpaceChanges, SpaceMemberFilters, SpaceMemberKind, SpaceRole,
    SpaceRoleCapError, SpaceRoleCapInput, SpaceRoleCapResult, SpaceRoleCaps, TaskState, TenantKind,
    add_person, add_space_member, change_agent_member_role, change_space, change_space_role_cap,
    create_space, create_task, list_directory_people, list_space_members, read_events, read_space,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::events::{WAIT, eventually};
use super::super::isolation::other_tenant;
use super::{Fixture, SPACE, page, with_postgres, with_sqlite};
use crate::helpers;

#[tokio::test]
async fn change_space_role_cap_lowers_authorization_and_lifting_restores_it() {
    with_postgres(async |fixture| lowers_and_restores(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| lowers_and_restores(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_space_members_counts_and_filters_by_capped_role_across_pages() {
    with_postgres(async |fixture| counts_capped_roles(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| counts_capped_roles(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_directory_people_gives_org_admin_and_their_agent_every_cap() {
    with_postgres(async |fixture| admin_sees_caps(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| admin_sees_caps(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_directory_people_refuses_a_named_space_the_caller_cannot_see() {
    with_postgres(async |fixture| hides_from_outsider(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| hides_from_outsider(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_directory_people_gives_agent_caps_only_within_its_spaces() {
    with_postgres(async |fixture| bounds_agent(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| bounds_agent(fixture).await.unwrap()).await;
}

async fn admin_sees_caps(fixture: &Fixture) -> anyhow::Result<()> {
    capped_bob(fixture).await?;
    for caller in [&fixture.person, &fixture.agent] {
        let admin = Caller {
            org_role: Some(OrgRole::Admin),
            ..caller.clone()
        };
        assert_eq!(seen_caps(fixture, &admin, None).await?, bob_only());
    }
    Ok(())
}

async fn hides_from_outsider(fixture: &Fixture) -> anyhow::Result<()> {
    capped_bob(fixture).await?;
    let person_id = member(fixture, "cara", "Cara Diaz", SpaceRole::Viewer).await?;
    let cara = Caller {
        person_id,
        ..fixture.person.clone()
    };
    space_of(fixture, &cara, "Review").await?;
    let open = seen_caps(fixture, &fixture.person, Some("review")).await?;
    assert_eq!(open, None);
    let missing = seen_caps(fixture, &fixture.person, Some("nowhere")).await;
    assert!(missing.is_err());
    let team = read_space(&fixture.state, &fixture.person, SPACE).await?.id;
    let other_org = other_tenant(fixture).await;
    assert!(seen_caps(fixture, &other_org, Some(&team)).await.is_err());
    Ok(())
}

async fn bounds_agent(fixture: &Fixture) -> anyhow::Result<()> {
    let bob = capped_bob(fixture).await?;
    space_of(fixture, &fixture.person, "Review").await?;
    let agent = &fixture.agent;
    assert_eq!(seen_caps(fixture, agent, Some(SPACE)).await?, bob_only());
    assert!(seen_caps(fixture, agent, Some("review")).await.is_err());
    let bobs = fixture.agent_named(&bob, "notes").await;
    assert_eq!(seen_caps(fixture, &bobs, Some(SPACE)).await?, None);
    Ok(())
}

/// The fixture's person owns the space, where Bob is capped to read-only.
async fn capped_bob(fixture: &Fixture) -> anyhow::Result<Caller> {
    fixture.space().await;
    let person_id = member(fixture, "bob", "Bob Lange", SpaceRole::Admin).await?;
    set_cap_on(fixture, &person_id, Some(SpaceRole::Viewer), true).await?;
    Ok(Caller {
        person_id,
        ..fixture.person.clone()
    })
}

async fn space_of(fixture: &Fixture, owner: &Caller, name: &str) -> anyhow::Result<()> {
    let space = NewSpace::new(name.into(), None)?;
    fixture
        .state
        .run_write(async |write| create_space(write, owner, space.clone()).await)
        .await?;
    Ok(())
}

fn bob_only() -> Option<Vec<String>> {
    Some(vec!["bob".to_owned()])
}

/// The capped usernames the directory shows this caller, or `None` where it hides caps.
async fn seen_caps(
    fixture: &Fixture,
    caller: &Caller,
    space: Option<&str>,
) -> anyhow::Result<Option<Vec<String>>> {
    let options = PeopleListOptions::builder()
        .space(space.map(str::to_owned))
        .page(page())
        .build();
    let listed = list_directory_people(&fixture.state, caller, options).await?;
    let capped: Vec<_> = listed
        .items
        .into_iter()
        .filter(|item| item.person.space_role_cap.is_some())
        .map(|item| item.person.username)
        .collect();
    if listed.space_role_caps == SpaceRoleCaps::Shown {
        return Ok(Some(capped));
    }
    assert!(capped.is_empty(), "{capped:?}");
    Ok(None)
}

async fn counts_capped_roles(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    for (username, name, own, cap) in [
        ("bob", "Bob Lange", SpaceRole::Admin, SpaceRole::Viewer),
        (
            "cara",
            "Cara Diaz",
            SpaceRole::Admin,
            SpaceRole::Contributor,
        ),
        ("dan", "Dan Osei", SpaceRole::Viewer, SpaceRole::Contributor),
    ] {
        let person = member(fixture, username, name, own).await?;
        set_cap_on(fixture, &person, Some(cap), true).await?;
    }

    let all = SpaceMemberFilters::default();
    let roster = list_space_members(&fixture.state, &fixture.person, SPACE, page(), all).await?;
    let by_role = roster.counts.by_role;
    assert_eq!(
        (
            by_role.owner,
            by_role.admin,
            by_role.contributor,
            by_role.viewer
        ),
        (1, 0, 1, 2)
    );
    assert_eq!(pages_of(fixture, SpaceRole::Viewer).await?, ["bob", "dan"]);
    assert_eq!(pages_of(fixture, SpaceRole::Contributor).await?, ["cara"]);
    assert!(pages_of(fixture, SpaceRole::Admin).await?.is_empty());
    Ok(())
}

/// The usernames a role filter lists, one person to a page.
async fn pages_of(fixture: &Fixture, role: SpaceRole) -> anyhow::Result<Vec<String>> {
    let filters = SpaceMemberFilters {
        role: Some(role),
        kind: Some(SpaceMemberKind::Person),
        ..Default::default()
    };
    let mut names = Vec::new();
    let mut cursor = None;
    loop {
        let options = PageOptions {
            page_size: 1,
            cursor,
        };
        let caller = &fixture.person;
        let listed =
            list_space_members(&fixture.state, caller, SPACE, options, filters.clone()).await?;
        names.extend(listed.items.into_iter().map(|row| row.person.username));
        cursor = listed.next_cursor;
        if cursor.is_none() {
            return Ok(names);
        }
    }
}

async fn lowers_and_restores(fixture: &Fixture) -> anyhow::Result<()> {
    let admin = space_with_admin(fixture).await?;
    let state = &fixture.state;
    let owner = &fixture.person;
    let before = read_space(state, owner, SPACE).await?;
    let task = fixture.task("Collect field notes").await;
    let review_task = working_in_review(fixture, &admin).await?;
    assert_reader_preview(fixture, &task.key).await?;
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

async fn assert_reader_preview(fixture: &Fixture, task_key: &str) -> anyhow::Result<()> {
    let reader = Caller {
        person_id: member(fixture, "cara", "Cara Diaz", SpaceRole::Viewer).await?,
        ..fixture.person.clone()
    };
    let error = fixture
        .state
        .run_write(async |write| {
            change_space_role_cap(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &fixture.person.person_id,
                Some(&reader),
                SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Team policies")?,
                RemovalConfirmation::Preview,
            )
            .await
        })
        .await
        .err()
        .context("expected a cap preview")?;
    let SpaceRoleCapError::Preview(preview) = &error else {
        anyhow::bail!("expected a cap preview, got {error:?}");
    };
    let reader_confirmation = preview.confirmation.clone();
    let items = error
        .problem()
        .and_then(|problem| problem.preview)
        .context("preview")?;
    let items: Vec<_> = items
        .into_iter()
        .filter_map(|item| match item {
            lorebay_problem::PreviewItem::Record(record) => Some(json!(record)),
            _ => None,
        })
        .collect();
    let space_id = read_space(&fixture.state, &fixture.person, SPACE).await?.id;
    let agent = items
        .iter()
        .find(|item| item["kind"] == "agent" && item["space_id"] == space_id)
        .context("main space agent")?;
    assert_eq!(agent["canceled_tasks"][0]["key"], task_key);
    assert_eq!(agent["canceled_tasks"][0]["title"], "Collect field notes");
    let review_id = read_space(&fixture.state, &fixture.person, "review")
        .await?
        .id;
    let hidden = items
        .iter()
        .find(|item| item["kind"] == "agent" && item["space_id"] == review_id)
        .context("Review agent")?;
    assert_eq!(hidden["canceled_tasks"], json!([]));
    assert_eq!(hidden["tasks_canceled"], 1);

    let mismatched_none = fixture
        .state
        .run_write(async |write| {
            change_space_role_cap(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &fixture.person.person_id,
                None,
                SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Team policies")?,
                RemovalConfirmation::Confirmed(reader_confirmation),
            )
            .await
        })
        .await;
    assert!(
        matches!(mismatched_none, Err(SpaceRoleCapError::PreviewChanged(_))),
        "confirming a reader preview without the reader must refuse: {mismatched_none:?}"
    );

    let Err(SpaceRoleCapError::Preview(none_preview)) = fixture
        .state
        .run_write(async |write| {
            change_space_role_cap(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &fixture.person.person_id,
                None,
                SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Team policies")?,
                RemovalConfirmation::Preview,
            )
            .await
        })
        .await
    else {
        anyhow::bail!("expected a cap preview without reader");
    };
    let mismatched_reader = fixture
        .state
        .run_write(async |write| {
            change_space_role_cap(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &fixture.person.person_id,
                Some(&reader),
                SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Team policies")?,
                RemovalConfirmation::Confirmed(none_preview.confirmation),
            )
            .await
        })
        .await;
    assert!(
        matches!(mismatched_reader, Err(SpaceRoleCapError::PreviewChanged(_))),
        "confirming a no-reader preview with a reader must refuse: {mismatched_reader:?}"
    );
    Ok(())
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
    let title: lorebay_core::TaskTitle = "Review field notes".to_owned().try_into()?;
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

async fn space_with_admin(fixture: &Fixture) -> anyhow::Result<Caller> {
    fixture.space().await;
    let person_id = member(fixture, "bob", "Bob Lange", SpaceRole::Admin).await?;
    Ok(Caller {
        person_id,
        ..fixture.person.clone()
    })
}

/// Adds a person to the org and the space, and returns their ID.
async fn member(
    fixture: &Fixture,
    username: &str,
    name: &str,
    role: SpaceRole,
) -> anyhow::Result<String> {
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
                PersonDetails::new(username.into(), name.into())?,
            )
            .await
        })
        .await?;
    add_space_member(&fixture.state, owner, SPACE, username, role).await?;
    Ok(person_id)
}

async fn set_cap(
    fixture: &Fixture,
    role: Option<SpaceRole>,
    confirm: bool,
) -> Result<SpaceRoleCapResult, SpaceRoleCapError> {
    set_cap_on(fixture, &fixture.person.person_id, role, confirm).await
}

async fn set_cap_on(
    fixture: &Fixture,
    person: &str,
    role: Option<SpaceRole>,
    confirm: bool,
) -> Result<SpaceRoleCapResult, SpaceRoleCapError> {
    let tenant = &fixture.person.tenant_id;
    let input = SpaceRoleCapInput::new(role, " Team policies ")?;
    if confirm {
        helpers::confirm_change_space_role_cap(
            &fixture.state,
            (tenant, TenantKind::Org, person),
            None,
            input,
        )
        .await
    } else {
        fixture
            .state
            .run_write(async |write| {
                change_space_role_cap(
                    write,
                    tenant,
                    TenantKind::Org,
                    person,
                    None,
                    input,
                    RemovalConfirmation::Preview,
                )
                .await
            })
            .await
    }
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

#[tokio::test]
async fn change_space_role_cap_updates_archived_memberships() {
    with_postgres(async |fixture| assert_capped_archived_owner(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_capped_archived_owner(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn change_space_role_cap_preview_lists_restored_roles_and_agents_when_lifted() {
    with_postgres(async |fixture| preview_lift_restores(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| preview_lift_restores(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn change_space_role_cap_preview_lists_no_agents_when_lifted_from_contributor() {
    with_postgres(async |fixture| preview_lift_from_contributor(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| preview_lift_from_contributor(fixture).await.unwrap()).await;
}

async fn preview_lift_restores(fixture: &Fixture) -> anyhow::Result<()> {
    let bob = space_with_admin(fixture).await?;
    let (state, owner) = (&fixture.state, &fixture.person);
    let team = read_space(state, owner, SPACE).await?;
    fixture.agent_named(owner, "reader").await;
    change_agent_member_role(state, owner, SPACE, "reader", "alice", SpaceRole::Viewer).await?;
    space_of(fixture, &bob, "Review").await?;
    add_space_member(state, &bob, "review", "alice", SpaceRole::Admin).await?;
    space_of(fixture, &bob, "Notes").await?;
    add_space_member(state, &bob, "notes", "alice", SpaceRole::Viewer).await?;
    set_cap(fixture, Some(SpaceRole::Viewer), true).await?;

    let Err(error) = set_cap(fixture, None, false).await else {
        anyhow::bail!("expected a preview when lifting the cap");
    };
    let SpaceRoleCapError::Preview(preview) = &error else {
        anyhow::bail!("expected a cap preview, got {error:?}");
    };
    assert_eq!(preview.spaces.len(), 2);
    let team_preview = preview
        .spaces
        .iter()
        .find(|space| space.space_id == team.id)
        .context("missing restored team space")?;
    assert_restored_team(team_preview, fixture)?;
    let review = preview
        .spaces
        .iter()
        .find(|space| space.space_name == "Review")
        .context("missing Review space")?;
    assert_eq!(
        (review.from, review.to),
        (SpaceRole::Viewer, SpaceRole::Admin)
    );
    assert!(review.agents.is_empty());
    assert_rendered_lift(&error, &team.id, fixture)
}

fn assert_restored_team(
    space: &lorebay_core::CappedSpacePreview,
    fixture: &Fixture,
) -> anyhow::Result<()> {
    let expected = fixture.agent.agent.as_ref().context("missing agent")?;
    assert_eq!(
        (space.from, space.to),
        (SpaceRole::Viewer, SpaceRole::Owner)
    );
    assert!(space.new_owners.is_empty() && space.goals.is_empty() && space.requests.is_empty());
    assert_eq!(space.agents.len(), 1);
    let agent = &space.agents[0];
    assert_eq!(agent.agent_id, expected.id);
    assert_eq!(agent.agent_name, expected.name);
    let counts = (
        agent.tasks_canceled,
        agent.planned_tasks_returned,
        agent.requests_withdrawn,
        agent.goals_released,
    );
    assert_eq!(counts, (0, 0, 0, 0));
    Ok(())
}

fn assert_rendered_lift(
    error: &SpaceRoleCapError,
    team_id: &str,
    fixture: &Fixture,
) -> anyhow::Result<()> {
    use lorebay_problem::PreviewItem;
    let agent_id = &fixture.agent.agent.as_ref().context("missing agent")?.id;
    let items = error
        .problem()
        .and_then(|problem| problem.preview)
        .context("missing rendered preview")?;
    let has = |kind: &str, key: &str, expected: &str| {
        items.iter().any(|item| match item {
            PreviewItem::Record(map) => {
                map.get("kind") == Some(&json!(kind))
                    && map.get("space_id") == Some(&json!(team_id))
                    && map.get(key) == Some(&json!(expected))
            }
            _ => false,
        })
    };
    assert!(has("space", "to", "owner"));
    assert!(has("agent", "agent_id", agent_id));
    Ok(())
}

async fn preview_lift_from_contributor(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    set_cap(fixture, Some(SpaceRole::Contributor), true).await?;
    let Err(SpaceRoleCapError::Preview(preview)) = set_cap(fixture, None, false).await else {
        anyhow::bail!("expected a preview when lifting a Contributor cap");
    };
    assert_eq!(preview.spaces.len(), 1);
    let space = &preview.spaces[0];
    assert_eq!(
        (space.from, space.to),
        (SpaceRole::Contributor, SpaceRole::Owner)
    );
    assert!(space.agents.is_empty());
    Ok(())
}

async fn assert_capped_archived_owner(fixture: &Fixture) -> anyhow::Result<()> {
    space_with_admin(fixture).await?;
    let state = &fixture.state;
    let owner = &fixture.person;
    helpers::archive_space_confirmed(state, owner, SPACE).await?;
    set_cap(fixture, Some(SpaceRole::Viewer), true).await?;
    assert_eq!(
        read_space(state, owner, SPACE).await?.role,
        SpaceRole::Viewer
    );

    let denied = restore_space(state, owner, SPACE)
        .await
        .err()
        .context("expected a capped owner to be refused restoration")?;
    assert_eq!(denied.code(), "access.role_not_allowed");
    Ok(())
}
