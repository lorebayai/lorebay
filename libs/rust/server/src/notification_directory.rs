use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{Result, anyhow, bail};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountEmailLookup as AuthEmailLookup, AccountEmailRead as AuthEmailRead,
    AccountEmailState as AuthEmailState, account_email_states_in, account_time_zones_in,
    agent_names_in, deleting_accounts_in, notification_accounts_in, notification_tenant_links_in,
    personal_namespaces_in, previous_account_addresses_in, sign_in_names_in,
};
use lorebay_core::{
    FactsReader, NotificationObjectKind, NotificationReadCandidate, NotificationReadDecision,
    active_tenant_links_in, moment_facts, namespace_slugs_in, notification_names_in,
    read_notifications_in,
};
use lorebay_database::Database;
use lorebay_notifications::{
    AccountEmailRead, AccountEmailState, CurrentNotification, EmailLookup, IdenticalAsk,
    NotificationCandidate, NotificationFacts, NotificationReadKind, NotificationReader,
    NotificationSource, RecipientDirectory, RelayDecision, RenderedText,
};
use lorebay_storage::{Scope, ScopeKind, covering_tombstones};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction};
use uuid::Uuid;

/// Core and Auth backed `RecipientDirectory` over the server's database.
#[derive(Clone, Debug)]
pub(crate) struct ServerNotificationDirectory {
    database: Database,
}

impl ServerNotificationDirectory {
    pub(crate) fn new(database: Database) -> Self {
        Self { database }
    }

    fn db(&self) -> &DatabaseConnection {
        self.database.connection()
    }
}

impl RecipientDirectory for ServerNotificationDirectory {
    fn accounts<'a>(
        &'a self,
        t: Uuid,
        p: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Uuid>>> {
        Box::pin(async move { Ok(notification_accounts_in(self.db(), t, p).await?) })
    }

    fn deleting<'a>(&'a self, a: &'a [Uuid]) -> BoxFuture<'a, Result<HashSet<Uuid>>> {
        Box::pin(async move { Ok(deleting_accounts_in(self.db(), a).await?) })
    }

    fn time_zones<'a>(&'a self, a: &'a [Uuid]) -> BoxFuture<'a, Result<HashMap<Uuid, String>>> {
        Box::pin(async move { Ok(account_time_zones_in(self.db(), a).await?) })
    }

    fn time_zones_in<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        a: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>>> {
        Box::pin(async move { Ok(account_time_zones_in(tx, a).await?) })
    }

