use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;
use std::sync::{Arc, PoisonError, RwLock};

use anyhow::{Context, Result};
use futures_util::StreamExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Applied, ChangeConsumer, Event, EventWake, FactsReader,
    HandlerFailure, InboxTask, LiveBus, LiveMessage, LogConsumerJob, LogHandler, Scope,
    moment_facts,
};
use lorebay_database::{Database, DatabaseTimeout};
use lorebay_jobs::{JobRunner, RunningJobs};
use lorebay_messages::{AccountLanguage, Value as MessageValue};
use lorebay_notifications::{
    AccountEmailRead, AccountEmailState, AccountStop, CurrentNotification, EmailLookup,
    IdenticalAsk, NoNotifier, NotificationCandidate, NotificationConsumer, NotificationReadKind,
    NotificationReader, NotificationSource, NotificationType, Notifier, PipelineSettings,
    RecipientDirectory, TypeRegistry,
};
use lorebay_types::{Parts, SystemClock};
use serde_json::Map;
use thiserror::Error;
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{TestDatabase, WAIT, moment, moment_values, released, take_hints, values};

#[derive(Clone, Default)]
pub(super) struct Directory {
    pub accounts: HashMap<Uuid, Uuid>,
    pub deleting: HashSet<Uuid>,
    pub stops: Arc<RwLock<HashMap<Uuid, AccountStop>>>,
    pub personal: HashMap<Uuid, (Uuid, Uuid)>,
    pub personal_failure: Option<HandlerFailure>,
    pub zones: Arc<RwLock<HashMap<Uuid, String>>>,
    pub languages: Arc<RwLock<HashMap<Uuid, AccountLanguage>>>,
    pub zone_failure: Option<HandlerFailure>,
    pub addresses: HashMap<Uuid, String>,
    pub current: HashMap<(Uuid, Uuid), CurrentNotification>,
    pub unavailable_reader: Arc<RwLock<Option<Uuid>>>,
    pub unavailable_kept_reader: Arc<RwLock<Option<Uuid>>>,
    pub current_digest: HashMap<(Uuid, Uuid), CurrentNotification>,
    pub digest_tasks: HashMap<(Uuid, Uuid), InboxTask>,
    pub summaries: HashMap<(Uuid, Uuid), CurrentNotification>,
    pub digest_scopes: HashMap<(Uuid, Uuid), CurrentNotification>,
    pub previous: HashMap<Uuid, String>,
    pub previous_failure: Option<HandlerFailure>,
    pub previous_database: Option<Database>,
    pub previous_batches: Arc<RwLock<Vec<Vec<Uuid>>>>,
    pub memberships: HashMap<Uuid, Vec<(Uuid, Uuid)>>,
    pub names: Arc<RwLock<HashMap<Uuid, String>>>,
    pub space_paths: HashMap<Uuid, String>,
    pub kept: HashMap<Uuid, BTreeMap<Uuid, String>>,
    pub identical: HashSet<(Uuid, Uuid)>,
    pub identical_failure: Option<HandlerFailure>,
    pub asked: Arc<RwLock<Vec<IdenticalAsk>>>,
    pub database: Option<Database>,
}

impl RecipientDirectory for Directory {
    fn read_digest_tasks<'a>(
        &'a self,
        reader: &'a NotificationReader,
        records: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, InboxTask>>> {
        let tasks = records.iter().filter_map(|&id| {
            self.digest_tasks
                .get(&(reader.account_id, id))
                .cloned()
                .map(|task| (id, task))
        });
        Box::pin(ready(Ok(tasks.collect())))
    }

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
        accounts: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountLanguage>>> {
        Box::pin(ready(select_locked(&self.languages, accounts)))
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

    fn names<'a>(&'a self, ids: &'a [Uuid]) -> BoxFuture<'a, Result<BTreeMap<Uuid, MessageValue>>> {
        let names =
            select_locked(&self.names, ids).map(|names| values(names.into_iter().collect()));
        Box::pin(ready(names))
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
    ) -> BoxFuture<'a, Result<HashMap<Uuid, BTreeMap<Uuid, MessageValue>>>> {
        let unavailable = match self.unavailable_kept_reader.read() {
            Ok(account) => *account,
            Err(error) => return Box::pin(ready(Err(anyhow::anyhow!("{error}")))),
        };
        if unavailable == Some(reader.account_id) {
            return Box::pin(ready(Err(anyhow::anyhow!("kept facts read unavailable"))));
        }
        let Some(database) = &self.database else {
            return Box::pin(ready(Ok(moment_values(select(&self.kept, event_ids)))));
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
        Box::pin(async move {
            let facts = moment_facts(database.connection(), &recipient, event_ids).await?;
            Ok(moment_values(facts))
        })
    }
}

#[derive(Debug, Error)]
#[error("{0}")]
struct ApplyFailure(#[source] anyhow::Error);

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
