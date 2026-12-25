use lorebay_core::{
    AgentAdmissionInput, AgentIdentity, AskApproval, AskQuestion, Caller, LibraryState, OrgRole,
    Position, SpaceRole, TenantKind, add_space_member, admit_named_agent, agent_join_code,
    ask_approval, ask_question, people_in_tenant, read_events,
};
use lorebay_notifications::list_deliveries;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::RangeInclusive;
use std::slice::from_ref;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use futures_util::{FutureExt, StreamExt};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Applied, ChangeConsumer, Event, EventWake, FactsReader,
    HandlerFailure, Hint, LiveBus, LiveBusCapabilities, LiveMessage, LogConsumerJob, LogHandler,
    Presence, Scope, UNSUPPORTED_VERSION, moment_facts, parked_events,
};
use lorebay_database::{Database, DatabaseTimeout};
use lorebay_jobs::{JobRunner, RunningJobs};
use lorebay_live::InProcessLiveBus;
use lorebay_messages::AccountLanguage;
use lorebay_notifications::{
    AccountEmailRead, AccountEmailState, AccountStop, CurrentNotification, EmailLookup, EmailPace,
    EmailRule, IdenticalAsk, InboxQuery, NOTIFICATIONS_CONSUMER, NoNotifier, NotificationCandidate,
    NotificationClass, NotificationConsumer, NotificationReadKind, NotificationReader,
    NotificationSource, NotificationType, Notifier, PipelineSettings, RecipientDirectory,
    SIGN_IN_SECURITY, TypeRegistry, core_types, list_inbox,
};
use lorebay_types::{Parts, SystemClock};
use sea_orm::DatabaseTransaction;
use serde_json::{Map, json};
use thiserror::Error;
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{
    CapturingNotifier, TestDatabase, WAIT, append_positioned, moment, released, seed_directory,
    take_hints, until, with_database,
};
use super::rebuild::{RunEnd, run_observed};

#[tokio::test]
async fn pipeline_resyncs_committed_recipients_when_outbox_is_empty() -> Result<()> {
    with_database(async |db| {
        resync_parts(db, None, &[500, 502]).await?;
        resync_parts(db, Some(501..=1000), &[500, 1000, 1002]).await
    })
    .await
}

async fn resync_parts(
    db: &TestDatabase,
    deleting: Option<RangeInclusive<u128>>,
    part_ends: &[u128],
) -> Result<()> {
    let database = &db.database;
    let last = *part_ends.last().context("missing final account")?;
    let (original, mut directory) = fan_out(last)?;
    let deleting: HashSet<_> = deleting
        .into_iter()
        .flatten()
        .map(Uuid::from_u128)
        .collect();
    directory.deleting.clone_from(&deleting);
    let bus = Arc::new(InProcessLiveBus::default());
    seed_directory(db, original.tenant_id, &directory).await?;
    let consumer = consumer(core_types(), directory, bus.clone(), 0)?;
    db.register(consumer.clone()).await?;
    let events = append_positioned(database, &[original]).await?;
    let event = &events[0];
    let read = consumer.read(database, &events).await?;
    let mut inbox = bus.subscribe().await?;
    let mut after = None;
    let mut start = 1;
    for &end in part_ends {
        let next = (end < last).then(|| Uuid::from_u128(end));
        let applied = commit_part(database, &consumer, event, &read, after).await?;
        assert_eq!(
            applied,
            next.map_or(Applied::Done, |last_recipient| Applied::Part {
                last_recipient
            }),
            "the cursor covers the highest processed account even when it is deleting"
        );
        let expected = active_accounts(start..=end, &deleting);
        assert_eq!(
            hints_for(&mut inbox, "inbox", expected.len()).await?,
            expected,
            "the cursor advances over exactly the accounts in this part"
        );
        assert!(
            inbox.next().now_or_never().is_none(),
            "advancing over deleting accounts produces no Inbox hint"
        );
        after = next;
        start = end + 1;
    }
    let mut recovered = bus.subscribe().await?;
    let replacement = consumer_without_types(bus)?;
    replacement.resync(database, &events).await?;
    let expected = active_accounts(1..=last, &deleting);
    assert_eq!(
        hints_for(&mut recovered, "resync", expected.len()).await?,
        expected,
        "a retired event schema needs resync for exactly the accounts with surviving updates"
    );
    assert!(
        recovered.next().now_or_never().is_none(),
        "recovery must not resync nonrecipients or repeat a scope"
    );
    Ok(())
}