    fn email_accounts<'a>(
        &'a self,
        a: &'a [AccountEmailRead],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountEmailState>>> {
        Box::pin(async move {
            let mk = |r: &AccountEmailRead| {
                let l = match r.lookup {
                    EmailLookup::Status => AuthEmailLookup::Status,
                    EmailLookup::VerifiedAddress => AuthEmailLookup::VerifiedAddress,
                };
                AuthEmailRead::builder()
                    .account_id(r.account_id)
                    .lookup(l)
                    .build()
            };
            let reqs: Vec<_> = a.iter().map(mk).collect();
            let got = account_email_states_in(self.db(), &reqs).await?;
            Ok(got
                .into_iter()
                .map(|(k, v)| (k, from_auth_email(v)))
                .collect())
        })
    }

    fn read_notifications<'a>(
        &'a self,
        r: &'a NotificationReader,
        cands: &'a [NotificationCandidate],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, CurrentNotification>>> {
        Box::pin(async move { read_notifications_on(self.db(), r, cands).await })
    }

    fn read_notifications_in<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        r: &'a NotificationReader,
        cands: &'a [NotificationCandidate],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, CurrentNotification>>> {
        Box::pin(async move { read_notifications_on(tx, r, cands).await })
    }

    fn previous_address(&self, id: Uuid) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async move { Ok(self.previous_addresses(&[id]).await?.remove(&id).flatten()) })
    }

    fn previous_addresses<'a>(
        &'a self,
        eids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Option<String>>>> {
        Box::pin(async move {
            let found = previous_account_addresses_in(self.db(), eids).await?;
            let val = |id| (id, found.get(&id).map(|s| s.expose().clone()));
            Ok(eids.iter().copied().map(val).collect())
        })
    }

    fn personal_namespaces<'a>(
        &'a self,
        a: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, (Uuid, Uuid)>>> {
        Box::pin(async move { Ok(personal_namespaces_in(self.db(), a).await?) })
    }

    fn tenants<'a>(
        &'a self,
        a: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Vec<(Uuid, Uuid)>>>> {
        Box::pin(async move {
            let mut links = notification_tenant_links_in(self.db(), a).await?;
            let pairs: Vec<_> = links
                .values()
                .flat_map(|entries| entries.iter().copied())
                .collect();
            if pairs.is_empty() {
                return Ok(links);
            }
            let active = active_tenant_links_in(self.db(), &pairs).await?;
            for entries in links.values_mut() {
                entries.retain(|pair| active.contains(pair));
            }
            Ok(links)
        })
    }

    fn names<'a>(&'a self, ids: &'a [Uuid]) -> BoxFuture<'a, Result<BTreeMap<Uuid, String>>> {
        Box::pin(async move {
            let mut names = notification_names_in(self.db(), ids).await?;
            let miss: Vec<_> = ids
                .iter()
                .copied()
                .filter(|id| !names.contains_key(id))
                .collect();
            names.extend(resolve_auth_names(self.db(), &miss).await?);
            Ok(names)
        })
    }

    fn namespace_slugs<'a>(
        &'a self,
        t: &'a [Uuid],
    ) -> BoxFuture<'a, Result<BTreeMap<Uuid, String>>> {
        Box::pin(async move { Ok(namespace_slugs_in(self.db(), t).await?) })
    }

    fn identical_questions<'a>(
        &'a self,
        _: &'a [IdenticalAsk],
    ) -> BoxFuture<'a, Result<HashSet<(Uuid, Uuid)>>> {
        // TODO(#472): compare against Core's open questions once #472 adds the read.
        Box::pin(async { Err(anyhow!("identical-question check is not implemented yet")) })
    }

    fn moment_facts<'a>(
        &'a self,
        r: &'a NotificationReader,
        eids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, BTreeMap<Uuid, String>>>> {
        Box::pin(async move { moment_facts_on(self.db(), r, eids).await })
    }

    fn moment_facts_in<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        r: &'a NotificationReader,
        eids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, BTreeMap<Uuid, String>>>> {
        Box::pin(async move { moment_facts_on(tx, r, eids).await })
    }
}

async fn read_notifications_on<C: ConnectionTrait + Sync>(
    conn: &C,
    r: &NotificationReader,
    cands: &[NotificationCandidate],
) -> Result<HashMap<Uuid, CurrentNotification>> {
    if cands.is_empty() {
        return Ok(HashMap::new());
    }
    // TODO(#472): stop filtering request candidates once Core request reads land.
    let supported: Vec<_> = cands
        .iter()
        .filter(|c| !matches!(c.kind, NotificationReadKind::Request))
        .collect();
    if supported.is_empty() {
        // TODO(#472): return request read decisions once #472 adds request reads.
        bail!("request notifications are not supported yet");
    }
    if !account_is_readable(conn, r).await? {
        let deny = |c: &&NotificationCandidate| (c.id, CurrentNotification::Denied);
        return Ok(supported.iter().map(deny).collect());
    }
    let core: Vec<_> = supported.iter().map(|c| core_candidate(c)).collect();
    let dec = read_notifications_in(conn, r.tenant_id, r.person_id, &core).await?;
    let mut missing = BTreeSet::new();
    for d in dec.values() {
        if let NotificationReadDecision::Ready { unresolved_ids, .. } = d {
            missing.extend(unresolved_ids.iter().copied());
        }
    }
    let ids: Vec<_> = missing.into_iter().collect();
    let extra = resolve_auth_names(conn, &ids).await?;
    Ok(map_decisions(dec, &extra))
}

async fn moment_facts_on<C: ConnectionTrait + Sync>(
    conn: &C,
    r: &NotificationReader,
    eids: &[Uuid],
) -> Result<HashMap<Uuid, BTreeMap<Uuid, String>>> {
    if eids.is_empty() {
        return Ok(HashMap::new());
    }
    let links = notification_tenant_links_in(conn, &[r.account_id]).await?;
    let mut pids = BTreeSet::from_iter(r.person_id);
    pids.extend(
        links
            .get(&r.account_id)
            .into_iter()
            .flatten()
            .map(|&(_, p)| p),
    );
    let reader = FactsReader::Recipient {
        account_id: r.account_id,
        person_ids: Vec::from_iter(pids),
    };
    Ok(moment_facts(conn, &reader, eids).await?)
}

