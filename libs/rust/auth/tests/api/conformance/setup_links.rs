use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    ClaimsConfig, NewSetupLink, OrgRole, SetupLinkAcceptance, SetupLinkError, SetupLinkJoined,
    SetupLinkUsed, SetupLinkUsedCallback, accept_setup_link_in_transaction, create_setup_link,
    create_setup_link_in_transaction, delete_account, keyed_hash, normalized_address, org_role_in,
    preview_add_person, read_setup_link_in,
};
use lorebay_core::{
    ActorChannel, AllowAll, Allowance, CallContext, Caller, CallerPolicy, ChangeConsumer, Event,
    PersonAddOffer, PersonAddVia, Preview, TenantKind, WriteOperation, remove_person,
};
use lorebay_database::begin_read;
use lorebay_types::Secret;
use sea_orm::sea_query::Query;
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::json;
use tokio::sync::Mutex;
use uuid::Uuid;

use super::super::helpers::{TestDatabase, wait_for_events, with_database};
use super::driver::IdentityDriver;
use crate::org_creation::{TestHostRows, create_host_rows, host_row_count, setup_link_rule};

struct Host {
    offer: PersonAddOffer,
    consumer_refuse: AtomicBool,
}

#[derive(Default)]
struct UsedLinks {
    refuse: AtomicBool,
    uses: Mutex<Vec<(Uuid, Uuid, Uuid, bool)>>,
}

impl SetupLinkUsedCallback for UsedLinks {
    fn setup_link_used<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        used: &'a SetupLinkUsed<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            save(tx, Uuid::now_v7()).await?;
            let added = matches!(used.joined, SetupLinkJoined::Added(_));
            let seen = (used.tenant_id, used.link, used.account_id, added);
            self.uses.lock().await.push(seen);
            anyhow::ensure!(!self.refuse.swap(false, Ordering::SeqCst), "host refused");
            Ok(())
        })
    }
}

impl CallerPolicy for Host {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }
    fn allow<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        assert_eq!(call.caller.channel, Some(ActorChannel::Web));
        assert_eq!(call.person_add, Some(self.offer.via));
        Box::pin(async { Ok(Allowance::Allowed) })
    }
}

impl ChangeConsumer for Host {
    fn name(&self) -> &str {
        "setup_host"
    }
    fn in_write<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            for event in events.iter().filter(|event| event.kind == "person.added") {
                let PersonAddVia::SetupLink { id, .. } = self.offer.via else {
                    anyhow::bail!("setup offer")
                };
                assert_eq!(event.metadata["setup_link"], json!(id));
                assert_eq!(
                    event.actor.as_ref().context("actor")?.channel,
                    ActorChannel::Web
                );
                save(tx, id).await?;
                anyhow::ensure!(
                    !self.consumer_refuse.load(Ordering::SeqCst),
                    "consumer refused"
                );
            }
            Ok(())
        })
    }
}

async fn fixture(db: &TestDatabase) -> Result<(IdentityDriver, Arc<UsedLinks>, Uuid, Uuid)> {
    let used = Arc::new(UsedLinks::default());
    let driver = IdentityDriver::hosted(db, ClaimsConfig::default(), Some(used.clone())).await?;
    let account = driver
        .account_store()
        .check_password(None, "alice", &Secret::from("test-password".to_owned()))
        .await?;
    let account = Uuid::parse_str(&account.context("alice")?)?;
    let org = Uuid::now_v7();
    driver.create_org(org, "offer-org").await?;
    create_host_rows(driver.state()).await?;
    Ok((driver, used, org, account))
}

fn offer(org: Uuid, role: OrgRole) -> NewSetupLink {
    NewSetupLink::builder()
        .tenant_id(org)
        .role(role)
        .email(Some(" Alice@EXAMPLE.com ".to_owned()))
        .build()
}

fn request(org: Uuid, account: Uuid, link: Uuid, revision: i32) -> SetupLinkAcceptance {
    SetupLinkAcceptance::builder()
        .tenant_id(org)
        .account_id(account)
        .link(link)
        .revision(revision)
        .channel(ActorChannel::Web)
        .build()
}