fn active_accounts(ids: RangeInclusive<u128>, deleting: &HashSet<Uuid>) -> BTreeSet<Uuid> {
    ids.map(Uuid::from_u128)
        .filter(|id| !deleting.contains(id))
        .collect()
}

#[tokio::test]
async fn pipeline_omits_hints_when_moment_writes_no_inbox_update() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let bus = Arc::new(InProcessLiveBus::default());
        let consumer = consumer(
            optional_inbox_types()?,
            Directory::default(),
            bus.clone(),
            0,
        )?;
        db.register(consumer.clone()).await?;
        let mut unsupported = sign_in("account.signed_in", false, 904)?;
        unsupported.schema_version = 2;
        let events = append_positioned(
            database,
            &[
                sign_in("example.gated", false, 901)?,
                sign_in("example.email", false, 902)?,
                sign_in("account.signed_in", true, 903)?,
                unsupported.clone(),
                sign_in("account.signed_in", false, 905)?,
            ],
        )
        .await?;
        let mut stream = bus.subscribe().await?;
        let jobs = run(db, consumer.clone()).await?;
        let projected = hints_for(&mut stream, "inbox", 1).await;
        jobs.stop().await;
        assert_eq!(
            projected?,
            BTreeSet::from([Uuid::from_u128(905)]),
            "a known raising moment proceeds after the omitted events"
        );
        let parked = parked_events(database.connection(), NOTIFICATIONS_CONSUMER).await?;
        assert!(
            matches!(parked.as_slice(), [row] if row.event_id == unsupported.id
                && row.error == UNSUPPORTED_VERSION && row.applied_at.is_none()),
            "a newer schema parks without raising an update or blocking later accounts"
        );
        for id in 901..=904 {
            let query = InboxQuery::builder()
                .account_id(Uuid::from_u128(id))
                .tenant_id(Uuid::now_v7())
                .limit(10_u64)
                .build();
            assert!(
                list_inbox(database.connection(), &query).await?.is_empty(),
                "an omitted moment stores no Inbox update"
            );
        }
        consumer.resync(database, &events[..4]).await?;
        assert!(
            stream.next().now_or_never().is_none(),
            "gated, email-only, nonraising and unsupported moments have no Inbox effect to recover"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn pipeline_resync_returns_bus_failure_with_its_source() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let bus = Arc::new(InProcessLiveBus::default());
        let consumer = consumer(core_types(), Directory::default(), bus.clone(), 0)?;
        db.register(consumer.clone()).await?;
        let events = append_positioned(database, &[account_event(1)?]).await?;
        let read = consumer.read(database, &events).await?;
        commit_part(database, &consumer, &events[0], &read, None).await?;

        let failing = consumer_without_types(Arc::new(FailingPublish(bus)))?;
        let error = failing
            .resync(database, &events)
            .await
            .expect_err("a failed publish must prevent acknowledgment");
        let failure = error
            .downcast_ref::<HandlerFailure>()
            .context("recovery lost the Host's failure")?;
        assert_eq!(
            (failure.code, failure.step),
            ("example_bus_unready", Some("publish")),
            "the bus can identify its failed step"
        );
        assert!(
            error.chain().any(|cause| cause.is::<DatabaseTimeout>()),
            "the caller can classify the underlying database timeout"
        );
        Ok(())
    })
    .await
}

