use std::slice::from_ref;

use anyhow::Result;
use chrono::Utc;
use lorebay_auth::{
    AccountInbound, CreatedOrg, NewOrg, OrgPersonJoin, OrgRoleState, ProfileChange,
    active_org_admins_in, add_org_person, change_profile, create_org, delete_account,
    org_members_in, org_role_in,
};
use lorebay_core::{
    Caller, OrgRole, Person, TenantDetails, TenantError, TenantKind, TenantSlug, remove_person,
};
use lorebay_database::begin_read;
use sea_orm::{ConnectionTrait, DatabaseExecutor};
use uuid::Uuid;

use super::helpers::{AuthHarness, TestDatabase, past_org_id, with_database};

#[tokio::test]
async fn org_role_read_returns_none_for_removed_person() -> Result<()> {
    with_database(async |db| {
        let (harness, org, other, bob, _) = fixture(db).await?;
        let tx = harness.state.database.begin_write().await?;
        assert_initial_roles(&tx, &org, &other, &bob).await?;
        let outcome = harness
            .state
            .library
            .run_write_in_transaction(&tx, async |write| {
                remove_person(write, &org.tenant.id, &org.person.id).await?;
                let connection: DatabaseExecutor<'_> = write.transaction().into();
                let role = org_role_in(&connection, &org.tenant.id, &org.person.id).await?;
                assert_eq!(role.role, None);
                assert!(!role.active);
                assert_eq!(
                    active_org_admins_in(&connection, &org.tenant.id).await?,
                    from_ref(&bob.id)
                );
                assert!(
                    org_members_in(&connection, &org.tenant.id)
                        .await?
                        .iter()
                        .all(|member| member.person_id != org.person.id)
                );
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        harness
            .state
            .library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        let read = begin_read(harness.state.database.connection()).await?;
        assert_eq!(
            org_role_in(&read, &org.tenant.id, &org.person.id)
                .await?
                .role,
            None
        );
        assert_eq!(
            active_org_admins_in(&read, &other.tenant.id).await?,
            from_ref(&other.person.id)
        );
        read.commit().await?;
        harness
            .delete_org(Uuid::parse_str(&other.tenant.id)?)
            .await?;
        assert!(matches!(
            org_members_in(harness.state.database.connection(), &other.tenant.id).await,
            Err(TenantError::NotFound)
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn member_read_returns_address_and_deleting_state_for_tenant_alone() -> Result<()> {
    with_database(async |db| {
        let (harness, org, other, bob, carol) = fixture(db).await?;
        prepare_member_facts(&harness, &org, &carol).await?;
        let read = begin_read(harness.state.database.connection()).await?;
        let connection: DatabaseExecutor<'_> = (&read).into();
        let members = org_members_in(&connection, &org.tenant.id).await?;
        let mut expected = vec![org.person.id.clone(), bob.id.clone()];
        expected.sort();
        assert_eq!(
            members
                .iter()
                .map(|member| member.person_id.clone())
                .collect::<Vec<_>>(),
            expected
        );
        for member in members {
            assert_eq!(member.role, Some(OrgRole::Admin));
            assert_eq!(member.deleting, member.person_id == org.person.id);
            assert_eq!(
                member.verified_address.as_deref(),
                (member.person_id == org.person.id).then_some("alice@example.com")
            );
            assert_ne!(member.person_id, other.person.id);
        }
        read.commit().await?;
        Ok(())
    })
    .await
}

async fn assert_initial_roles<C: ConnectionTrait>(
    connection: &C,
    org: &CreatedOrg,
    other: &CreatedOrg,
    bob: &Person,
) -> Result<()> {
    assert_eq!(
        org_role_in(connection, &org.tenant.id, &org.person.id).await?,
        OrgRoleState::builder()
            .role(Some(OrgRole::Admin))
            .active(true)
            .build()
    );
    let mut admins = vec![org.person.id.clone(), bob.id.clone()];
    admins.sort();
    assert_eq!(
        active_org_admins_in(connection, &org.tenant.id).await?,
        admins
    );
    for person in [&other.person.id, "invalid"] {
        let role = org_role_in(connection, &org.tenant.id, person).await?;
        assert_eq!(role.role, None);
        assert!(!role.active);
    }
    Ok(())
}

async fn prepare_member_facts(
    harness: &AuthHarness,
    org: &CreatedOrg,
    carol: &Person,
) -> Result<()> {
    let personal = harness.personal_tenant("alice").await?;
    let account = harness.account_id_from_records(&personal.id)?;
    AccountInbound::new(harness.state.clone())
        .change_account_email(account, "alice@example.com", Utc::now())
        .await?;
    let bob_personal = harness.personal_tenant("bob").await?;
    change_profile(
        &harness.state,
        harness.account_id_from_records(&bob_personal.id)?,
        ProfileChange::builder()
            .name(Some("Bobby".to_owned()))
            .build(),
    )
    .await?;
    let personal_person = harness.people_in(&personal.id).await?.remove(0);
    let read = begin_read(harness.state.database.connection()).await?;
    assert_eq!(
        org_role_in(&read, &personal.id, &personal_person.id).await?,
        OrgRoleState::builder().role(None).active(true).build()
    );
    assert!(active_org_admins_in(&read, &personal.id).await?.is_empty());
    read.commit().await?;
    harness
        .state
        .library
        .run_write(async |write| remove_person(write, &org.tenant.id, &carol.id).await)
        .await?;
    delete_account(&harness.state, account).await?;
    Ok(())
}

async fn fixture(
    db: &TestDatabase,
) -> Result<(AuthHarness, CreatedOrg, CreatedOrg, Person, Person)> {
    let harness = AuthHarness::new(db).await?;
    let seed = past_org_id(1);
    harness.create_org(seed, "seed").await?;
    harness
        .apply_users(seed, "seed", &["alice", "bob", "carol"])
        .await?;
    let org = make_org(&harness, "alice", "first").await?;
    let other = make_org(&harness, "bob", "second").await?;
    let bob = join(&harness, &org, "bob", OrgRole::Admin).await?;
    let carol = join(&harness, &org, "carol", OrgRole::Member).await?;
    join(&harness, &other, "alice", OrgRole::Member).await?;
    Ok((harness, org, other, bob, carol))
}

async fn make_org(harness: &AuthHarness, username: &str, slug: &str) -> Result<CreatedOrg> {
    let personal = harness.personal_tenant(username).await?;
    Ok(create_org(
        &harness.state,
        NewOrg::builder()
            .creator(harness.account_id_from_records(&personal.id)?)
            .details(TenantDetails::new(
                slug.to_owned(),
                TenantSlug::try_from(slug.to_owned())?,
            )?)
            .build(),
    )
    .await?)
}

async fn join(
    harness: &AuthHarness,
    org: &CreatedOrg,
    username: &str,
    role: OrgRole,
) -> Result<Person> {
    let actor_personal = harness.personal_tenant(&org.person.username).await?;
    let actor = harness.account_id_from_records(&actor_personal.id)?;
    let personal = harness.personal_tenant(username).await?;
    Ok(add_org_person(
        &harness.state,
        OrgPersonJoin::builder()
            .tenant_id(Uuid::parse_str(&org.tenant.id)?)
            .actor_account_id(actor)
            .target_account_id(harness.account_id_from_records(&personal.id)?)
            .username(username)
            .name(username)
            .role(role)
            .caller(Caller {
                account_id: Some(actor.to_string()),
                org_role: Some(OrgRole::Admin),
                person_id: org.person.id.clone(),
                agent: None,
                agent_sign_in_id: None,
                tenant_id: org.tenant.id.clone(),
                tenant_kind: TenantKind::Org,
                channel: None,
            })
            .build(),
    )
    .await?)
}
