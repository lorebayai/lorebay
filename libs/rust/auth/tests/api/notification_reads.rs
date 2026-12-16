use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use lorebay_auth::{
    AccountEmailLookup, AccountEmailRead, AccountEmailState, AccountInbound, AuthState, Config,
    OutsideAccount, ProfileChange, SignUpMode, account_email_states_in, account_ids_page_in,
    account_time_zones_in, change_profile, delete_account, deleting_accounts_in,
    lock_live_accounts_key_share_in, notification_accounts_in, notification_tenant_links_in,
    personal_namespaces_in,
};
use lorebay_database::{Database, DatabaseOptions};
use lorebay_testkit::database::sqlite;
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, TestDatabase, past_org_id, person_id_in, probe_nowait, until, with_database,
};

const CHUNK_COUNT: usize = 505;

struct AccountsFixture {
    alice: Uuid,
    alice_p: Uuid,
    alice_p_person: Uuid,
    alice_org_a_person: Uuid,
    alice_org_b_person: Uuid,
    bob: Uuid,
    bob_p: Uuid,
    bob_p_person: Uuid,
    bob_org_a_person: Uuid,
    carol: Uuid,
    dave: Uuid,
    dave_p: Uuid,
    dave_p_person: Uuid,
    org_a: Uuid,
    org_b: Uuid,
}

#[tokio::test]
async fn notification_reads_preserve_historical_links_and_deletion() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        let config = Config::builder()
            .hash_key(Secret::from("0".repeat(64)))
            .sign_up(SignUpMode::Open)
            .build();
        harness
            .configure(config, harness.store.clone(), Vec::new())
            .await?;
        let ids = seed_accounts(&harness).await?;
        let conn = harness.state.database.connection();
        assert_empty_inputs(&harness.state.database).await?;
        assert_email_states_and_redaction(conn, &ids).await?;
        assert_chunked_reads(db, &harness.state.database, &ids).await?;
        assert_page_and_key_share(db, &harness.state.database, &ids).await?;
        assert_historical_links_after_removal(&harness, &ids).await?;
        assert_deletion_lifecycle(db, &harness, &ids).await?;
        assert_read_errors_propagate(&ids).await
    })
    .await
}

async fn seed_accounts(harness: &AuthHarness) -> Result<AccountsFixture> {
    let (org_a, org_b) = (past_org_id(1), past_org_id(2));
    harness.create_org(org_a, "org-a").await?;
    harness.create_org(org_b, "org-b").await?;
    harness
        .apply_users(org_a, "org-a", &["alice", "bob", "carol"])
        .await?;
    harness.apply_users(org_b, "org-b", &["alice"]).await?;
    let (alice_p, alice) = personal_ids(harness, "alice").await?;
    let (bob_p, bob) = personal_ids(harness, "bob").await?;
    let (_, carol) = personal_ids(harness, "carol").await?;
    let inbound = AccountInbound::new(harness.state.clone());
    inbound
        .change_account_email(alice, "alice@example.com", Utc::now())
        .await?;
    change_profile(
        &harness.state,
        alice,
        ProfileChange::builder()
            .time_zone("Europe/Berlin".to_owned())
            .build(),
    )
    .await?;
    mark_unverified_email(&harness.state, carol, "carol@example.com").await?;
    let dave = inbound
        .ensure_account(
            OutsideAccount::builder()
                .issuer("https://issuer.example")
                .subject("dave")
                .username(Some("dave".to_owned()))
                .email(Some("dave@example.com".to_owned()))
                .email_verified(true)
                .build(),
        )
        .await?;
    let dave_p = Uuid::parse_str(&harness.personal_tenant("dave").await?.id)?;
    Ok(AccountsFixture {
        alice,
        alice_p,
        alice_p_person: person_id_in(harness, alice_p, "alice").await?,
        alice_org_a_person: person_id_in(harness, org_a, "alice").await?,
        alice_org_b_person: person_id_in(harness, org_b, "alice").await?,
        bob,
        bob_p,
        bob_p_person: person_id_in(harness, bob_p, "bob").await?,
        bob_org_a_person: person_id_in(harness, org_a, "bob").await?,
        carol,
        dave,
        dave_p,
        dave_p_person: person_id_in(harness, dave_p, "dave").await?,
        org_a,
        org_b,
    })
}