#[derive(Clone, Default)]
pub(super) struct Directory {
    pub accounts: HashMap<Uuid, Uuid>,
    pub deleting: HashSet<Uuid>,
    pub stops: Arc<RwLock<HashMap<Uuid, AccountStop>>>,
    pub personal: HashMap<Uuid, (Uuid, Uuid)>,
    pub personal_failure: Option<HandlerFailure>,
    pub zones: Arc<RwLock<HashMap<Uuid, String>>>,
    pub zone_failure: Option<HandlerFailure>,
    pub slugs_failure: Option<HandlerFailure>,
    pub addresses: HashMap<Uuid, String>,
    pub current: HashMap<(Uuid, Uuid), CurrentNotification>,
    pub unavailable_reader: Arc<RwLock<Option<Uuid>>>,
    pub unavailable_kept_reader: Arc<RwLock<Option<Uuid>>>,
    pub current_digest: HashMap<(Uuid, Uuid), CurrentNotification>,
    pub summaries: HashMap<(Uuid, Uuid), CurrentNotification>,
    pub digest_scopes: HashMap<(Uuid, Uuid), CurrentNotification>,
    pub previous: HashMap<Uuid, String>,
    pub previous_failure: Option<HandlerFailure>,
    pub previous_database: Option<Database>,
    pub previous_batches: Arc<RwLock<Vec<Vec<Uuid>>>>,
    pub memberships: HashMap<Uuid, Vec<(Uuid, Uuid)>>,
    pub names: Arc<RwLock<HashMap<Uuid, String>>>,
    pub slugs: HashMap<Uuid, String>,
    pub space_paths: HashMap<Uuid, String>,
    pub kept: HashMap<Uuid, BTreeMap<Uuid, String>>,
    pub identical: HashSet<(Uuid, Uuid)>,
    pub identical_failure: Option<HandlerFailure>,
    pub asked: Arc<RwLock<Vec<IdenticalAsk>>>,
    pub database: Option<Database>,
}

impl RecipientDirectory for Directory {
    fn accounts<'a>(
        &'a self,
        _tenant: Uuid,
        people: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Uuid>>> {
        Box::pin(ready(Ok(select(&self.accounts, people))))
    }

    fn deleting<'a>(&'a self, accounts: &'a [Uuid]) -> BoxFuture<'a, Result<HashSet<Uuid>>> {
        Box::pin(ready(Ok(accounts
            .iter()
            .copied()
            .filter(|id| self.deleting.contains(id))
            .collect())))
    }

    fn account_stops<'a>(
        &'a self,
        accounts: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountStop>>> {
        Box::pin(ready(select_locked(&self.stops, accounts)))
    }

    fn languages<'a>(
        &'a self,
        _accounts: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountLanguage>>> {
        Box::pin(ready(Ok(HashMap::new())))
    }

    fn time_zones<'a>(
        &'a self,
        accounts: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>>> {
        let zones = self.zone_failure.map_or_else(
            || select_locked(&self.zones, accounts),
            |failure| Err(anyhow::Error::new(DatabaseTimeout).context(failure)),
        );
        Box::pin(ready(zones))
    }