fn from_auth_email(state: AuthEmailState) -> AccountEmailState {
    match state {
        AuthEmailState::Active => AccountEmailState::Active,
        AuthEmailState::Deleting => AccountEmailState::Deleting,
        AuthEmailState::Gone => AccountEmailState::Gone,
        AuthEmailState::Unverified => AccountEmailState::Unverified,
        AuthEmailState::Verified { address } => AccountEmailState::Verified {
            address: address.expose().clone(),
        },
    }
}

async fn account_is_readable<C: ConnectionTrait + Sync>(
    conn: &C,
    r: &NotificationReader,
) -> Result<bool> {
    let q = AuthEmailRead::builder()
        .account_id(r.account_id)
        .lookup(AuthEmailLookup::Status)
        .build();
    let states = account_email_states_in(conn, &[q]).await?;
    let active = matches!(states.get(&r.account_id), Some(AuthEmailState::Active));
    let scope = Scope::builder()
        .kind(ScopeKind::Account)
        .id(r.account_id)
        .build();
    if !active || !covering_tombstones(conn, &[scope]).await?.is_empty() {
        return Ok(false);
    }
    match (r.tenant_id, r.person_id) {
        (None, _) => Ok(true),
        (Some(_), None) => Ok(false),
        (Some(t), Some(p)) => {
            let links = notification_tenant_links_in(conn, &[r.account_id]).await?;
            Ok(links
                .get(&r.account_id)
                .is_some_and(|e| e.contains(&(t, p))))
        }
    }
}

fn core_candidate(c: &NotificationCandidate) -> NotificationReadCandidate {
    use NotificationObjectKind as O;
    use NotificationReadKind as R;
    let event_id = match c.source {
        NotificationSource::Event { id, .. } => Some(id),
        NotificationSource::Slot { .. } => None,
    };
    let kind = match c.kind {
        R::DigestUpdate => O::DigestUpdate,
        R::Notice | R::Request => O::Notice,
        R::RelayDecision { record_id } => O::RelayDecision { record_id },
    };
    let mut refs: Vec<_> = c
        .refs
        .record
        .iter()
        .map(|i| (i.kind.clone(), i.id))
        .collect();
    refs.extend(c.refs.outermost.iter().map(|i| (i.kind.clone(), i.id)));
    NotificationReadCandidate::builder()
        .agent_id(c.agent_id)
        .event_id(event_id)
        .id(c.id)
        .kind(kind)
        .refs(refs)
        .space_id(c.space_id)
        .type_key(c.type_key.clone())
        .build()
}

async fn resolve_auth_names<C: ConnectionTrait + Sync>(
    c: &C,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, String>> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut found = agent_names_in(c, ids).await?;
    let miss: Vec<_> = ids
        .iter()
        .copied()
        .filter(|id| !found.contains_key(id))
        .collect();
    if !miss.is_empty() {
        found.extend(sign_in_names_in(c, &miss).await?);
    }
    Ok(found)
}

fn map_decisions(
    dec: HashMap<Uuid, NotificationReadDecision>,
    extra: &BTreeMap<Uuid, String>,
) -> HashMap<Uuid, CurrentNotification> {
    let mut out = HashMap::with_capacity(dec.len());
    for (id, d) in dec {
        let cur = match d {
            NotificationReadDecision::Denied => CurrentNotification::Denied,
            NotificationReadDecision::Ready {
                mut names,
                relay_decision,
                unresolved_ids,
            } => {
                for k in unresolved_ids {
                    if let Some(v) = extra.get(&k) {
                        names.insert(k, v.clone());
                    }
                }
                let relay = relay_decision.map(|r| {
                    let text = RenderedText {
                        subject: r.subject,
                        preheader: None,
                        lines: r.lines,
                        action: None,
                    };
                    Box::new(RelayDecision {
                        agent_id: r.agent_id,
                        space_id: r.space_id,
                        text,
                    })
                });
                let f = NotificationFacts::builder()
                    .names(names)
                    .relay_decision(relay)
                    .build();
                CurrentNotification::Ready(f)
            }
        };
        out.insert(id, cur);
    }
    out
}
