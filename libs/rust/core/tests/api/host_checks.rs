use std::collections::HashMap;

use anyhow::Result;
use lorebay_core::{
    Caller, NewSpace, PersonDetails, SpaceAccessError, SpaceAdders, SpaceChanges, SpaceHoldScope,
    SpaceRole, TenantKind, add_person, add_space_member, archive_space, change_space,
    check_may_add_to_space, create_space_as_owner, read_roles_in_spaces,
};
use lorebay_database::begin_read;
use uuid::Uuid;

use super::helpers::{
    Fixture, OTHER_TENANT_ID, SPACE, spawn_tenant, uid, with_postgres, with_sqlite,
};
use super::space_hold::hold_for_review;

#[tokio::test]
async fn host_checks_allow_contributor_where_contributors_may_add() {
    on_each_database(async |f| {
        let space = create_space(f, &f.person, "Team").await?;
        let contributor = contributor(f).await?;
        let access = (None, None, Some(SpaceAdders::Contributors));
        let changes = SpaceChanges::with_access(None, None, None, (None, None), access)?;
        f.state
            .run_write(async |write| change_space(write, &f.person, SPACE, changes).await)
            .await?;

        check(f, contributor, space).await?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn host_checks_refuse_contributor_where_only_leads_may_add() {
    on_each_database(async |f| {
        let space = create_space(f, &f.person, "Team").await?;
        let contributor = contributor(f).await?;

        let error = check(f, contributor, space).await.unwrap_err();
        assert!(matches!(error, SpaceAccessError::PermissionRequired));
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn host_checks_refuse_archived_space() {
    on_each_database(async |f| {
        let space = create_space(f, &f.person, "Team").await?;
        archive_space(&f.state, &f.person, SPACE, true).await?;

        let error = check(f, uid(&f.person.person_id), space).await.unwrap_err();
        assert!(matches!(error, SpaceAccessError::Archived { .. }));
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn host_checks_refuse_space_under_tenant_hold() {
    on_each_database(async |f| {
        let space = create_space(f, &f.person, "Team").await?;
        hold_for_review(&f.state, &f.person.tenant_id, SpaceHoldScope::Tenant).await?;

        let error = check(f, uid(&f.person.person_id), space).await.unwrap_err();
        assert!(matches!(error, SpaceAccessError::Held { .. }));
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn host_checks_hide_local_space_from_foreign_person() {
    on_each_database(async |f| {
        let space = create_space(f, &f.person, "Team").await?;
        let person = foreign_person(f).await?;

        let error = check(f, uid(&person.person_id), space).await.unwrap_err();
        assert!(matches!(error, SpaceAccessError::NotFound));
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn host_checks_read_roles_in_requested_spaces() {
    on_each_database(async |f| {
        let first = create_space(f, &f.person, "Team").await?;
        let second = create_space(f, &f.person, "Design").await?;
        archive_space(&f.state, &f.person, "design", true).await?;

        let tx = begin_read(&f.database).await?;
        let (tenant, person) = (uid(&f.person.tenant_id), uid(&f.person.person_id));
        let roles = read_roles_in_spaces(&tx, tenant, person, &[first, second, first]).await?;
        assert_eq!(
            roles,
            HashMap::from([(first, SpaceRole::Owner), (second, SpaceRole::Owner)])
        );
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn host_checks_hide_roles_in_another_organization() {
    on_each_database(async |f| {
        let person = foreign_person(f).await?;
        let space = create_space(f, &person, "Design").await?;

        let tx = begin_read(&f.database).await?;
        let (tenant, person) = (uid(&f.person.tenant_id), uid(&person.person_id));
        let roles = read_roles_in_spaces(&tx, tenant, person, &[space]).await?;
        assert!(roles.is_empty());
        Ok(())
    })
    .await;
}

async fn on_each_database(scenario: impl AsyncFn(&Fixture) -> Result<()>) {
    with_postgres(async |f| scenario(f).await.unwrap()).await;
    with_sqlite(async |f, _| scenario(f).await.unwrap()).await;
}

async fn check(f: &Fixture, person: Uuid, space: Uuid) -> Result<(), SpaceAccessError> {
    let tx = f.runtime.begin_write().await?;
    let tenant = uid(&f.person.tenant_id);
    let result =
        check_may_add_to_space(&f.state, &tx, tenant, (person, space), SpaceRole::Viewer).await;
    tx.rollback().await?;
    result
}

async fn create_space(f: &Fixture, caller: &Caller, name: &str) -> Result<Uuid> {
    let space =
        create_space_as_owner(&f.state, caller, NewSpace::new(name.to_owned(), None)?).await?;
    Ok(uid(&space.id))
}

async fn contributor(f: &Fixture) -> Result<Uuid> {
    let id = Uuid::now_v7().to_string();
    add_test_person(f, &f.person.tenant_id, &id).await?;
    add_space_member(&f.state, &f.person, SPACE, "bob", SpaceRole::Contributor).await?;
    Ok(uid(&id))
}

async fn foreign_person(f: &Fixture) -> Result<Caller> {
    let person = Caller {
        tenant_id: OTHER_TENANT_ID.to_owned(),
        person_id: Uuid::now_v7().to_string(),
        ..f.person.clone()
    };
    spawn_tenant(f.state.clone(), person.clone()).await??;
    add_test_person(f, &person.tenant_id, &person.person_id).await?;
    Ok(person)
}

async fn add_test_person(f: &Fixture, tenant: &str, id: &str) -> Result<()> {
    let details = PersonDetails::new("bob".to_owned(), "Bob".to_owned())?;
    f.state
        .run_write(async |write| add_person(write, tenant, TenantKind::Org, id, details).await)
        .await?;
    Ok(())
}