async fn personal_ids(harness: &AuthHarness, username: &str) -> Result<(Uuid, Uuid)> {
    let personal = Uuid::parse_str(&harness.personal_tenant(username).await?.id)?;
    let account = harness.account_id_from_records(&personal.to_string())?;
    Ok((personal, account))
}

async fn mark_unverified_email(state: &AuthState, account: Uuid, email: &str) -> Result<()> {
    let tx = state.database.begin_write().await?;
    tx.execute(
        Query::update()
            .table(Alias::new("account"))
            .value(Alias::new("email"), email)
            .value(Alias::new("email_verified_at"), None::<DateTime<Utc>>)
            .and_where(Expr::col(Alias::new("id")).eq(account)),
    )
    .await?;
    state.database.commit_write(tx).await?;
    Ok(())
}

async fn assert_empty_inputs(database: &Database) -> Result<()> {
    let conn = database.connection();
    assert!(
        notification_accounts_in(conn, Uuid::now_v7(), &[])
            .await?
            .is_empty()
    );
    assert!(notification_tenant_links_in(conn, &[]).await?.is_empty());
    assert!(deleting_accounts_in(conn, &[]).await?.is_empty());
    assert!(account_time_zones_in(conn, &[]).await?.is_empty());
    assert!(personal_namespaces_in(conn, &[]).await?.is_empty());
    assert!(account_email_states_in(conn, &[]).await?.is_empty());
    assert!(account_ids_page_in(conn, None, 0).await?.is_empty());
    let tx = database.begin_write().await?;
    assert!(lock_live_accounts_key_share_in(&tx, &[]).await?.is_empty());
    tx.rollback().await?;
    Ok(())
}

async fn assert_email_states_and_redaction(
    conn: &DatabaseConnection,
    ids: &AccountsFixture,
) -> Result<()> {
    let missing = Uuid::now_v7();
    let promoted = account_email_states_in(
        conn,
        &[
            email_read(ids.alice, AccountEmailLookup::Status),
            email_read(ids.alice, AccountEmailLookup::VerifiedAddress),
            email_read(ids.bob, AccountEmailLookup::Status),
            email_read(ids.bob, AccountEmailLookup::VerifiedAddress),
            email_read(ids.carol, AccountEmailLookup::VerifiedAddress),
            email_read(missing, AccountEmailLookup::VerifiedAddress),
        ],
    )
    .await?;
    assert_eq!(promoted[&ids.alice], verified("alice@example.com"));
    assert_eq!(promoted[&ids.bob], AccountEmailState::Unverified);
    assert_eq!(promoted[&ids.carol], AccountEmailState::Unverified);
    assert_eq!(promoted[&missing], AccountEmailState::Gone);
    let debug = format!("{:?}", promoted[&ids.alice]);
    assert_eq!(debug, "Verified { .. }");
    assert!(!debug.contains("alice@example.com"));
    let reversed = account_email_states_in(
        conn,
        &[
            email_read(ids.alice, AccountEmailLookup::VerifiedAddress),
            email_read(ids.alice, AccountEmailLookup::Status),
            email_read(ids.bob, AccountEmailLookup::Status),
        ],
    )
    .await?;
    assert_eq!(reversed[&ids.alice], verified("alice@example.com"));
    assert_eq!(reversed[&ids.bob], AccountEmailState::Active);
    Ok(())
}

