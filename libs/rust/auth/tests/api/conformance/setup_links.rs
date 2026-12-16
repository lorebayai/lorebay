use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    ClaimsConfig, NewSetupLink, OrgRole, SetupLinkAcceptance, SetupLinkError, SetupLinkJoined,
    SetupLinkUsed, SetupLinkUsedCallback, accept_setup_link_in_transaction, create_setup_link,
    create_setup_link_in_transaction, delete_account, keyed_hash, normalized_address, org_role_in,
    read_setup_link_in,
};
use lorebay_core::{
    ActorChannel, AllowAll, Allowance, CallContext, Caller, CallerPolicy, ChangeConsumer, Event,
    PersonAddOffer, PersonAddVia, WriteOperation,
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

type Use = (Uuid, Uuid, Uuid, &'static str);

#[derive(Default)]
struct UsedLinks {
    refuse: AtomicBool,
    uses: Mutex<Vec<(Use, String)>>,
}

impl SetupLinkUsedCallback for UsedLinks {
    fn setup_link_used<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        used: &'a SetupLinkUsed<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            save(tx, Uuid::now_v7()).await?;
            let (joined, person) = match used.joined {
                SetupLinkJoined::Added(person) => ("added", person.id.clone()),
                SetupLinkJoined::AlreadyIn(person) => ("already_in", person.id.clone()),
            };
            let used = (used.tenant_id, used.link, used.account_id, joined);
            self.uses.lock().await.push((used, person));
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
        let rules = setup_link_rule(host.offer);
        let state = driver.host_state(host.clone(), rules)?;
        for (callback_refuse, consumer_refuse) in [(true, false), (false, true), (false, false)] {
            used.refuse.store(callback_refuse, Ordering::SeqCst);
            host.consumer_refuse
                .store(consumer_refuse, Ordering::SeqCst);
            let result = async {
                let tx = state.database.begin_write().await?;
                let request = request(org, account, link.id, link.revision);
                let outcome = accept_setup_link_in_transaction(&state, &tx, request).await?;
                state
                    .library
                    .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
                    .await
            }
            .await;
            let committed = !callback_refuse && !consumer_refuse;
            assert_eq!(result.is_ok(), committed);
            let read = begin_read(state.database.connection()).await?;
            let view = read_setup_link_in(&read, &state, org, link.id, Some(account)).await?;
            assert_eq!(view.ended, committed);
            read.commit().await?;
            assert_eq!(host_row_count(&state).await?, 2 * i64::from(committed));
            let people = driver.people_in(&org.to_string()).await?;
            assert_eq!(people.len(), usize::from(committed));
        }
        // Three uses: the callback also ran before the consumer that refused.
        let uses = used.uses.lock().await.clone();
        assert_eq!(uses.len(), 3);
        assert!(
            uses.iter()
                .all(|used| used.0 == (org, link.id, account, "added"))
        );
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
async fn setup_link_accept_by_existing_member_answers_already_in_without_person_added() -> Result<()>
{
    with_database(async |db| {
        let (driver, used, org, account) = fixture(db).await?;
        let state = driver.state();
        let mut expected = Vec::new();
        for role in [OrgRole::Admin, OrgRole::Member] {
            let link = create_setup_link(state, offer(org, role)).await?;
            let request = request(org, account, link.id, link.revision);
            if role == OrgRole::Member {
                used.refuse.store(true, Ordering::SeqCst);
                let tx = state.database.begin_write().await?;
                let refused = accept_setup_link_in_transaction(state, &tx, request.clone()).await;
                assert!(matches!(refused, Err(SetupLinkError::Internal(_))));
                tx.rollback().await?;
                assert_eq!(host_row_count(state).await?, 1);
            }
            let tx = state.database.begin_write().await?;
            let outcome = accept_setup_link_in_transaction(state, &tx, request.clone()).await?;
            let (joined, person) = match outcome.value.joined {
                SetupLinkJoined::Added(person) => ("added", person),
                SetupLinkJoined::AlreadyIn(person) => {
                    assert!(outcome.records.is_empty());
                    ("already_in", person)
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
            let tx = state.database.begin_write().await?;
            let ended = accept_setup_link_in_transaction(state, &tx, request).await;
            assert!(matches!(ended, Err(SetupLinkError::Ended)));
            tx.rollback().await?;
            expected.push(((org, link.id, account, joined), person.id));
        }
        let mut uses = used.uses.lock().await.clone();
        assert_eq!((uses.len(), host_row_count(state).await?), (3, 2));
        uses.dedup();
        assert_eq!(uses, expected);
        assert_eq!(driver.people_in(&org.to_string()).await?.len(), 1);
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
