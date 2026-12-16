use std::collections::{HashMap, HashSet};

use anyhow::Result;
use chrono::{DateTime, Utc};
use lorebay_auth::{
    AccountEmailLookup::{self, Status, VerifiedAddress},
    AccountEmailRead,
    AccountEmailState::{Active, Deleting, Gone, Unverified, Verified},
    AccountInbound, ProfileChange, account_email_states_in, account_ids_page_in,
    account_time_zones_in, change_profile, delete_account, deleting_accounts_in,
    lock_live_accounts_key_share_in, notification_accounts_in, notification_tenant_links_in,
    personal_namespaces_in,
};
use lorebay_database::Database;
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, TestDatabase, past_org_id, person_id_in, probe_nowait, with_database,
};

const CHUNK_COUNT: usize = 505;

struct User {
    id: Uuid,
    personal: (Uuid, Uuid),
    org_a: Uuid,
}

#[tokio::test]
async fn notification_reads_preserve_historical_links_and_deletion() -> Result<()> {
    with_database(async |db| {
        let h = AuthHarness::new(db).await?;
        let (org_a, users) = seed_accounts(&h).await?;
        let [a, b, _k] = &users;
        let c = h.state.database.connection();
        assert_chunked_links_and_attrs(c, org_a, &users).await?;
        assert_email_states(c, &users).await?;
        assert_paging_and_locks(db, &h.state.database, &users).await?;

        h.apply_users(org_a, "org-a", &["bob", "carol"]).await?;
        assert_eq!(
            notification_accounts_in(c, org_a, &[a.org_a, b.org_a]).await?,
            HashMap::from([(a.org_a, a.id), (b.org_a, b.id)])
        );
        let links = notification_tenant_links_in(c, &[a.id]).await?;
        assert_eq!(links[&a.id], sorted([(org_a, a.org_a), a.personal]));

        delete_account(&h.state, a.id).await?;
        let del = deleting_accounts_in(c, &[a.id, b.id]).await?;
        assert_eq!(del, HashSet::from([a.id]));
        let reqs = [
            read(a.id, Status),
            read(a.id, VerifiedAddress),
            read(b.id, VerifiedAddress),
        ];
        let states = account_email_states_in(c, &reqs).await?;
        assert_eq!((&states[&a.id], &states[&b.id]), (&Deleting, &Unverified));
        Ok(())
    })
    .await
}

async fn user(h: &AuthHarness, org: Uuid, name: &str) -> Result<User> {
    let p = Uuid::parse_str(&h.personal_tenant(name).await?.id)?;
    Ok(User {
        id: h.account_id_from_records(&p.to_string())?,
        personal: (p, person_id_in(h, p, name).await?),
        org_a: person_id_in(h, org, name).await?,
    })
}

async fn seed_accounts(h: &AuthHarness) -> Result<(Uuid, [User; 3])> {
    let org_a = past_org_id(1);
    h.create_org(org_a, "org-a").await?;
    h.apply_users(org_a, "org-a", &["alice", "bob", "carol"])
        .await?;
    let users = [
        user(h, org_a, "alice").await?,
        user(h, org_a, "bob").await?,
        user(h, org_a, "carol").await?,
    ];
    AccountInbound::new(h.state.clone())
        .change_account_email(users[0].id, "alice@example.com", Utc::now())
        .await?;
    let tz = ProfileChange::builder()
        .time_zone("Europe/Berlin".to_owned())
        .build();
    change_profile(&h.state, users[0].id, tz).await?;
    let tx = h.state.database.begin_write().await?;
    let upd = Query::update()
        .table(Alias::new("account"))
        .value(Alias::new("email"), "carol@example.com")
        .value(Alias::new("email_verified_at"), None::<DateTime<Utc>>)
        .and_where(Expr::col(Alias::new("id")).eq(users[2].id))
        .to_owned();
    tx.execute(&upd).await?;
    h.state.database.commit_write(tx).await?;
    Ok((org_a, users))
}