async fn assert_chunked_reads(
    _db: &TestDatabase,
    database: &Database,
    ids: &AccountsFixture,
) -> Result<()> {
    let conn = database.connection();
    let mut person_batch = padded_ids(&[ids.alice_org_a_person, ids.bob_org_a_person]);
    person_batch.push(ids.alice_org_a_person);
    assert_eq!(
        notification_accounts_in(conn, ids.org_a, &person_batch).await?,
        HashMap::from([
            (ids.alice_org_a_person, ids.alice),
            (ids.bob_org_a_person, ids.bob),
        ])
    );
    let mut account_batch = padded_ids(&[ids.alice, ids.bob, ids.carol, ids.dave]);
    account_batch.extend([ids.alice, ids.bob]);
    assert_chunked_links(conn, ids, &account_batch).await?;
    assert_chunked_account_attrs(conn, ids, &account_batch).await
}

async fn assert_chunked_links(
    conn: &DatabaseConnection,
    ids: &AccountsFixture,
    account_batch: &[Uuid],
) -> Result<()> {
    assert_eq!(
        notification_tenant_links_in(conn, account_batch).await?,
        HashMap::from([
            (
                ids.alice,
                sorted_links(&[
                    (ids.org_a, ids.alice_org_a_person),
                    (ids.org_b, ids.alice_org_b_person),
                    (ids.alice_p, ids.alice_p_person),
                ])
            ),
            (
                ids.bob,
                sorted_links(&[
                    (ids.org_a, ids.bob_org_a_person),
                    (ids.bob_p, ids.bob_p_person)
                ])
            ),
            (
                ids.carol,
                sorted_links(&[
                    (ids.org_a, find_carol_person(conn, ids).await?),
                    (
                        ids.carol_p(conn).await?,
                        find_carol_personal(conn, ids).await?
                    )
                ])
            ),
            (ids.dave, vec![(ids.dave_p, ids.dave_p_person)]),
        ])
    );
    Ok(())
}

async fn assert_chunked_account_attrs(
    conn: &DatabaseConnection,
    ids: &AccountsFixture,
    account_batch: &[Uuid],
) -> Result<()> {
    assert!(deleting_accounts_in(conn, account_batch).await?.is_empty());
    assert_eq!(
        account_time_zones_in(conn, account_batch).await?,
        HashMap::from([
            (ids.alice, "Europe/Berlin".to_owned()),
            (ids.bob, "UTC".to_owned()),
            (ids.carol, "UTC".to_owned()),
            (ids.dave, "UTC".to_owned()),
        ])
    );
    assert_eq!(
        personal_namespaces_in(conn, account_batch).await?,
        HashMap::from([
            (ids.alice, (ids.alice_p, ids.alice_p_person)),
            (ids.bob, (ids.bob_p, ids.bob_p_person)),
            (
                ids.carol,
                (
                    ids.carol_p(conn).await?,
                    find_carol_personal(conn, ids).await?
                )
            ),
            (ids.dave, (ids.dave_p, ids.dave_p_person)),
        ])
    );
    let email_reads: Vec<_> = account_batch
        .iter()
        .map(|&account_id| email_read(account_id, AccountEmailLookup::VerifiedAddress))
        .collect();
    let states = account_email_states_in(conn, &email_reads).await?;
    assert_eq!(states.len(), CHUNK_COUNT);
    assert_eq!(states[&ids.dave], verified("dave@example.com"));
    Ok(())
}

async fn assert_page_and_key_share(
    db: &TestDatabase,
    database: &Database,
    ids: &AccountsFixture,
) -> Result<()> {
    let conn = database.connection();
    let first = account_ids_page_in(conn, None, 2).await?;
    let second = account_ids_page_in(conn, first.last().copied(), 2).await?;
    let third = account_ids_page_in(conn, second.last().copied(), 2).await?;
    let mut expected = vec![ids.alice, ids.bob, ids.carol, ids.dave];
    expected.sort();
    assert_eq!([first.as_slice(), second.as_slice()].concat(), expected);
    assert!(third.is_empty());

    let mut account_batch = padded_ids(&[ids.alice, ids.bob, ids.carol, ids.dave]);
    account_batch.push(ids.alice);
    let tx = database.begin_write().await?;
    let locked = lock_live_accounts_key_share_in(&tx, &account_batch).await?;
    assert_eq!(
        locked,
        BTreeMap::from([
            (ids.alice, "Europe/Berlin".to_owned()),
            (ids.bob, "UTC".to_owned()),
            (ids.carol, "UTC".to_owned()),
            (ids.dave, "UTC".to_owned()),
        ])
    );
    if let Some(observer) = &db.observer {
        assert!(!probe_nowait(observer, "account", ("id", ids.alice), LockType::Update).await?);
        assert!(probe_nowait(observer, "account", ("id", ids.alice), LockType::KeyShare).await?);
    }
    tx.rollback().await?;
    Ok(())
}

