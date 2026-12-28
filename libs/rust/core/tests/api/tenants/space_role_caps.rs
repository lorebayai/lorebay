use std::sync::Arc;

use anyhow::Context;
use lorebay_core::{
    AgentIdentity, Caller, CreatedTask, Event, NewSpace, OrgRole, PageOptions, PeopleListOptions,
    PersonDetails, Position, RemovalConfirmation, SpaceAccessError, SpaceChanges,
    SpaceMemberFilters, SpaceMemberKind, SpaceRole, SpaceRoleCapError, SpaceRoleCapInput,
    SpaceRoleCapResult, SpaceRoleCaps, TaskState, TenantKind, add_person, add_space_member,
    archive_space, change_person, change_space, change_space_role_cap, create_space, create_task,
    list_directory_people, list_space_members, read_events, read_space, remove_space_member,
    restore_space,
};
use lorebay_problem::PreviewItem;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::events::{WAIT, eventually};
use super::super::helpers::{Gates, RefuseRead, change_space_member_role, title, wait_for_events};
use super::super::isolation::other_tenant;
use super::{Fixture, SPACE, page, with_postgres, with_sqlite};

#[tokio::test]
async fn change_space_role_cap_lowers_authorization_and_lifting_restores_it() {
    with_postgres(async |fixture| lowers_and_restores(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| lowers_and_restores(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn change_space_member_role_tells_a_capped_viewer_nothing_new() {
    with_postgres(async |fixture| capped_viewer_told_once(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| capped_viewer_told_once(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn create_task_keeps_generic_refusal_for_capped_viewer_agent() {
    with_postgres(async |fixture| assert_capped_agent_refusal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_capped_agent_refusal(fixture).await.unwrap()).await;
}

async fn assert_capped_agent_refusal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = Caller {
        person_id: member(fixture, "bob", "Bob Lange", SpaceRole::Contributor).await?,
        ..fixture.person.clone()
    };
    let agent = fixture.agent_named(&bob, "Bob helper").await;
    set_cap_on(fixture, bob.person_id(), Some(SpaceRole::Viewer), true).await?;
    let Err(error) = fixture
        .state
        .run_write(async |write| create_task(write, &agent, SPACE, title("Field notes")).await)
        .await
    else {
        anyhow::bail!("A capped Viewer cannot start work");
    };
    let generic = SpaceAccessError::PermissionRequired;
    assert_eq!(error.code(), generic.code());
    assert_eq!(error.to_string(), generic.to_string());
    Ok(())
}

#[tokio::test]
async fn change_space_role_cap_answers_preview_when_confirm_is_missing() {
    with_postgres(async |fixture| previews_without_writing(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| previews_without_writing(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn change_space_role_cap_updates_archived_memberships() {
    with_postgres(async |fixture| caps_archived_memberships(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| caps_archived_memberships(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_space_members_counts_and_filters_by_capped_role_across_pages() {
    with_postgres(async |fixture| counts_capped_roles(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| counts_capped_roles(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_space_members_filters_former_member_by_cap_set_after_they_left() {
    with_postgres(async |fixture| filters_former_member(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| filters_former_member(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_directory_people_gives_org_admin_and_their_agent_every_cap() {
    with_postgres(async |fixture| admin_sees_caps(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| admin_sees_caps(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_directory_people_gives_caps_to_owner_naming_their_space() {
    with_postgres(async |fixture| owner_sees_caps(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| owner_sees_caps(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_directory_people_refuses_a_named_space_the_caller_cannot_see() {
    with_postgres(async |fixture| hides_from_outsider(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| hides_from_outsider(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_directory_people_hides_caps_from_member_who_may_not_add() {
    with_postgres(async |fixture| hides_from_member(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| hides_from_member(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_directory_people_gives_agent_caps_only_within_its_spaces() {
    with_postgres(async |fixture| bounds_agent(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| bounds_agent(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_directory_people_hides_caps_when_host_refuses_agent_in_space() {
    with_postgres(async |fixture| host_refuses_agent(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| host_refuses_agent(fixture).await.unwrap()).await;
}

async fn host_refuses_agent(fixture: &Fixture) -> anyhow::Result<()> {
    capped_bob(fixture).await?;
    let team = read_space(&fixture.state, &fixture.person, SPACE).await?.id;
    let state = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "list_people",
            space_id: Some(team),
        })),
        ..Gates::default()
    });
    let options = PeopleListOptions::builder()
        .space(Some(SPACE.to_owned()))
        .page(page())
        .build();
    for (caller, caps) in [
        (&fixture.person, SpaceRoleCaps::Shown),
        (&fixture.agent, SpaceRoleCaps::Hidden),
    ] {
        let listed = list_directory_people(&state, caller, options.clone()).await?;
        assert_eq!(listed.space_role_caps, caps);
    }
    Ok(())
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

async fn owner_sees_caps(fixture: &Fixture) -> anyhow::Result<()> {
    capped_bob(fixture).await?;
    let owner = &fixture.person;
    let id = read_space(&fixture.state, owner, SPACE).await?.id;
    for space in [SPACE, id.as_str()] {
        assert_eq!(seen_caps(fixture, owner, Some(space)).await?, bob_only());
    }
    assert_eq!(seen_caps(fixture, owner, None).await?, None);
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

async fn hides_from_member(fixture: &Fixture) -> anyhow::Result<()> {
    let bob = capped_bob(fixture).await?;
    for space in [None, Some(SPACE)] {
        assert_eq!(seen_caps(fixture, &bob, space).await?, None);
    }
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

async fn filters_former_member(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = member(fixture, "bob", "Bob Lange", SpaceRole::Admin).await?;
    let confirmed = RemovalConfirmation::Confirmed;
    remove_space_member(&fixture.state, &fixture.person, SPACE, "bob", confirmed).await?;
    set_cap_on(fixture, &bob, Some(SpaceRole::Viewer), true).await?;

    let filters = SpaceMemberFilters {
        role: Some(SpaceRole::Viewer),
        former: true,
        ..Default::default()
    };
    let former =
        list_space_members(&fixture.state, &fixture.person, SPACE, page(), filters).await?;
    assert_eq!(former.items.len(), 1);
    assert_eq!(former.items[0].person.id, bob);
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

async fn caps_archived_memberships(fixture: &Fixture) -> anyhow::Result<()> {
    let admin = space_with_admin(fixture).await?;
    let state = &fixture.state;
    let owner = &fixture.person;
    let task = fixture.task("Collect field notes").await;
    let review_task = working_in_review(fixture, &admin).await?;
    let archived = archive_space(state, owner, SPACE, true).await?;
    let ended = fixture.read_in_space(SPACE, &task).await.task;

    assert_archived_cap_preview(fixture, &archived.id, &admin.person_id).await?;

    let capped = set_cap(fixture, Some(SpaceRole::Viewer), true).await?;
    assert_capped_roles(
        &capped,
        [
            (&archived.name, SpaceRole::Owner),
            ("Review", SpaceRole::Admin),
        ],
    )?;
    let capped_space = read_space(state, owner, SPACE).await?;
    assert_eq!(capped_space.role, SpaceRole::Viewer);
    assert_eq!(capped_space.state, "archived");
    assert_eq!(capped_space.archived_at, archived.archived_at);
    assert_eq!(
        read_space(state, &admin, SPACE).await?.role,
        SpaceRole::Owner
    );
    let Err(denied) = restore_space(state, owner, SPACE).await else {
        anyhow::bail!("Only an Owner can restore the space");
    };
    assert_eq!(denied.code(), "access.role_not_allowed");
    assert_eq!(
        fixture
            .read_in_space("review", &review_task)
            .await
            .task
            .state,
        TaskState::Canceled
    );

    lift_cap_in_person_change(fixture).await?;
    let lifted = read_space(state, owner, SPACE).await?;
    assert_eq!(lifted.role, SpaceRole::Owner);
    assert!(lifted.space_role_cap.is_none());
    assert_eq!(lifted.state, "archived");
    assert_eq!(lifted.archived_at, archived.archived_at);
    assert_eq!(restore_space(state, &admin, SPACE).await?.state, "active");
    let after = fixture.read_in_space(SPACE, &task).await.task;
    assert_eq!(
        (after.state, after.state_reason),
        (ended.state, ended.state_reason)
    );
    assert_cap_events(fixture).await
}

async fn assert_archived_cap_preview(
    fixture: &Fixture,
    space_id: &str,
    successor: &str,
) -> anyhow::Result<()> {
    let Err(SpaceRoleCapError::Preview(preview)) =
        set_cap(fixture, Some(SpaceRole::Viewer), false).await
    else {
        anyhow::bail!("A cap requires confirmation");
    };
    let previewed = preview
        .spaces
        .iter()
        .find(|space| space.space_id == space_id)
        .context("Missing archived space from cap preview")?;
    assert_eq!(
        (previewed.from, previewed.to),
        (SpaceRole::Owner, SpaceRole::Viewer)
    );
    assert_eq!(previewed.new_owners[0].id, successor);
    assert!(previewed.agents.is_empty() && previewed.requests.is_empty());
    Ok(())
}

async fn lift_cap_in_person_change(fixture: &Fixture) -> anyhow::Result<()> {
    let owner = &fixture.person;
    fixture
        .state
        .run_write(async |write| {
            change_person(
                write,
                &owner.tenant_id,
                &owner.person_id,
                PersonDetails::new("alice".into(), "Alice Fields".into())?,
            )
            .await?;
            change_space_role_cap(
                write,
                &owner.tenant_id,
                TenantKind::Org,
                &owner.person_id,
                SpaceRoleCapInput::new(None, "Team policies")?,
                true,
            )
            .await?;
            Ok(())
        })
        .await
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

async fn previews_without_writing(fixture: &Fixture) -> anyhow::Result<()> {
    let admin = space_with_admin(fixture).await?;
    let state = &fixture.state;
    let owner = &fixture.person;
    join_waiting_agent(fixture).await?;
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
    let agents: Vec<_> = preview
        .iter()
        .filter_map(|item| match item {
            PreviewItem::Record(record) if record["kind"] == "agent" => Some(&record["agent_name"]),
            _ => None,
        })
        .collect();
    let active = fixture.agent.agent.as_ref().context("agent")?;
    assert_eq!(agents, [&json!(active.name)]);
    let unchanged = read_space(state, owner, SPACE).await?;
    assert_eq!(unchanged.role, SpaceRole::Owner);
    assert!(unchanged.space_role_cap.is_none());
    assert_eq!(
        read_space(state, &admin, SPACE).await?.role,
        SpaceRole::Admin
    );
    Ok(())
}

async fn join_waiting_agent(fixture: &Fixture) -> anyhow::Result<()> {
    let approval = SpaceChanges::new(None, None, None, Some(true), None)?;
    fixture
        .state
        .run_write(async |write| change_space(write, &fixture.person, SPACE, approval).await)
        .await?;
    let waiting = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Waiting agent".into(),
        }),
        ..fixture.agent.clone()
    };
    fixture.join_agent(&waiting, SPACE).await;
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

async fn capped_viewer_told_once(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = member(fixture, "bob", "Bob Lange", SpaceRole::Contributor).await?;
    set_cap_on(fixture, &bob, Some(SpaceRole::Viewer), true).await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Admin,
    )
    .await?;

    let changed = |event: &Event| event.kind == "member.changed";
    let events = wait_for_events(&fixture.database, 2, changed).await?;
    let told: Vec<_> = events
        .iter()
        .filter(|event| changed(event))
        .map(|event| event.recipients.clone())
        .collect();

    assert_eq!(told, [vec![Uuid::parse_str(&bob)?], Vec::new()]);
    Ok(())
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
    fixture
        .state
        .run_write(async |write| {
            change_space_role_cap(
                write,
                tenant,
                TenantKind::Org,
                person,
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