    fn email_accounts<'a>(
        &'a self,
        requests: &'a [AccountEmailRead],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountEmailState>>> {
        Box::pin(ready(Ok(requests
            .iter()
            .map(|request| {
                let id = request.account_id;
                let state = if self.deleting.contains(&id) {
                    AccountEmailState::Deleting
                } else if request.lookup == EmailLookup::Status {
                    AccountEmailState::Active
                } else {
                    self.addresses
                        .get(&id)
                        .map_or(AccountEmailState::Unverified, |address| {
                            AccountEmailState::Verified {
                                address: address.clone(),
                            }
                        })
                };
                (id, state)
            })
            .collect())))
    }

    fn read_notifications<'a>(
        &'a self,
        reader: &'a NotificationReader,
        candidates: &'a [NotificationCandidate],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, CurrentNotification>>> {
        let unavailable = match self.unavailable_reader.read() {
            Ok(account) => *account,
            Err(error) => return Box::pin(ready(Err(anyhow::anyhow!("{error}")))),
        };
        if unavailable == Some(reader.account_id) {
            return Box::pin(ready(Err(anyhow::anyhow!(
                "current notification read unavailable"
            ))));
        }
        Box::pin(ready(Ok(candidates
            .iter()
            .filter_map(|candidate| {
                let current = match candidate.source {
                    NotificationSource::Event { id, .. } => {
                        let source = if candidate.kind == NotificationReadKind::DigestUpdate {
                            &self.current_digest
                        } else {
                            &self.current
                        };
                        source.get(&(reader.account_id, id))
                    }
                    NotificationSource::Slot { .. }
                        if candidate.kind == NotificationReadKind::Notice =>
                    {
                        self.digest_scopes
                            .get(&(reader.account_id, reader.tenant_id?))
                    }
                    NotificationSource::Slot { .. }
                        if candidate.kind == NotificationReadKind::Request =>
                    {
                        self.summaries
                            .get(&(reader.account_id, candidate.agent_id?))
                    }
                    NotificationSource::Slot { .. } => None,
                }?;
                Some((candidate.id, current.clone()))
            })
            .collect())))
    }

    fn previous_address(&self, event: Uuid) -> BoxFuture<'_, Result<Option<String>>> {
        let address = self.previous_failure.map_or_else(
            || Ok(self.previous.get(&event).cloned()),
            |failure| Err(anyhow::Error::new(DatabaseTimeout).context(failure)),
        );
        Box::pin(ready(address))
    }

    fn previous_addresses<'a>(
        &'a self,
        events: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Option<String>>>> {
        Box::pin(async move {
            self.previous_batches
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .push(events.to_vec());
            if let Some(failure) = self.previous_failure {
                return Err(anyhow::Error::new(DatabaseTimeout).context(failure));
            }
            let Some(database) = &self.previous_database else {
                return Ok(events
                    .iter()
                    .map(|id| (*id, self.previous.get(id).cloned()))
                    .collect());
            };
            let addresses =
                lorebay_auth::previous_account_addresses_in(database.connection(), events).await?;
            Ok(events
                .iter()
                .map(|id| {
                    (
                        *id,
                        addresses.get(id).map(|address| address.expose().clone()),
                    )
                })
                .collect())
        })
    }

    fn personal_namespaces<'a>(
        &'a self,
        accounts: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, (Uuid, Uuid)>>> {
        let namespaces = self.personal_failure.map_or_else(
            || Ok(select(&self.personal, accounts)),
            |error| Err(error.into()),
        );
        Box::pin(ready(namespaces))
    }

    fn tenants<'a>(
        &'a self,
        accounts: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Vec<(Uuid, Uuid)>>>> {
        Box::pin(ready(Ok(select(&self.memberships, accounts))))
    }

    fn names<'a>(&'a self, ids: &'a [Uuid]) -> BoxFuture<'a, Result<BTreeMap<Uuid, String>>> {
        let names = select_locked(&self.names, ids).map(|names| names.into_iter().collect());
        Box::pin(ready(names))
    }

    fn namespace_slugs<'a>(
        &'a self,
        tenant_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<BTreeMap<Uuid, String>>> {
        let slugs = self.slugs_failure.map_or_else(
            || Ok(select(&self.slugs, tenant_ids).into_iter().collect()),
            |failure| Err(anyhow::Error::new(DatabaseTimeout).context(failure)),
        );
        Box::pin(ready(slugs))
    }

    fn space_paths<'a>(
        &'a self,
        space_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<BTreeMap<Uuid, String>>> {
        let paths = select(&self.space_paths, space_ids).into_iter().collect();
        Box::pin(ready(Ok(paths)))
    }

    fn identical_questions<'a>(
        &'a self,
        candidates: &'a [IdenticalAsk],
    ) -> BoxFuture<'a, Result<HashSet<(Uuid, Uuid)>>> {
        if let Some(failure) = self.identical_failure {
            return Box::pin(ready(Err(
                anyhow::Error::new(DatabaseTimeout).context(failure)
            )));
        }
        let mut asked = self.asked.write().unwrap_or_else(PoisonError::into_inner);
        asked.extend(candidates.iter().cloned());
        let identical = candidates
            .iter()
            .map(|ask| (ask.request_id, ask.person_id))
            .filter(|pair| self.identical.contains(pair))
            .collect();
        Box::pin(ready(Ok(identical)))
    }

    fn moment_facts<'a>(
        &'a self,
        reader: &'a NotificationReader,
        event_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, BTreeMap<Uuid, String>>>> {
        let unavailable = match self.unavailable_kept_reader.read() {
            Ok(account) => *account,
            Err(error) => return Box::pin(ready(Err(anyhow::anyhow!("{error}")))),
        };
        if unavailable == Some(reader.account_id) {
            return Box::pin(ready(Err(anyhow::anyhow!("kept facts read unavailable"))));
        }
        let Some(database) = &self.database else {
            return Box::pin(ready(Ok(select(&self.kept, event_ids))));
        };
        let person_ids = self
            .accounts
            .iter()
            .filter(|(_, account)| **account == reader.account_id)
            .map(|(person, _)| *person)
            .collect();
        let recipient = FactsReader::Recipient {
            account_id: reader.account_id,
            person_ids,
        };
        Box::pin(
            async move { Ok(moment_facts(database.connection(), &recipient, event_ids).await?) },
        )
    }
}