async fn assert_historical_links_after_removal(
    harness: &AuthHarness,
    ids: &AccountsFixture,
) -> Result<()> {
    harness
        .apply_users(ids.org_a, "org-a", &["bob", "carol"])
        .await?;
    let conn = harness.state.database.connection();
    assert_eq!(
        notification_accounts_in(
            conn,
            ids.org_a,
            &[ids.alice_org_a_person, ids.bob_org_a_person]
        )
        .await?,
        HashMap::from([
            (ids.alice_org_a_person, ids.alice),
            (ids.bob_org_a_person, ids.bob),
        ])
    );
    assert_eq!(
        notification_tenant_links_in(conn, &[ids.alice]).await?,
        HashMap::from([(
            ids.alice,
            sorted_links(&[
                (ids.org_a, ids.alice_org_a_person),
                (ids.org_b, ids.alice_org_b_person),
                (ids.alice_p, ids.alice_p_person),
            ])
        )])
    );
    Ok(())
}

async fn assert_deletion_lifecycle(
    db: &TestDatabase,
    harness: &AuthHarness,
    ids: &AccountsFixture,
) -> Result<()> {
    let conn = harness.state.database.connection();
    harness
        .seed_identity(ids.alice, "https://issuer.example", "alice-ext")
        .await?;
    delete_account(&harness.state, ids.alice).await?;
    assert_eq!(
        deleting_accounts_in(conn, &[ids.alice, ids.bob]).await?,
        HashSet::from([ids.alice])
    );
    let while_deleting = account_email_states_in(
        conn,
        &[
            email_read(ids.alice, AccountEmailLookup::Status),
            email_read(ids.bob, AccountEmailLookup::VerifiedAddress),
        ],
    )
    .await?;
    assert_eq!(while_deleting[&ids.alice], AccountEmailState::Deleting);
    assert_eq!(while_deleting[&ids.bob], AccountEmailState::Unverified);

    harness.store.set_fail_delete(true);
    let runner = harness.start_job(db).await?;
    until(Duration::from_secs(10), async || {
        Ok(account_time_zones_in(conn, &[ids.alice])
            .await?
            .is_empty()
            .then_some(()))
    })
    .await?;
    assert_eq!(
        deleting_accounts_in(conn, &[ids.alice]).await?,
        HashSet::from([ids.alice])
    );
    let row_gone = account_email_states_in(
        conn,
        &[
            email_read(ids.alice, AccountEmailLookup::Status),
            email_read(ids.alice, AccountEmailLookup::VerifiedAddress),
        ],
    )
    .await?;
    assert_eq!(row_gone[&ids.alice], AccountEmailState::Gone);

    runner.stop().await;
    harness.store.set_fail_delete(false);
    let runner = harness.start_job(db).await?;
    until(Duration::from_secs(10), async || {
        Ok(deleting_accounts_in(conn, &[ids.alice])
            .await?
            .is_empty()
            .then_some(()))
    })
    .await?;
    runner.stop().await;
    assert_erased_reads_empty(harness, ids).await
}

