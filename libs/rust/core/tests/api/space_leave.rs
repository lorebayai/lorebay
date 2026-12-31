use std::collections::BTreeMap;

use anyhow::Context as _;
use lorebay_core::{
    AskQuestion, Caller, Event, LeaveRecipients, LibraryState, MEMBER_LEFT, MemberRemovalPreview,
    NewSpace, OfferTask, OrgRole, PersonRequestStatus, RemovalConfirmation, SpaceAccessError,
    SpaceAdders, SpaceChanges, SpaceError, SpaceHoldScope, SpaceMemberError, SpaceRole,
    SpaceVisibility, TenantKind, add_space_member, archive_space, ask_question, change_space,
    change_space_hold, change_space_member_role_in, create_space_as_owner, get_goal, join_space_in,
    leave_space, offer_task, read_departure_notice, read_person_request, read_space,
    remove_space_member_in, set_goal,
};
use lorebay_types::Secret;
use uuid::Uuid;

use super::goals;
use super::helpers::{
    Fixture, SPACE, TestCallerResolver, org_member, wait_for_events, with_postgres, with_sqlite,
};
use super::space_hold::hold_for_review;

#[tokio::test]
async fn member_leaves_ends_access_and_passes_goal_and_request() {
    with_postgres(async |fixture| member_leaves(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| member_leaves(fixture).await.unwrap()).await;
}

async fn add_member(fixture: &Fixture, name: &str, role: SpaceRole) -> Caller {
    let (person, _) = org_member(
        &fixture.state,
        &TestCallerResolver::default(),
        &fixture.person,
        name,
        &[],
    )
    .await;
    add_space_member(&fixture.state, &fixture.person, SPACE, name, role)
        .await
        .unwrap();
    person
}

async fn seed_leave_fixture(
    fixture: &Fixture,
) -> anyhow::Result<(Caller, Caller, Caller, String, String, String)> {
    fixture.space().await;
    let other = create_space_as_owner(
        &fixture.state,
        &fixture.person,
        NewSpace::new("Other".into(), None)?,
    )
    .await?;
    let bob = add_member(fixture, "bob", SpaceRole::Contributor).await;
    let carol = add_member(fixture, "carol", SpaceRole::Contributor).await;
    let scout = fixture.agent_named(&bob, "scout").await;
    fixture.join_agent(&scout, SPACE).await;
    let state = &fixture.state;
    add_space_member(
        state,
        &fixture.person,
        &other.id,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    let goal = state
        .run_write(async |write| set_goal(write, &bob, SPACE, goals::input()).await)
        .await?;
    let request = state
        .run_write(async |write| {
            ask_question(
                write,
                &fixture.agent,
                SPACE,
                AskQuestion::builder()
                    .to(bob.person_id())
                    .question("Ship today?")
                    .build(),
            )
            .await
        })
        .await?
        .request
        .details
        .id;
    Ok((bob, carol, scout, other.id, goal.key, request))
}

async fn member_leaves(fixture: &Fixture) -> anyhow::Result<()> {
    let (bob, carol, scout, other_id, goal_key, request_id) = seed_leave_fixture(fixture).await?;
    let state = &fixture.state;
    let owner_id = fixture.person.person_id();

    let recipients = LeaveRecipients {
        goals: BTreeMap::new(),
        requests: Some("carol".to_owned()),
    };
    let preview = leave_space(
        state,
        &bob,
        SPACE,
        &recipients,
        RemovalConfirmation::Preview,
    )
    .await
    .unwrap_err();
    let SpaceMemberError::ConfirmLeavePreview(preview) = preview else {
        anyhow::bail!("expected leave preview, got {preview}");
    };
    assert_eq!(preview.goals[0].key, goal_key);
    assert_eq!(preview.goals[0].recipient.id, owner_id);
    assert_eq!(preview.agents.len(), 1);
    assert_eq!(preview.requests[0].recipient.id, carol.person_id());
    assert!(read_space(state, &bob, SPACE).await.is_ok());

    leave_space(
        state,
        &bob,
        SPACE,
        &recipients,
        RemovalConfirmation::Confirmed,
    )
    .await?;

    let gone = read_space(state, &bob, SPACE).await.unwrap_err();
    assert!(matches!(
        gone,
        SpaceError::Access(SpaceAccessError::NotFound)
    ));
    let agent_err = read_space(state, &scout, SPACE).await.unwrap_err();
    assert_eq!(agent_err.code(), "space.sponsor_removed");
    assert!(read_space(state, &bob, &other_id).await.is_ok());
    let moved_goal = get_goal(state, &fixture.person, SPACE, &goal_key, None).await?;
    assert_eq!(moved_goal.goal.owner.id.to_string(), owner_id);
    let moved_req = read_person_request(state, &fixture.person, SPACE, &request_id).await?;
    assert_eq!(
        moved_req
            .details
            .waits_on
            .as_ref()
            .map(|p| p.id.to_string()),
        Some(carol.person_id().to_owned())
    );
    let left_event = |event: &Event| event.kind == MEMBER_LEFT.name;
    let events = wait_for_events(&fixture.database, 1, left_event).await?;
    assert!(events.iter().any(left_event));
    Ok(())
}

#[tokio::test]
async fn last_owner_viewer_recipient_archived_and_held_refuse_leave() {
    with_postgres(async |fixture| refusals(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refusals(fixture).await.unwrap()).await;
}

async fn refusals(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let state = &fixture.state;
    let owner = &fixture.person;
    let space = read_space(state, owner, SPACE).await?;
    let viewer = add_member(fixture, "dave", SpaceRole::Viewer).await;
    let bob = add_member(fixture, "bob", SpaceRole::Contributor).await;
    let none = LeaveRecipients::default();

    let last = leave_space(
        state,
        owner,
        &space.id,
        &none,
        RemovalConfirmation::Confirmed,
    )
    .await
    .unwrap_err();
    assert!(matches!(last, SpaceMemberError::LastOwner));
    assert!(read_space(state, owner, SPACE).await.is_ok());

    let bad = LeaveRecipients {
        goals: BTreeMap::new(),
        requests: Some(viewer.person_id().to_owned()),
    };
    let rejected = leave_space(state, &bob, SPACE, &bad, RemovalConfirmation::Preview)
        .await
        .unwrap_err();
    assert!(matches!(rejected, SpaceMemberError::InvalidInput { .. }));

    let scope = SpaceHoldScope::Space(Uuid::parse_str(&space.id)?);
    hold_for_review(state, &owner.tenant_id, scope).await?;
    let held = leave_space(state, &bob, SPACE, &none, RemovalConfirmation::Preview)
        .await
        .unwrap_err();
    assert!(matches!(
        held,
        SpaceMemberError::Access(SpaceAccessError::Held { .. })
    ));
    change_space_hold(state, &owner.tenant_id, scope, None).await?;

    archive_space(state, owner, SPACE, true).await?;
    let archived = leave_space(state, &bob, SPACE, &none, RemovalConfirmation::Preview)
        .await
        .unwrap_err();
    assert!(matches!(
        archived,
        SpaceMemberError::Access(SpaceAccessError::Archived { .. })
    ));
    Ok(())
}

#[tokio::test]
async fn shut_space_is_not_promised_to_departed_sponsors_agent() {
    with_postgres(async |fixture| shut_notice(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| shut_notice(fixture).await.unwrap()).await;
}

async fn shut_notice(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = add_member(fixture, "bob", SpaceRole::Contributor).await;
    let scout = fixture.agent_named(&bob, "scout").await;
    let (state, owner, none) = (&fixture.state, &fixture.person, LeaveRecipients::default());
    leave_space(state, &bob, SPACE, &none, RemovalConfirmation::Confirmed).await?;
    let id = Uuid::parse_str(&read_space(state, owner, SPACE).await?.id)?;
    let notice = async || {
        let notice = read_departure_notice(state, &scout).await?;
        anyhow::Ok(notice.context("notice")?.sentence)
    };

    let scope = SpaceHoldScope::Space(id);
    hold_for_review(state, &owner.tenant_id, scope).await?;
    let held = notice().await?;
    assert!(!held.contains("join prompt"), "{held}");
    assert!(!held.contains("can add"), "{held}");
    change_space_hold(state, &owner.tenant_id, scope, None).await?;
    archive_space(state, owner, SPACE, true).await?;
    let archived = notice().await?;
    assert!(!archived.contains("archived"), "{archived}");
    Ok(())
}

#[tokio::test]
async fn other_org_gets_not_found_on_leave() {
    with_postgres(async |fixture| other_org(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| other_org(fixture).await.unwrap()).await;
}

async fn other_org(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let outsider = Caller::builder()
        .person_id(Uuid::now_v7().to_string())
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_id(Uuid::now_v7().to_string())
        .tenant_kind(TenantKind::Org)
        .org_role(OrgRole::Member)
        .build();
    let error = leave_space(
        &fixture.state,
        &outsider,
        SPACE,
        &LeaveRecipients::default(),
        RemovalConfirmation::Confirmed,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "not_found.generic");
    Ok(())
}

#[tokio::test]
async fn leave_preview_counts_withdrawn_offers_and_updates_for_recipient() {
    with_postgres(async |fixture| withdrawn_offer_preview(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| withdrawn_offer_preview(fixture).await.unwrap()).await;
}

async fn leave_preview_for(
    state: &LibraryState,
    caller: &Caller,
    requests: Option<&str>,
) -> anyhow::Result<MemberRemovalPreview> {
    let recipients = LeaveRecipients {
        goals: BTreeMap::new(),
        requests: requests.map(str::to_owned),
    };
    let mode = RemovalConfirmation::Preview;
    let Err(SpaceMemberError::ConfirmLeavePreview(preview)) =
        leave_space(state, caller, SPACE, &recipients, mode).await
    else {
        anyhow::bail!("expected leave preview");
    };
    Ok(*preview)
}

async fn withdrawn_offer_preview(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = add_member(fixture, "bob", SpaceRole::Admin).await;
    let carol = add_member(fixture, "carol", SpaceRole::Admin).await;
    let task = fixture.task("Hand over").await;
    let state = &fixture.state;
    let offer = OfferTask::builder()
        .task_id(Secret::from(task.task_id.expose().to_owned()))
        .to(bob.person_id().to_owned())
        .note(None)
        .build();
    let offered = state
        .run_write(async |w| offer_task(w, &fixture.agent, SPACE, offer).await)
        .await?;
    let req_id = offered.request.details.id;

    let default_preview = leave_preview_for(state, &bob, None).await?;
    assert_eq!(default_preview.requests_withdrawn, 1);
    assert!(default_preview.requests.is_empty());
    let to_admin = leave_preview_for(state, &bob, Some("carol")).await?;
    assert_eq!(to_admin.requests_withdrawn, 0);
    assert_eq!(to_admin.requests[0].recipient.id, carol.person_id());
    let self_removal_recipients = LeaveRecipients {
        goals: BTreeMap::new(),
        requests: Some("carol".to_owned()),
    };
    let self_removal = state
        .run_write(async |write| {
            remove_space_member_in(
                write,
                &bob,
                SPACE,
                ("bob", None),
                (RemovalConfirmation::Preview, &self_removal_recipients),
            )
            .await
        })
        .await
        .unwrap_err();
    let SpaceMemberError::ConfirmPreview(preview) = self_removal else {
        anyhow::bail!("expected self-removal preview, got {self_removal}");
    };
    assert_eq!(preview.requests_withdrawn, to_admin.requests_withdrawn);
    assert_eq!(preview.requests[0].recipient.id, carol.person_id());
    assert_eq!(preview.requests[0].count, to_admin.requests[0].count);
    let to_asker = leave_preview_for(state, &bob, Some("alice")).await?;
    assert_eq!(to_asker.requests_withdrawn, 1);

    let none = LeaveRecipients::default();
    leave_space(state, &bob, SPACE, &none, RemovalConfirmation::Confirmed).await?;
    let after = read_person_request(state, &fixture.person, SPACE, &req_id).await?;
    assert_eq!(after.details.status, PersonRequestStatus::Withdrawn);
    let cause = after.details.cause.as_deref();
    assert_eq!(cause, Some("offerer_is_next_owner"));
    Ok(())
}

#[tokio::test]
async fn lowered_role_holds_when_person_joins_again() {
    with_postgres(async |fixture| lowered_rejoin(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| lowered_rejoin(fixture).await.unwrap()).await;
}

async fn lowered_rejoin(fixture: &Fixture) -> anyhow::Result<()> {
    let bob = lowered_member(fixture).await?;
    leave_space(
        &fixture.state,
        &bob,
        SPACE,
        &LeaveRecipients::default(),
        RemovalConfirmation::Confirmed,
    )
    .await?;
    let joined = fixture
        .state
        .run_write(async |write| join_space_in(write, &bob, SPACE).await)
        .await?;
    assert_eq!(joined.role, SpaceRole::Viewer);
    assert_eq!(
        read_space(&fixture.state, &bob, SPACE).await?.role,
        SpaceRole::Viewer
    );
    Ok(())
}

#[tokio::test]
async fn lowered_role_caps_contributor_adding_back() {
    with_postgres(async |fixture| lowered_addition(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| lowered_addition(fixture).await.unwrap()).await;
}

async fn lowered_addition(fixture: &Fixture) -> anyhow::Result<()> {
    let bob = lowered_member(fixture).await?;
    let carol = add_member(fixture, "carol", SpaceRole::Contributor).await;
    leave_space(
        &fixture.state,
        &bob,
        SPACE,
        &LeaveRecipients::default(),
        RemovalConfirmation::Confirmed,
    )
    .await?;
    let added =
        add_space_member(&fixture.state, &carol, SPACE, "bob", SpaceRole::Contributor).await?;
    assert_eq!(added.member.role, SpaceRole::Viewer);
    assert_eq!(
        read_space(&fixture.state, &bob, SPACE).await?.role,
        SpaceRole::Viewer
    );
    Ok(())
}

#[tokio::test]
async fn lead_role_change_ends_lowered_role() {
    with_postgres(async |fixture| lead_raises_role(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| lead_raises_role(fixture).await.unwrap()).await;
}

async fn lead_raises_role(fixture: &Fixture) -> anyhow::Result<()> {
    let bob = lowered_member(fixture).await?;
    fixture
        .state
        .run_write(async |write| {
            let empty = BTreeMap::new();
            change_space_member_role_in(
                write,
                &fixture.person,
                SPACE,
                ("bob", None),
                (SpaceRole::Contributor, false, &empty),
            )
            .await
        })
        .await?;
    leave_space(
        &fixture.state,
        &bob,
        SPACE,
        &LeaveRecipients::default(),
        RemovalConfirmation::Confirmed,
    )
    .await?;
    let joined = fixture
        .state
        .run_write(async |write| join_space_in(write, &bob, SPACE).await)
        .await?;
    assert_eq!(joined.role, SpaceRole::Contributor);
    assert_eq!(
        read_space(&fixture.state, &bob, SPACE).await?.role,
        SpaceRole::Contributor
    );
    Ok(())
}

async fn lowered_member(fixture: &Fixture) -> anyhow::Result<Caller> {
    fixture.space().await;
    let changes = SpaceChanges::with_access(
        None,
        None,
        None,
        (None, None),
        (
            Some(SpaceVisibility::Open),
            Some(SpaceRole::Contributor),
            Some(SpaceAdders::Contributors),
        ),
    )?;
    fixture
        .state
        .run_write(async |write| change_space(write, &fixture.person, SPACE, changes).await)
        .await?;
    let bob = add_member(fixture, "bob", SpaceRole::Contributor).await;
    fixture
        .state
        .run_write(async |write| {
            let empty = BTreeMap::new();
            change_space_member_role_in(
                write,
                &fixture.person,
                SPACE,
                ("bob", None),
                (SpaceRole::Viewer, true, &empty),
            )
            .await
        })
        .await?;
    Ok(bob)
}
