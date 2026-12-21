use lorebay_core::StorageOrigin;
use std::slice::from_ref;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::{AuthState, NewOrg, create_org, create_org_in_write};
use lorebay_core::{
    AllowAll, Allowance, CREATOR_ACCOUNT_ID, Caller, ChangeConsumer, Entitlements,
    EntitlementsCapabilities, Event, FreedBytes, Limit, LimitSubject, NewSpace, PersonAddOffer,
    Position, Preview, StoreAsk, TENANT_CREATED, TENANT_KIND, TenantDetails, TenantKind, WriteAsk,
    WriteOperation, WriteSubject, person_by_id, person_matches_identity, read_space,
    tenant_slug_availability, tenants_by_id,
};
use lorebay_database::begin_read;
use sea_orm::sea_query::{Asterisk, ColumnDef, Expr, ExprTrait, Query, Table};
use sea_orm::{ConnectionTrait, DatabaseExecutor, DatabaseTransaction, DeriveIden};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::helpers::{AuthHarness, TestDatabase, wait_for_events, with_database};

#[derive(DeriveIden)]
pub(super) enum TestHostRows {
    Id,
    Table,
}
const HOST_FAILURE: &str = "host write failed";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CreationHost {
    creator: Uuid,
    #[builder(default = None)]
    setup_offer: Option<PersonAddOffer>,
    result: Result<(), &'static str>,
    asked: Arc<AtomicBool>,
    events: Arc<Mutex<Vec<Event>>>,
    setup_asks: Arc<Mutex<Vec<SetupAsk>>>,
}

#[derive(Debug)]
pub(super) struct SetupAsk {
    pub(super) preview: bool,
    pub(super) operation: WriteOperation,
    pub(super) caller: Option<Caller>,
    pub(super) space: Option<String>,
    pub(super) offer: PersonAddOffer,
}

pub(super) fn setup_link_rule(
    offer: PersonAddOffer,
) -> (Arc<dyn Entitlements>, Arc<Mutex<Vec<SetupAsk>>>) {
    let setup_asks = Arc::default();
    let host = Arc::new(CreationHost {
        creator: offer.account,
        result: Ok(()),
        asked: Arc::default(),
        events: Arc::default(),
        setup_offer: Some(offer),
        setup_asks: Arc::clone(&setup_asks),
    });
    (host, setup_asks)
}

impl CreationHost {
    fn record_setup_ask(&self, ask: &WriteAsk<'_>, offer: PersonAddOffer, preview: bool) {
        assert_eq!(ask.subject, Some(WriteSubject::AddPerson(offer)));
        self.setup_asks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(SetupAsk {
                preview,
                operation: ask.operation,
                caller: ask.caller.cloned(),
                space: ask.space_id.map(str::to_owned),
                offer,
            });
    }
}

impl Entitlements for CreationHost {
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        if let Some(offer) = self.setup_offer {
            return Box::pin(async move {
                self.record_setup_ask(ask, offer, false);
                let caller = ask.caller.context("joiner")?;
                assert!(
                    person_by_id(transaction, &caller.tenant_id, caller.person_id())
                        .await?
                        .is_none_or(|person| person.removed_at.is_some()),
                    "the host authorizes the addition before Core opens membership"
                );
                Ok(Allowance::Allowed)
            });
        }
        assert_eq!(ask.operation, WriteOperation::CreateTenant);
        assert_eq!(ask.subject, Some(WriteSubject::Account(self.creator)));
        assert_eq!(ask.space_id, None);
        assert!(
            ask.caller
                .is_some_and(|caller| caller.account_id == Some(self.creator.to_string())
                    && caller.tenant_kind == TenantKind::Org)
        );
        self.asked.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(Allowance::Allowed) })
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
            operations: if self.setup_offer.is_some() {
                &[WriteOperation::AddPerson]
            } else {
                &[WriteOperation::CreateTenant]
            },
        }
    }

    fn audit_enabled<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        tenant: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        AllowAll.audit_enabled(db, tenant, at)
    }

    fn limits<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        AllowAll.limits(db, subject)
    }

    fn preview<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        if let Some(offer) = self.setup_offer {
            self.record_setup_ask(ask, offer, true);
        }
        AllowAll.preview(db, ask)
    }

    fn check_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        AllowAll.check_store(tx, store)
    }

    fn settle_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.settle_store(tx, id, size, origin)
    }

    fn free_bytes<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.free_bytes(tx, freed, origin)
    }
}

