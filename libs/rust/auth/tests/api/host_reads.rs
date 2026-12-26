use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use chrono::Utc;
use lorebay_auth::{
    AccountInbound, AccountPersonState, Config, DatabaseAccounts, NewSetupLink, OrgRole,
    account_address_in, account_language_in, account_people_in, create_setup_link, delete_account,
    delete_org_tenant, person_identities_in, tenant_kind_in,
};
use lorebay_core::{TenantKind, remove_person};
use lorebay_database::begin_read;
use lorebay_messages::Locale;
use lorebay_types::{Released, Secret, Surface};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::json;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, auth_request_with_headers, default_bases, past_org_id, person_id_in,
    response_json, with_database,
};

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
async fn account_address_read_returns_verified_state() -> Result<()> {
    with_database(async |db| {
        let h = AuthHarness::with_people(db, &["alice", "bob"]).await?;
        let state = &h.state;
        let alice = h.account_id_from_records(&h.personal_tenant("alice").await?.id)?;
        let bob = h.account_id_from_records(&h.personal_tenant("bob").await?.id)?;
        let (alice_email, bob_email) = ("alice@example.com", "bob@example.com");
        AccountInbound::new(state.clone())
            .change_account_email(alice, alice_email, Utc::now())
            .await?;
        let tx = state.database.begin_write().await?;
        let unverified = Query::update()
            .table(Alias::new("account"))
            .value(Alias::new("email"), bob_email)
            .and_where(Expr::col(Alias::new("id")).eq(bob))
            .to_owned();
        tx.execute(&unverified).await?;
        state.database.commit_write(tx).await?;
        let tx = begin_read(state.database.connection()).await?;
        for (account, email, verified) in [(alice, alice_email, true), (bob, bob_email, false)] {
            let address = account_address_in(&tx, account).await?.unwrap();
            assert_eq!(address.address.expose(), email);
            assert_eq!(address.verified, verified);
        }
        tx.commit().await?;

        delete_account(state, alice).await?;
        let tx = begin_read(state.database.connection()).await?;
        for account in [alice, Uuid::now_v7()] {
            assert!(account_address_in(&tx, account).await?.is_none());
        }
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

#[tokio::test]
async fn sign_up_keeps_detected_language() -> Result<()> {
    with_database(async |db| {
        let org = past_org_id(2);
        let mut h = AuthHarness::open_with(db, None, default_bases()?, None, Some(org)).await?;
        h.create_org(org, "db-team").await?;
        let accounts = Arc::new(DatabaseAccounts::default());
        Arc::get_mut(&mut h.parts).unwrap().insert(accounts.clone());
        let config = Config::builder().hash_key(Secret::from("0".repeat(64)));
        h.configure(config.build(), accounts, vec![]).await?;
        let released = Released::builder().surfaces(HashSet::from([Surface("sign_in")]));
        let auth = h.with_released(&h.state, released.build())?;

        for (username, asked, detected) in [
            ("ada", Some("en-GB"), Some(Locale::ENGLISH)),
            ("bob", None, None),
        ] {
            let offer = NewSetupLink::builder().tenant_id(org).role(OrgRole::Member);
            let offer = offer.lifetime(auth.settings.links.setup_link).build();
            let body = json!({
                "code": create_setup_link(&auth, offer).await?.code, "username": username,
                "email": format!("{username}@example.com"), "name": username,
                "password": "café station password", "time_zone": "Asia/Seoul"
            });
            let device = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";
            let mut headers = vec![("lorebay-device", device)];
            headers.extend(asked.map(|value| ("accept-language", value)));
            let request = (Method::POST, "/me/account");
            let created = auth_request_with_headers(&auth, request, body, None, &headers).await?;
            response_json(created, StatusCode::CREATED).await?;

            let account = h.account_id_from_records(&h.personal_tenant(username).await?.id)?;
            let kept = account_language_in(h.state.database.connection(), account).await?;
            assert_eq!(
                (kept.language, kept.language_detected),
                (None, detected),
                "{username}"
            );
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn account_language_reads_live_and_deleted_accounts() -> Result<()> {
    with_database(async |db| {
        let h = AuthHarness::with_people(db, &["alice"]).await?;
        let state = &h.state;
        let alice = h.account_id_from_records(&h.personal_tenant("alice").await?.id)?;
        let tx = state.database.begin_write().await?;
        let stored = Query::update()
            .table(Alias::new("account"))
            .value(Alias::new("language"), "en")
            .value(Alias::new("language_detected"), "zz")
            .and_where(Expr::col(Alias::new("id")).eq(alice))
            .to_owned();
        tx.execute(&stored).await?;
        state.database.commit_write(tx).await?;

        let connection = state.database.connection();
        let live = account_language_in(connection, alice).await?;
        assert_eq!(
            (live.language, live.language_detected),
            (Some(Locale::ENGLISH), None)
        );
        delete_account(state, alice).await?;
        assert_eq!(account_language_in(connection, alice).await?, live);
        Ok(())
    })
    .await
}
