use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_auth::{
    AccountPersonState, NewSetupLink, OrgRole, account_people_in, create_setup_link,
    delete_account, delete_org_tenant, person_identities_in, tenant_kind_in,
};
use lorebay_core::{TenantKind, remove_person};
use lorebay_database::begin_read;
use uuid::Uuid;

use super::helpers::{AuthHarness, past_org_id, person_id_in, with_database};

#[tokio::test]
async fn account_people_read_marks_removed_person_and_deleting_tenant() -> Result<()> {
    with_database(async |db| {
        use AccountPersonState::{Active, Removed, TenantDeleting};
        let h = AuthHarness::new(db).await?;
        let (a, b) = (past_org_id(1), past_org_id(2));
        for (org, slug) in [(a, "org-a"), (b, "org-b")] {
            h.create_org(org, slug).await?;
            h.apply_org(org, slug, &["alice", "bob"]).await?;
        }
        let state = &h.state;
        let personal = h.personal_tenant("alice").await?.id;
        let alice = h.account_id_from_records(&personal)?;
        let person_a = person_id_in(&h, a, "alice").await?;
        let person_b = person_id_in(&h, b, "alice").await?;
        let tx = begin_read(state.database.connection()).await?;
        let before = account_people_in(&tx, alice).await?;
        assert_eq!(before.len(), 3);
        assert_eq!((before[0].tenant_id, before[0].person_id), (a, person_a));
        assert_eq!((before[1].tenant_id, before[1].person_id), (b, person_b));
        assert_eq!(before[2].tenant_id.to_string(), personal);
        assert!(before.iter().all(|link| link.state == Active));
        assert!(before[0].role.is_some() && before[1].role.is_some() && before[2].role.is_none());
        assert_eq!(tenant_kind_in(&tx, &b.to_string()).await?, TenantKind::Org);
        tx.commit().await?;

        state
            .library
            .run_write(async |write| {
                remove_person(write, &a.to_string(), &person_a.to_string()).await
            })
            .await?;
        delete_org_tenant(state, None, &b.to_string()).await?;
        let tx = begin_read(state.database.connection()).await?;
        let mut expected = before;
        for (link, next) in expected.iter_mut().zip([Removed, TenantDeleting]) {
            link.state = next;
            link.role = None;
        }
        assert_eq!(account_people_in(&tx, alice).await?, expected);
        for tenant in [b, Uuid::now_v7()] {
            let identities = person_identities_in(&tx, tenant, &[person_b]).await?;
            assert!(identities.is_empty());
            let error = tenant_kind_in(&tx, &tenant.to_string()).await.unwrap_err();
            assert_eq!(error.code(), "not_found.generic");
        }
        tx.commit().await?;

        delete_account(state, alice).await?;
        let tx = begin_read(state.database.connection()).await?;
        assert!(account_people_in(&tx, alice).await?.is_empty());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_refuses_lifetime_past_configured_longest() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        harness.sign_in.setup_link = Some("1d".into());
        harness.sign_in.advanced.links.longest_setup = Some("2d".into());
        let config = harness.state.config.clone();
        harness
            .configure(config, harness.store.clone(), Vec::new())
            .await?;
        let offer = NewSetupLink::builder()
            .tenant_id(past_org_id(1))
            .role(OrgRole::Member)
            .lifetime(Duration::from_secs(3 * 86_400))
            .build();

        let refused = create_setup_link(&harness.state, offer).await;

        let error = refused.err().context("a 3-day link was made")?;
        assert!(error.to_string().contains("at most 2 days"), "{error}");
        Ok(())
    })
    .await
}
