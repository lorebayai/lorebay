use std::slice::from_ref;

use anyhow::Result;
use chrono::Utc;
use lorebay_auth::{
    AccountInbound, CreatedOrg, NewOrg, ProfileChange, active_org_admins_in, change_profile,
    create_org, delete_account, org_members_in, org_role_in,
};
use lorebay_core::{OrgRole, TenantDetails, TenantError, remove_person};
use lorebay_database::begin_read;
use sea_orm::DatabaseExecutor;
use uuid::Uuid;

use super::helpers::{AuthHarness, TestDatabase, with_database};

#[tokio::test]
async fn org_role_read_returns_none_for_removed_person() -> Result<()> {
    with_database(async |db| {
        let (harness, org, other) = fixture(db).await?;
        let state = &harness.state;
        let (tenant, person) = (&org.tenant.id, &org.person.id);
        let tx = state.database.begin_write().await?;
        let role = org_role_in(&tx, tenant, person).await?;
        assert_eq!((role.role, role.active), (Some(OrgRole::Admin), true));
        assert_eq!(active_org_admins_in(&tx, tenant).await?, from_ref(person));
        for person in [&other.person.id, "invalid"] {
            let role = org_role_in(&tx, tenant, person).await?;
            assert_eq!((role.role, role.active), (None, false));
        }
        let outcome = state
            .library
            .run_write_in_transaction(&tx, async |write| {
                remove_person(write, tenant, person).await
            })
            .await?;
        let connection: DatabaseExecutor<'_> = (&tx).into();
        let role = org_role_in(&connection, tenant, person).await?;
        assert_eq!((role.role, role.active), (None, false));
        assert!(active_org_admins_in(&connection, tenant).await?.is_empty());
        let members = org_members_in(&connection, tenant).await?;
        assert_eq!(members.len(), 1);
        assert_ne!(members[0].person_id, *person);
        state
            .library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        let read = begin_read(state.database.connection()).await?;
        let role = org_role_in(&read, tenant, person).await?;
        assert_eq!((role.role, role.active), (None, false));
        assert_eq!(
            active_org_admins_in(&read, &other.tenant.id).await?,
            from_ref(&other.person.id)
        );
        read.commit().await?;
        harness
            .delete_org(Uuid::parse_str(&other.tenant.id)?)
            .await?;
        assert!(matches!(
            org_members_in(state.database.connection(), &other.tenant.id).await,
            Err(TenantError::NotFound)
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn member_read_returns_address_and_deleting_state_for_tenant_alone() -> Result<()> {
    with_database(async |db| {
        let (harness, org, other) = fixture(db).await?;
        let state = &harness.state;
        let alice = harness.personal_tenant("alice").await?;
        let account = harness.account_id_from_records(&alice.id)?;
        AccountInbound::new(state.clone())
            .change_account_email(account, "alice@example.com", Utc::now())
            .await?;
        let bob = harness.personal_tenant("bob").await?;
        change_profile(
            state,
            harness.account_id_from_records(&bob.id)?,
            ProfileChange::builder().name("Bobby".to_owned()).build(),
        )
        .await?;
        let personal = harness.people_in(&alice.id).await?.remove(0);
        let read = begin_read(state.database.connection()).await?;
        let role = org_role_in(&read, &alice.id, &personal.id).await?;
        assert_eq!((role.role, role.active), (None, true));
        assert!(active_org_admins_in(&read, &alice.id).await?.is_empty());
        read.commit().await?;
        let mut expected = harness
            .people_in(&org.tenant.id)
            .await?
            .into_iter()
            .map(|person| person.id)
            .collect::<Vec<_>>();
        expected.sort();
        delete_account(state, account).await?;
        let read = begin_read(state.database.connection()).await?;
        let connection: DatabaseExecutor<'_> = (&read).into();
        let members = org_members_in(&connection, &org.tenant.id).await?;
        assert_eq!(
            members
                .iter()
                .map(|member| member.person_id.clone())
                .collect::<Vec<_>>(),
            expected
        );
        for member in members {
            let alice = member.person_id == org.person.id;
            assert_eq!(
                member.role,
                Some(if alice {
                    OrgRole::Admin
                } else {
                    OrgRole::Member
                })
            );
            assert_eq!(member.deleting, alice);
            assert_eq!(
                member.verified_address.as_deref(),
                alice.then_some("alice@example.com")
            );
            assert_ne!(member.person_id, other.person.id);
        }
        read.commit().await?;
        Ok(())
    })
    .await
}

async fn fixture(db: &TestDatabase) -> Result<(AuthHarness, CreatedOrg, CreatedOrg)> {
    let harness = AuthHarness::with_people(db, &["alice", "bob"]).await?;
    let org = make_org(&harness, "alice", "first").await?;
    let other = make_org(&harness, "bob", "second").await?;
    harness
        .apply_users(Uuid::parse_str(&org.tenant.id)?, "first", &["alice", "bob"])
        .await?;
    Ok((harness, org, other))
}

async fn make_org(harness: &AuthHarness, username: &str, slug: &str) -> Result<CreatedOrg> {
    let personal = harness.personal_tenant(username).await?;
    Ok(create_org(
        &harness.state,
        NewOrg {
            creator: harness.account_id_from_records(&personal.id)?,
            details: TenantDetails::new(slug.to_owned(), slug.to_owned().try_into()?)?,
            first_space: None,
        },
    )
    .await?)
}