impl ChangeConsumer for CreationHost {
    fn name(&self) -> &str {
        "creation_host"
    }

    fn in_write<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            assert!(self.asked.load(Ordering::SeqCst));
            let event = tenant_created(events)?;
            assert_eq!(event.metadata[CREATOR_ACCOUNT_ID], json!(self.creator));
            assert_eq!(event.metadata[TENANT_KIND], "org");
            assert!(events.iter().all(|e| e.position != Position::START));
            assert_eq!(events.len(), 3);
            tx.execute(
                &Query::insert()
                    .into_table(TestHostRows::Table)
                    .columns([TestHostRows::Id])
                    .values_panic([event.tenant_id.context("missing tenant")?.into()])
                    .values_panic([event
                        .actor
                        .as_ref()
                        .context("missing actor")?
                        .person_id
                        .into()])
                    .to_owned(),
            )
            .await?;
            *self.events.lock().unwrap_or_else(PoisonError::into_inner) = events.to_vec();
            self.result.map_err(anyhow::Error::msg)
        })
    }
}

#[tokio::test]
async fn create_org_rolls_back_first_space_and_host_rows_when_host_write_fails() -> Result<()> {
    with_database(async |db| {
        let (harness, host) = setup(db, Err(HOST_FAILURE)).await?;
        let auth = &harness.state;
        let tx = auth.database.begin_write().await?;
        let outcome = auth
            .library
            .run_write_in_transaction(&tx, async |write| {
                create_org_in_write(write, org(host.creator)?)
                    .await
                    .map_err(anyhow::Error::from)
            })
            .await?;
        let error = auth
            .library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await
            .unwrap_err();
        assert_eq!(error.root_cause().to_string(), HOST_FAILURE);
        let created = outcome.value;
        assert!(created.space.is_some());
        let read = begin_read(auth.database.connection()).await?;
        assert!(
            tenants_by_id(&read, from_ref(&created.tenant.id))
                .await?
                .is_empty()
        );
        assert!(
            tenant_slug_availability(&read, &"new-org".to_owned().try_into()?)
                .await?
                .available
        );
        assert!(!person_matches_identity(&read, &created.person.id, None).await?);
        read.commit().await?;
        assert_eq!(host_row_count(auth).await?, 0);
        let caller = outcome.records[0].caller.as_ref().unwrap();
        assert_eq!(
            read_space(&auth.library, caller, "team")
                .await
                .unwrap_err()
                .code(),
            "not_found.generic"
        );
        let plain = harness.with_entitlements(auth, Arc::new(AllowAll))?;
        let committed = create_org(&plain, org(host.creator)?).await?;
        // A later visible creation puts the failed append behind the committed prefix.
        let events = wait_for_events(auth.database.connection(), 1, |event| {
            event.tenant_id.is_some_and(|id| {
                id.to_string() == created.tenant.id || id.to_string() == committed.tenant.id
            })
        })
        .await?;
        assert!(
            events
                .iter()
                .all(|event| event.tenant_id.unwrap().to_string() == committed.tenant.id)
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_org_names_creating_account_and_kind_in_write_ask_and_event() -> Result<()> {
    with_database(async |db| {
        let (harness, host) = setup(db, Ok(())).await?;
        let auth = &harness.state;
        let tx = auth.database.begin_write().await?;
        let outcome = auth
            .library
            .run_write_in_transaction(&tx, async |write| {
                create_org_in_write(write, org(host.creator)?)
                    .await
                    .map_err(anyhow::Error::from)
            })
            .await?;
        auth.library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        let created = outcome.value;
        assert_eq!(harness.people_in(&created.tenant.id).await?.len(), 1);
        assert_eq!(host_row_count(auth).await?, 2);
        let caller = outcome.records[0].caller.as_ref().unwrap();
        let space = read_space(&auth.library, caller, "team").await?;
        assert_eq!(space.id, created.space.as_ref().unwrap().id);
        let events = wait_for_events(auth.database.connection(), 3, |e| {
            e.kind == TENANT_CREATED.name
        })
        .await?;
        let personal = harness.personal_tenant("alice").await?;
        for event in &events {
            let id = event.tenant_id.unwrap().to_string();
            let own = id == created.tenant.id;
            assert!(event.account_id.is_none());
            assert_eq!(event.schema_version, 1);
            let account = if own || id == personal.id {
                json!(host.creator)
            } else {
                json!(null)
            };
            assert_eq!(event.metadata[CREATOR_ACCOUNT_ID], account);
            assert_eq!(
                event.metadata[TENANT_KIND],
                if id == personal.id { "personal" } else { "org" }
            );
            assert_eq!(
                event
                    .actor
                    .as_ref()
                    .map(|actor| actor.person_id.to_string()),
                own.then(|| created.person.id.clone())
            );
            let record = event.refs.record.as_ref().unwrap();
            assert_eq!(record.kind, "tenant");
            assert_eq!(record.id, event.tenant_id.unwrap());
        }
        let observed = host.events.lock().unwrap();
        let event = tenant_created(&observed)?;
        assert_eq!(events.iter().find(|e| e.id == event.id), Some(event));
        Ok(())
    })
    .await
}

async fn setup(
    db: &TestDatabase,
    result: Result<(), &'static str>,
) -> Result<(AuthHarness, Arc<CreationHost>)> {
    let mut harness = AuthHarness::with_people(db, &["alice"]).await?;
    let personal = harness.personal_tenant("alice").await?;
    let host = Arc::new(CreationHost {
        creator: harness.account_id_from_records(&personal.id)?,
        setup_offer: None,
        result,
        asked: Arc::default(),
        events: Arc::default(),
        setup_asks: Arc::default(),
    });
    create_host_rows(&harness.state).await?;
    Arc::get_mut(&mut harness.parts)
        .context("shared harness")?
        .insert(host.clone() as Arc<dyn Entitlements>);
    harness
        .configure(
            harness.state.config.clone(),
            harness.store.clone(),
            vec![host.clone()],
        )
        .await?;
    Ok((harness, host))
}

fn org(creator: Uuid) -> Result<NewOrg> {
    Ok(NewOrg {
        creator,
        details: TenantDetails::new("New org".into(), "new-org".to_owned().try_into()?)?,
        first_space: Some(NewSpace::new("Team".into(), Some("team".into()))?),
    })
}

fn tenant_created(events: &[Event]) -> Result<&Event> {
    events
        .iter()
        .find(|event| event.kind == TENANT_CREATED.name)
        .context("missing creation")
}

pub(super) async fn create_host_rows(auth: &AuthState) -> Result<()> {
    let tx = auth.database.begin_write().await?;
    tx.execute(
        &Table::create()
            .table(TestHostRows::Table)
            .col(ColumnDef::new(TestHostRows::Id).uuid().primary_key())
            .to_owned(),
    )
    .await?;
    auth.database.commit_write(tx).await?;
    Ok(())
}

pub(super) async fn host_row_count(auth: &AuthState) -> Result<i64> {
    let tx = begin_read(auth.database.connection()).await?;
    let query = Query::select()
        .expr(Expr::col(Asterisk).count())
        .from(TestHostRows::Table)
        .to_owned();
    let count = tx
        .query_one(&query)
        .await?
        .context("missing count")?
        .try_get_by_index(0)?;
    tx.commit().await?;
    Ok(count)
}