async fn check_offer_view(
    driver: &IdentityDriver,
    org: Uuid,
    account: Uuid,
    id: Uuid,
) -> Result<()> {
    let other = Uuid::now_v7();
    driver.create_org(other, "other-offer-org").await?;
    let bob = driver
        .account_store()
        .check_password(None, "bob", &Secret::from("test-password".to_owned()))
        .await?;
    let bob = Uuid::parse_str(&bob.context("bob")?)?;
    let read = begin_read(driver.state().database.connection()).await?;
    assert!(matches!(
        read_setup_link_in(&read, driver.state(), other, id, Some(account)).await,
        Err(SetupLinkError::NotFound)
    ));
    for (account, eligible) in [
        (Some(account), true),
        (None, false),
        (Some(bob), false),
        (Some(Uuid::now_v7()), false),
    ] {
        let view = read_setup_link_in(&read, driver.state(), org, id, account).await?;
        assert_eq!((view.revision, view.role), (1, OrgRole::Member));
        assert!(!view.ended);
        assert_eq!(view.can_accept_without_code, eligible);
    }
    read.commit().await?;
    Ok(())
}

async fn save(tx: &DatabaseTransaction, id: Uuid) -> Result<()> {
    tx.execute(
        &Query::insert()
            .into_table(TestHostRows::Table)
            .columns([TestHostRows::Id])
            .values_panic([id.into()])
            .to_owned(),
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn setup_link_given_in_host_write_rolls_back_when_host_write_fails() -> Result<()> {
    with_database(async |db| {
        let (driver, _, org, account) = fixture(db).await?;
        let state = driver.state();
        let tx = state.database.begin_write().await?;
        let given =
            create_setup_link_in_transaction(state, &tx, offer(org, OrgRole::Member)).await?;
        save(&tx, given.value.id).await?;
        assert_eq!(given.records.len(), 1);
        assert_eq!(given.records[0].operation, WriteOperation::CreateSetupLink);
        assert!(!given.value.offer_changed);
        tx.rollback().await?;
        let read = begin_read(state.database.connection()).await?;
        assert!(matches!(
            read_setup_link_in(&read, state, org, given.value.id, Some(account)).await,
            Err(SetupLinkError::NotFound)
        ));
        read.commit().await?;
        assert_eq!(host_row_count(state).await?, 0);
        let normalized = normalized_address(" Alice@EXAMPLE.com ").context("address")?;
        assert_eq!(
            keyed_hash(state, "address", &normalized),
            state
                .identity
                .hash_key()
                .keyed_hash("address", "alice@example.com")
        );
        let link = create_setup_link(state, offer(org, OrgRole::Member)).await?;
        delete_account(state, account).await?;
        let read = begin_read(state.database.connection()).await?;
        let view = read_setup_link_in(&read, state, org, link.id, Some(account)).await?;
        assert!(!view.ended && !view.can_accept_without_code);
        read.commit().await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn setup_link_accept_in_host_write_commits_person_and_host_effects_together() -> Result<()> {
    with_database(async |db| {
        let (driver, used, org, account) = fixture(db).await?;
        let link = create_setup_link(driver.state(), offer(org, OrgRole::Member)).await?;
        let host = Arc::new(Host {
            offer: PersonAddOffer {
                account,
                role: OrgRole::Member,
                via: PersonAddVia::SetupLink {
                    id: link.id,
                    revision: link.revision,
                },
            },
            consumer_refuse: AtomicBool::new(false),
        });
        check_offer_view(&driver, org, account, link.id).await?;
        let (rules, _) = setup_link_rule(host.offer);
        let state = driver.host_state(host.clone(), rules)?;
        for consumer_refuse in [true, false] {
            host.consumer_refuse
                .store(consumer_refuse, Ordering::SeqCst);
            let tx = state.database.begin_write().await?;
            let outcome = accept_setup_link_in_transaction(
                &state,
                &tx,
                request(org, account, link.id, link.revision),
            )
            .await?;
            let seen = used.uses.lock().await.pop();
            assert_eq!(seen, Some((org, link.id, account, true)));
            let result = state
                .library
                .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
                .await;
            assert_eq!(result.is_err(), consumer_refuse);
            let read = begin_read(state.database.connection()).await?;
            let view = read_setup_link_in(&read, &state, org, link.id, Some(account)).await?;
            assert_eq!(view.ended, !consumer_refuse);
            read.commit().await?;
            let rows = 2 * i64::from(!consumer_refuse);
            assert_eq!(host_row_count(&state).await?, rows);
        }
        let events = wait_for_events(state.database.connection(), 1, |event| {
            event.tenant_id == Some(org) && event.kind == "person.added"
        })
        .await?;
        assert_eq!(events.len(), 1);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn add_person_names_setup_link_in_write_ask() -> Result<()> {
    with_database(async |db| {
        let (driver, _, org, account) = fixture(db).await?;
        let state = driver.state();
        let first = check_setup_asks(&driver, org, account, None, false).await?;
        state
            .library
            .run_write(async |write| remove_person(write, &org.to_string(), &first).await)
            .await?;
        check_setup_asks(&driver, org, account, Some(&first), false).await?;
        check_setup_asks(&driver, org, account, Some(&first), true).await?;
        driver.finish().await
    })
    .await
}

async fn check_setup_asks(
    driver: &IdentityDriver,
    org: Uuid,
    account: Uuid,
    previous: Option<&str>,
    active: bool,
) -> Result<String> {
    let role = if previous.is_some() {
        OrgRole::Admin
    } else {
        OrgRole::Member
    };
    let link = create_setup_link(driver.state(), offer(org, role)).await?;
    let host = Arc::new(Host {
        offer: PersonAddOffer {
            account,
            role,
            via: PersonAddVia::SetupLink {
                id: link.id,
                revision: link.revision,
            },
        },
        consumer_refuse: AtomicBool::new(false),
    });
    let (rules, asks) = setup_link_rule(host.offer);
    let state = driver.host_state(host.clone(), rules)?;
    let accepted = request(org, account, link.id, link.revision);
    check_setup_preview(&state, &accepted).await?;
    let tx = state.database.begin_write().await?;
    let result = accept_setup_link_in_transaction(&state, &tx, accepted).await?;
    let person = match (active, result.value.joined) {
        (false, SetupLinkJoined::Added(person)) | (true, SetupLinkJoined::AlreadyIn(person)) => {
            person
        }
        _ => anyhow::bail!("preview must leave the offered link usable"),
    };
    state
        .library
        .finish_write(tx, &result.records, result.rate_limit_reservation)
        .await?;
    let asks = asks.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(
        asks.iter().map(|ask| ask.preview).collect::<Vec<_>>(),
        if active { &[][..] } else { &[true, false] }
    );
    for ask in asks.iter() {
        assert_eq!(
            (ask.operation, ask.space.as_deref(), ask.offer),
            (WriteOperation::AddPerson, None, host.offer)
        );
        let caller = ask.caller.as_ref().context("setup offer's caller")?;
        assert_eq!(caller.tenant_kind, TenantKind::Org);
        assert_eq!(caller.tenant_id, org.to_string());
        assert_eq!(caller.channel, Some(ActorChannel::Web));
        if let Some(id) = previous {
            assert_eq!(caller.person_id(), id, "returning people keep their ID");
        }
    }
    Ok(person.id)
}

async fn check_setup_preview(
    state: &lorebay_auth::AuthState,
    request: &SetupLinkAcceptance,
) -> Result<()> {
    let read = begin_read(state.database.connection()).await?;
    let mut invalid = request.clone();
    invalid.code = Some(Secret::from("invalid-code".to_owned()));
    assert!(matches!(
        preview_add_person(state, &read, &invalid).await,
        Err(SetupLinkError::NotFound)
    ));
    assert_eq!(
        preview_add_person(state, &read, request).await?,
        Preview::default()
    );
    read.commit().await?;
    Ok(())
}

#[tokio::test]
async fn setup_link_accept_by_existing_member_answers_already_in_without_person_added() -> Result<()>
{
    with_database(async |db| {
        let (driver, used, org, account) = fixture(db).await?;
        let state = driver.state();
        let mut expected = Vec::new();
        for role in [OrgRole::Admin, OrgRole::Member] {
            let link = create_setup_link(state, offer(org, role)).await?;
            expected.extend([(org, link.id, account, role == OrgRole::Admin); 2]);
            let request = request(org, account, link.id, link.revision);
            used.refuse.store(true, Ordering::SeqCst);
            let tx = state.database.begin_write().await?;
            let refused = accept_setup_link_in_transaction(state, &tx, request.clone()).await;
            assert!(matches!(refused, Err(SetupLinkError::Internal(_))));
            tx.rollback().await?;
            let tx = state.database.begin_write().await?;
            let outcome = accept_setup_link_in_transaction(state, &tx, request).await?;
            let person = match outcome.value.joined {
                SetupLinkJoined::Added(person) => person,
                SetupLinkJoined::AlreadyIn(person) => {
                    assert!(outcome.records.is_empty());
                    person
                }
            };
            assert_eq!(
                org_role_in(&tx, &org.to_string(), &person.id).await?.role,
                Some(OrgRole::Admin)
            );
            state
                .library
                .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
                .await?;
        }
        assert_eq!(*used.uses.lock().await, expected);
        assert_eq!(host_row_count(state).await?, 2);
        let events = driver.take_events();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == "person.added")
                .count(),
            1
        );
        driver.finish().await
    })
    .await
}