async fn assert_erased_reads_empty(harness: &AuthHarness, ids: &AccountsFixture) -> Result<()> {
    let conn = harness.state.database.connection();
    assert_eq!(
        account_email_states_in(
            conn,
            from_ref(&email_read(ids.alice, AccountEmailLookup::VerifiedAddress))
        )
        .await?,
        HashMap::from([(ids.alice, AccountEmailState::Gone)])
    );
    assert!(deleting_accounts_in(conn, &[ids.alice]).await?.is_empty());
    assert!(
        notification_accounts_in(conn, ids.org_a, &[ids.alice_org_a_person])
            .await?
            .is_empty()
    );
    assert!(
        notification_tenant_links_in(conn, &[ids.alice])
            .await?
            .is_empty()
    );
    assert!(personal_namespaces_in(conn, &[ids.alice]).await?.is_empty());
    assert!(account_time_zones_in(conn, &[ids.alice]).await?.is_empty());
    assert!(
        !account_ids_page_in(conn, None, 100)
            .await?
            .contains(&ids.alice)
    );
    let tx = harness.state.database.begin_write().await?;
    assert!(
        lock_live_accounts_key_share_in(&tx, &[ids.alice])
            .await?
            .is_empty()
    );
    tx.rollback().await?;
    Ok(())
}

async fn assert_read_errors_propagate(ids: &AccountsFixture) -> Result<()> {
    let guard = sqlite()?;
    let options =
        DatabaseOptions::from_url(Secret::from(format!("sqlite://{}", guard.path().display())))?;
    let unmigrated = Database::connect(&options).await?;
    let conn = unmigrated.connection();
    assert!(
        notification_accounts_in(conn, ids.org_a, &[ids.bob_org_a_person])
            .await
            .is_err()
    );
    assert!(
        notification_tenant_links_in(conn, &[ids.bob])
            .await
            .is_err()
    );
    assert!(deleting_accounts_in(conn, &[ids.bob]).await.is_err());
    assert!(account_time_zones_in(conn, &[ids.bob]).await.is_err());
    assert!(personal_namespaces_in(conn, &[ids.bob]).await.is_err());
    assert!(
        account_email_states_in(conn, &[email_read(ids.bob, AccountEmailLookup::Status)])
            .await
            .is_err()
    );
    assert!(account_ids_page_in(conn, None, 10).await.is_err());
    let tx = unmigrated.begin_write().await?;
    assert!(
        lock_live_accounts_key_share_in(&tx, &[ids.bob])
            .await
            .is_err()
    );
    tx.rollback().await?;
    unmigrated.connection().clone().close().await?;
    Ok(())
}

impl AccountsFixture {
    async fn carol_p(&self, conn: &DatabaseConnection) -> Result<Uuid> {
        let map = personal_namespaces_in(conn, &[self.carol]).await?;
        Ok(map[&self.carol].0)
    }
}

async fn find_carol_person(conn: &DatabaseConnection, ids: &AccountsFixture) -> Result<Uuid> {
    let links = notification_tenant_links_in(conn, &[ids.carol]).await?;
    links[&ids.carol]
        .iter()
        .find(|(tenant, _)| *tenant == ids.org_a)
        .map(|(_, person)| *person)
        .context("carol org_a person")
}

async fn find_carol_personal(conn: &DatabaseConnection, ids: &AccountsFixture) -> Result<Uuid> {
    let map = personal_namespaces_in(conn, &[ids.carol]).await?;
    Ok(map[&ids.carol].1)
}

fn email_read(account_id: Uuid, lookup: AccountEmailLookup) -> AccountEmailRead {
    AccountEmailRead::builder()
        .account_id(account_id)
        .lookup(lookup)
        .build()
}

fn verified(address: &str) -> AccountEmailState {
    AccountEmailState::Verified {
        address: Secret::from(address.to_owned()),
    }
}

fn padded_ids(real: &[Uuid]) -> Vec<Uuid> {
    let mut ids: BTreeSet<Uuid> = real.iter().copied().collect();
    while ids.len() < CHUNK_COUNT {
        ids.insert(Uuid::now_v7());
    }
    ids.into_iter().collect()
}

fn sorted_links(pairs: &[(Uuid, Uuid)]) -> Vec<(Uuid, Uuid)> {
    let mut links = pairs.to_vec();
    links.sort_unstable();
    links
}