#[derive(Debug, Error)]
#[error("{0}")]
struct ApplyFailure(#[source] anyhow::Error);

struct FailingPublish(Arc<dyn LiveBus>);

impl LiveBus for FailingPublish {
    fn capabilities(&self) -> LiveBusCapabilities {
        self.0.capabilities()
    }

    fn publish<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _hints: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        let failure = HandlerFailure {
            code: "example_bus_unready",
            step: Some("publish"),
        };
        Box::pin(ready(Err(
            anyhow::Error::new(DatabaseTimeout).context(failure)
        )))
    }

    fn drain<'a>(&'a self, database: &'a Database, age: Duration) -> BoxFuture<'a, Result<()>> {
        self.0.drain(database, age)
    }

    fn announce(&self, presence: Presence) -> BoxFuture<'_, Result<()>> {
        self.0.announce(presence)
    }

    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        self.0.wake()
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        self.0.subscribe()
    }
}

fn optional_inbox_types() -> Result<Vec<NotificationType>> {
    let types = core_types();
    let base = types
        .iter()
        .find(|notice| notice.key == "account.new_browser_sign_in")
        .context("missing sign-in declaration")?;
    let gate = NotificationType {
        key: "example.gated_sign_in".into(),
        moments: BTreeMap::from([("example.gated".into(), vec![1])]),
        surface: Some(SIGN_IN_SECURITY),
        ..base.clone()
    };
    let email = NotificationType {
        key: "example.email_sign_in".into(),
        moments: BTreeMap::from([("example.email".into(), vec![1])]),
        update_kind: None,
        email: EmailRule::Always {
            phrase: "security emails".into(),
            pace: EmailPace::AtOnce,
        },
        class: NotificationClass::Security,
        ..base.clone()
    };
    Ok(types.into_iter().chain([gate, email]).collect())
}

fn select_locked<T: Clone>(
    map: &RwLock<HashMap<Uuid, T>>,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, T>> {
    let map = map.read().map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(select(&map, ids))
}

fn select<T: Clone>(map: &HashMap<Uuid, T>, ids: &[Uuid]) -> HashMap<Uuid, T> {
    ids.iter()
        .filter_map(|id| map.get(id).cloned().map(|value| (*id, value)))
        .collect()
}

pub(super) fn set_unavailable_kept_reader(directory: &Directory, account: Option<Uuid>) {
    *directory
        .unavailable_kept_reader
        .write()
        .unwrap_or_else(PoisonError::into_inner) = account;
}

pub(super) fn consumer(
    types: Vec<NotificationType>,
    directory: Directory,
    bus: Arc<dyn LiveBus>,
    version: i32,
) -> Result<Arc<NotificationConsumer>> {
    Ok(Arc::new(NotificationConsumer::new(
        Arc::new(TypeRegistry::new(types)?),
        PipelineSettings::builder()
            .directory(Arc::new(directory) as Arc<dyn RecipientDirectory>)
            .bus(bus)
            .released(released(&[]))
            .host_handler_version(version)
            .notifier(NoNotifier.capabilities())
            .build(),
    )))
}

fn consumer_without_types(bus: Arc<dyn LiveBus>) -> Result<Arc<NotificationConsumer>> {
    consumer(Vec::new(), Directory::default(), bus, 1)
}

pub(super) fn fan_out(count: u128) -> Result<(Event, Directory)> {
    let accounts = (1..=count)
        .map(|id| (Uuid::from_u128(10_000 + count - id), Uuid::from_u128(id)))
        .collect::<HashMap<_, _>>();
    let mut event = moment("person.added", "AddPerson", Map::new())?;
    event.tenant_id = Some(Uuid::from_u128(999));
    event.recipients = accounts.keys().copied().collect();
    // A person hears of joining only when someone else added them.
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Person)
            .person_id(Uuid::from_u128(998))
            .channel(ActorChannel::Web)
            .build(),
    );
    Ok((
        event,
        Directory {
            accounts,
            ..Directory::default()
        },
    ))
}

pub(super) fn account_event(account: u128) -> Result<Event> {
    let mut event = moment("account.password_changed", "ChangePassword", Map::new())?;
    event.account_id = Some(Uuid::from_u128(account));
    Ok(event)
}