async fn assert_chunked_links_and_attrs(
    c: &DatabaseConnection,
    org_a: Uuid,
    users: &[User; 3],
) -> Result<()> {
    let [a, b, k] = users;
    let mut persons = padded();
    persons.extend([a.org_a, a.org_a, b.org_a]);
    assert_eq!(
        notification_accounts_in(c, org_a, &persons).await?,
        HashMap::from([(a.org_a, a.id), (b.org_a, b.id)])
    );
    let mut accts = padded();
    accts.extend([a.id, a.id, b.id, b.id, k.id]);
    let links = notification_tenant_links_in(c, &accts).await?;
    assert!(
        links.len() == 3
            && users
                .iter()
                .all(|u| links[&u.id] == sorted([(org_a, u.org_a), u.personal]))
    );
    assert!(deleting_accounts_in(c, &accts).await?.is_empty());

    let z = account_time_zones_in(c, &accts).await?;
    assert!(z.len() == 3 && z[&a.id] == "Europe/Berlin" && z[&b.id] == "UTC" && z[&k.id] == "UTC");
    let ns = personal_namespaces_in(c, &accts).await?;
    assert!(ns.len() == 3 && users.iter().all(|u| ns[&u.id] == u.personal));
    Ok(())
}

async fn assert_email_states(c: &DatabaseConnection, [a, b, k]: &[User; 3]) -> Result<()> {
    let missing = Uuid::now_v7();
    let mut reads: Vec<_> = padded()
        .into_iter()
        .map(|id| read(id, VerifiedAddress))
        .collect();
    let extra = [
        (a.id, Status),
        (a.id, VerifiedAddress),
        (b.id, Status),
        (k.id, VerifiedAddress),
        (missing, VerifiedAddress),
    ];
    reads.extend(extra.map(|(id, l)| read(id, l)));
    let s = account_email_states_in(c, &reads).await?;
    assert_eq!(s.len(), CHUNK_COUNT + 4);
    let exp = Verified {
        address: Secret::from("alice@example.com".to_owned()),
    };
    assert!((&s[&a.id], &s[&b.id], &s[&k.id], &s[&missing]) == (&exp, &Active, &Unverified, &Gone));
    let debug = format!("{:?}", s[&a.id]);
    assert!(debug == "Verified { .. }" && !debug.contains("alice@example.com"));
    Ok(())
}

async fn assert_paging_and_locks(
    db: &TestDatabase,
    database: &Database,
    [a, b, k]: &[User; 3],
) -> Result<()> {
    let c = database.connection();
    let first = account_ids_page_in(c, None, 2).await?;
    let second = account_ids_page_in(c, first.last().copied(), 2).await?;
    let third = account_ids_page_in(c, second.last().copied(), 2).await?;
    assert!(third.is_empty());
    let mut expected = vec![a.id, b.id, k.id];
    expected.sort();
    assert_eq!([first.as_slice(), second.as_slice()].concat(), expected);

    let mut batch = padded();
    batch.extend([a.id, a.id, b.id, k.id]);
    let tx = database.begin_write().await?;
    let z = lock_live_accounts_key_share_in(&tx, &batch).await?;
    assert!(z.len() == 3 && z[&a.id] == "Europe/Berlin" && z[&b.id] == "UTC" && z[&k.id] == "UTC");
    if let Some(obs) = &db.observer {
        assert!(!probe_nowait(obs, "account", ("id", a.id), LockType::Update).await?);
        assert!(probe_nowait(obs, "account", ("id", a.id), LockType::KeyShare).await?);
    }
    tx.rollback().await?;
    Ok(())
}

fn sorted(mut pairs: [(Uuid, Uuid); 2]) -> Vec<(Uuid, Uuid)> {
    pairs.sort_unstable();
    pairs.into()
}

fn read(account_id: Uuid, lookup: AccountEmailLookup) -> AccountEmailRead {
    AccountEmailRead::builder()
        .account_id(account_id)
        .lookup(lookup)
        .build()
}

fn padded() -> Vec<Uuid> {
    (0..CHUNK_COUNT).map(|_| Uuid::now_v7()).collect()
}
