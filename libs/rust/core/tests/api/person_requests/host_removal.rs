use std::sync::Arc;
use std::time::SystemTime;

use lorebay_core::{
    Caller, CallerError, FactsReader, HOST_WORDS_FACT, HostReason, RemovalConfirmation,
    SpaceAccessError, SpaceError, SpaceMemberError, SpaceRole, SpaceRoleCapInput, TaskFlag,
    TaskFlagKind, TenantKind, archive_space, change_quiet_flags, change_space_role_cap,
    moment_facts, read_person_request, read_role, read_task_by_id, remove_space_member,
    remove_space_member_for_host, resolve_space,
};
use sea_orm::TransactionTrait;
use uuid::Uuid;

use crate::helpers::messages as host_messages;

use super::super::helpers::{
    Fixture, Gates, SPACE, mk_space, new_task, wait_for_events, with_postgres, with_sqlite,
};
use super::super::task_claims::StepClock;
use super::writes::{grants, member, person, proposal, role};

#[tokio::test]
async fn host_removal_of_last_owner_makes_admins_owners() {
    with_postgres(async |fixture| last_owner_with_admin(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| last_owner_with_admin(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn host_removal_refuses_owner_when_no_one_can_replace_them() {
    with_postgres(async |fixture| ownerless_space(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| ownerless_space(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn host_removal_succeeds_when_space_is_archived() {
    with_postgres(async |fixture| archived_space(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| archived_space(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn host_removal_refuses_owner_when_cap_keeps_successor_below_owner() {
    with_postgres(async |fixture| capped_successor(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| capped_successor(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn host_removal_succeeds_when_agent_task_is_quiet() {
    with_postgres(async |fixture| quiet_agent_task(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| quiet_agent_task(fixture).await.unwrap()).await;
}

async fn capped_successor(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    grants(fixture, &bob, Some("first")).await?;
    let cap = SpaceRoleCapInput::new(Some(SpaceRole::Admin), "Team policy")?;
    fixture
        .state
        .run_write(async |write| {
            let (tenant, id) = (&bob.tenant_id, &bob.person_id);
            change_space_role_cap(write, tenant, TenantKind::Org, id, cap, true).await
        })
        .await?;
    let space = space_id(fixture, &fixture.person, SPACE).await?;
    assert!(matches!(
        remove(fixture, &fixture.person, space).await,
        Err(SpaceMemberError::LastOwner)
    ));
    Ok(())
}

async fn quiet_agent_task(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let agent = fixture.agent_named(&bob, "helper").await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    let task = new_task(&state, &agent, "Quiet work").await;
    clock.advance(86_400);
    state
        .run_write(async |write| change_quiet_flags(write, None).await)
        .await?;
    let read = || read_task_by_id(&state, &fixture.person, task.task_id.expose(), None);
    let is_quiet = |flag: &TaskFlag| flag.kind == TaskFlagKind::Quiet;
    assert!(read().await?.task.flags.iter().any(is_quiet));

    let space = space_id(fixture, &bob, SPACE).await?;
    remove(fixture, &bob, space).await?;

    assert!(!read().await?.task.flags.iter().any(is_quiet));
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == "task.flags_changed" && event.operation == "RemoveMember"
    })
    .await?;
    Ok(())
}

async fn space_id(fixture: &Fixture, caller: &Caller, slug: &str) -> anyhow::Result<Uuid> {
    let transaction = fixture.database.begin().await?;
    let space = resolve_space(&transaction, caller, slug).await?;
    Ok(space.id.parse()?)
}

async fn remove(fixture: &Fixture, caller: &Caller, space: Uuid) -> Result<(), SpaceMemberError> {
    let person = caller.person_id.parse().map_err(anyhow::Error::from)?;
    let reason = HostReason {
        code: "host_role",
        words: lorebay_messages::message!(host_messages, "host-role"),
    };
    fixture
        .state
        .run_write(async |write| {
            remove_space_member_for_host(write, &caller.tenant_id, space, person, reason).await
        })
        .await
}

async fn last_owner_with_admin(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let request = proposal(fixture, &fixture.person, "Guide").await?;
    let other = mk_space(&fixture.state, &fixture.person, "other").await;
    let space = space_id(fixture, &bob, SPACE).await?;

    remove(fixture, &fixture.person, space).await?;
    remove(fixture, &fixture.person, space).await?;

    assert_eq!(role(fixture, &bob).await?, Some(SpaceRole::Owner));
    let key = request.person_request.details.key.unwrap();
    let request = read_person_request(&fixture.state, &bob, SPACE, &key).await?;
    assert_eq!(request.details.waits_on.unwrap().id, bob.person_id);
    let refused = lorebay_core::read_space(&fixture.state, &fixture.agent, SPACE).await;
    assert!(matches!(
        refused,
        Err(SpaceError::Caller(CallerError::Refused(refusal)))
            if refusal.code == "space.sponsor_removed"
    ));
    let other = space_id(fixture, &fixture.person, &other).await?;
    let transaction = fixture.database.begin().await?;
    let kept = read_role(&transaction, &fixture.person.person_id, &other.to_string()).await?;
    assert_eq!(kept, Some(SpaceRole::Owner));
    transaction.commit().await?;
    assert_removal_records(fixture, &bob).await
}

async fn assert_removal_records(fixture: &Fixture, bob: &Caller) -> anyhow::Result<()> {
    let events =
        wait_for_events(&fixture.database, 1, |event| event.kind == "member.removed").await?;
    let removed: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "member.removed")
        .collect();
    assert_eq!(removed.len(), 1);
    assert!(removed[0].actor.is_none());
    assert_eq!(removed[0].metadata["cause"], "host_role");
    assert!(events.iter().any(|event| {
        event.kind == "member.changed"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id.to_string() == bob.person_id)
    }));
    let reader = FactsReader::Audit {
        tenant_id: bob.tenant_id.parse()?,
    };
    let facts = moment_facts(&fixture.database, &reader, &[removed[0].id]).await?;
    assert_eq!(facts[&removed[0].id][&HOST_WORDS_FACT], "Roles changed.");
    Ok(())
}

async fn ownerless_space(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let owner = &fixture.person;
    let bob = person(fixture, "bob").await?;
    grants(fixture, owner, Some("first")).await?;
    let space = space_id(fixture, owner, SPACE).await?;

    assert!(matches!(
        remove(fixture, owner, space).await,
        Err(SpaceMemberError::LastOwner)
    ));
    assert_eq!(role(fixture, owner).await?, Some(SpaceRole::Owner));

    grants(fixture, &bob, Some("fallback")).await?;
    remove(fixture, owner, space).await?;
    assert_eq!(role(fixture, &bob).await?, Some(SpaceRole::Owner));

    grants(fixture, owner, None).await?;
    let carol = person(fixture, "carol").await?;
    let dave = person(fixture, "dave").await?;
    let erin = person(fixture, "erin").await?;
    grants(fixture, &carol, Some("first")).await?;
    grants(fixture, &dave, Some("first")).await?;
    grants(fixture, &erin, Some("fallback")).await?;
    remove(fixture, &bob, space).await?;
    assert_eq!(role(fixture, &carol).await?, Some(SpaceRole::Owner));
    assert_eq!(role(fixture, &dave).await?, Some(SpaceRole::Owner));
    assert_eq!(role(fixture, &erin).await?, None);
    let events =
        wait_for_events(&fixture.database, 2, |event| event.kind == "member.removed").await?;
    let removals = events.iter().filter(|event| event.kind == "member.removed");
    assert_eq!(removals.count(), 2);
    let added = events.iter().filter(|event| {
        event.kind == "member.added"
            && (event.refs.record.as_ref())
                .is_some_and(|record| record.id.to_string() == bob.person_id)
    });
    assert_eq!(added.count(), 1);
    Ok(())
}

async fn archived_space(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    person(fixture, "carol").await?;
    member(fixture, "carol", SpaceRole::Contributor).await?;
    let space = space_id(fixture, &bob, SPACE).await?;
    archive_space(&fixture.state, &fixture.person, SPACE, true).await?;

    let by_lead = remove_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "carol",
        RemovalConfirmation::Confirmed,
    )
    .await;
    assert!(matches!(
        by_lead,
        Err(SpaceMemberError::Access(SpaceAccessError::Archived { .. }))
    ));
    remove(fixture, &fixture.person, space).await?;
    assert_eq!(role(fixture, &bob).await?, Some(SpaceRole::Owner));
    Ok(())
}