fn sign_in(kind: &str, first: bool, account: u128) -> Result<Event> {
    let mut event = moment(
        kind,
        "SignIn",
        Map::from_iter([
            ("first_sign_in".into(), json!(first)),
            ("new_browser".into(), json!(true)),
        ]),
    )?;
    event.account_id = Some(Uuid::from_u128(account));
    Ok(event)
}

pub(super) async fn commit_part(
    database: &Database,
    consumer: &NotificationConsumer,
    event: &Event,
    read: &Parts,
    after: Option<Uuid>,
) -> Result<Applied> {
    let applied = database
        .write(async |tx| {
            consumer
                .apply(tx, event, read, after)
                .await
                .map_err(ApplyFailure)
        })
        .await?;
    consumer.committed(database, from_ref(event)).await?;
    Ok(applied)
}

pub(super) async fn run(
    db: &TestDatabase,
    consumer: Arc<dyn ChangeConsumer>,
) -> Result<RunningJobs> {
    let job = LogConsumerJob::new(consumer, EventWake::default(), Arc::new(SystemClock))?;
    Ok(JobRunner::start(db.runner_settings(), vec![Arc::new(job)]).await?)
}

pub(super) async fn hints_for(
    stream: &mut (impl StreamExt<Item = LiveMessage> + Unpin),
    kind: &str,
    count: usize,
) -> Result<BTreeSet<Uuid>> {
    timeout(WAIT, async {
        let mut accounts = BTreeSet::new();
        while accounts.len() < count {
            let message = stream
                .next()
                .await
                .context("the subscription closed before publication")?;
            for hint in take_hints(message)? {
                assert_eq!(
                    hint.kinds,
                    BTreeSet::from([kind.to_owned()]),
                    "each publication carries only the intended Inbox change"
                );
                let Scope::Account { account_id } = hint.scope else {
                    anyhow::bail!("Inbox publication must name its recipient account");
                };
                assert!(
                    accounts.insert(account_id),
                    "a publication must name each account once"
                );
            }
        }
        Ok(accounts)
    })
    .await
    .context("timed out waiting for scoped notification publication")?
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one request pipeline scenario includes real asks and public readback"
)]
async fn waiting_pipeline_accepts_question_and_approval_creation_events() -> Result<()> {
    with_database(async |db| {
        let harness = super::helpers::InboxHarness::new(db).await?;
        let space = harness.space("alice").await?;
        let library = &harness.auth.library;
        let alice = Caller::builder()
            .person_id(harness.person.to_string())
            .tenant_id(harness.tenant.to_string())
            .tenant_kind(TenantKind::Org)
            .org_role(Some(OrgRole::Member))
            .agent(None)
            .agent_sign_in_id(None)
            .build();
        add_space_member(
            library,
            &alice,
            &space.to_string(),
            "bob",
            SpaceRole::Contributor,
        )
        .await?;
        let bob = people_in_tenant(db.database.connection(), &harness.tenant.to_string())
            .await?
            .into_iter()
            .find(|person| person.username == "bob")
            .context("missing Bob")?;
        let bob = Caller {
            person_id: bob.id,
            ..alice.clone()
        };
        let agent = Caller {
            agent: Some(AgentIdentity {
                id: Uuid::now_v7().to_string(),
                name: "Asker".into(),
            }),
            ..bob
        };
        library
            .run_write(async |write| {
                let code =
                    agent_join_code(write.transaction(), &agent.tenant_id, &space.to_string())
                        .await?;
                write
                    .begin_agent_join(&agent, &space.to_string(), "Asker", true)
                    .await?;
                admit_named_agent(
                    write,
                    &agent,
                    AgentAdmissionInput::builder()
                        .agent(agent.agent.clone().context("missing agent")?)
                        .code(code)
                        .held(None)
                        .now(lorebay_types::now_millis()?)
                        .build(),
                )
                .await?;
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        // The harness's auth library refuses an ask from an agent without a sign-in, as this one is.
        create_waiting_requests(&db.library, &agent, &alice, space).await?;
        let events = until(async || {
            let events = read_events(db.database.connection(), Position::START, 1_000)
                .await?
                .into_iter()
                .filter(|event| matches!(event.operation.as_str(), "AskQuestion" | "AskApproval"))
                .collect::<Vec<_>>();
            Ok((events.len() >= 2).then_some(events))
        })
        .await?;
        assert_eq!(events.len(), 2);
        let directory = Directory {
            accounts: HashMap::from([(harness.person, harness.account)]),
            addresses: HashMap::from([(harness.account, "alice@example.com".into())]),
            ..Directory::default()
        };
        let types = core_types();
        let waiting = types
            .iter()
            .find(|notice| notice.key == "requests.waiting")
            .context("missing Waiting type")?;
        for (event, kind) in events.iter().zip(["question", "approval"]) {
            assert_eq!(
                waiting
                    .handler
                    .fields(event)
                    .context("Waiting ignored the request")?
                    .0["kind"],
                kind
            );
        }
        let consumer = Arc::new(NotificationConsumer::new(
            Arc::new(TypeRegistry::new(types)?),
            PipelineSettings::builder()
                .directory(Arc::new(directory) as Arc<dyn RecipientDirectory>)
                .bus(Arc::new(InProcessLiveBus::default()) as Arc<dyn LiveBus>)
                .released(released(&[]))
                .notifier(CapturingNotifier::default().capabilities())
                .build(),
        ));
        db.register(consumer.clone()).await?;
        let read = consumer.read(&db.database, &events).await?;
        for event in &events {
            commit_part(&db.database, &consumer, event, &read, None).await?;
        }
        let intents = list_deliveries(db.database.connection(), harness.account).await?;
        assert_eq!(intents.len(), 2);
        assert!(intents.iter().all(|intent| intent.purpose == "request"));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn lower_host_type_version_stops_after_higher_one() -> Result<()> {
    with_database(async |db| {
        let higher = versioned_consumer(2)?;
        let lower = versioned_consumer(1)?;
        let query = InboxQuery::builder()
            .account_id(Uuid::from_u128(1))
            .tenant_id(Uuid::now_v7())
            .limit(10_u64)
            .build();
        db.register(higher.clone()).await?;
        append_positioned(&db.database, &[account_event(1)?]).await?;
        let first = run(db, higher).await?;
        until(async || {
            let items = list_inbox(db.database.connection(), &query).await?;
            Ok((items.len() == 1).then_some(()))
        })
        .await?;
        first.stop().await;

        append_positioned(&db.database, &[account_event(1)?]).await?;
        let (stale, mut ends) = run_observed(db, lower).await?;
        assert_eq!(
            timeout(WAIT, ends.recv()).await?,
            Some(RunEnd::Returned),
            "a lower declared host type version stops once a higher one has run"
        );
        stale.stop().await;
        assert_eq!(list_inbox(db.database.connection(), &query).await?.len(), 1);
        Ok(())
    })
    .await
}

fn versioned_consumer(version: i32) -> Result<Arc<NotificationConsumer>> {
    let mut types = core_types();
    let notice = types
        .iter_mut()
        .find(|notice| notice.key == "account.password_changed")
        .context("missing account.password_changed")?;
    notice.host_handler_version = version;
    let registry = TypeRegistry::new(types)?;
    assert_eq!(registry.host_handler_version(), version);
    let settings = PipelineSettings::builder()
        .directory(Arc::new(Directory::default()) as Arc<dyn RecipientDirectory>)
        .bus(Arc::new(InProcessLiveBus::default()) as Arc<dyn LiveBus>)
        .released(released(&[]))
        .notifier(NoNotifier.capabilities())
        .build();
    Ok(Arc::new(NotificationConsumer::new(
        Arc::new(registry),
        settings,
    )))
}

async fn create_waiting_requests(
    library: &LibraryState,
    agent: &Caller,
    decider: &Caller,
    space: Uuid,
) -> Result<()> {
    library
        .run_write(async |write| {
            ask_question(
                write,
                agent,
                &space.to_string(),
                AskQuestion::builder()
                    .to(decider.person_id.clone())
                    .question("Which region?")
                    .build(),
            )
            .await
        })
        .await?;
    library
        .run_write(async |write| {
            ask_approval(
                write,
                agent,
                &space.to_string(),
                AskApproval::builder()
                    .to(decider.person_id.clone())
                    .action("Deploy")
                    .build(),
            )
            .await
        })
        .await?;
    Ok(())
}
