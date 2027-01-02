use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::{self, Debug, Formatter};
use std::mem;
use std::sync::Arc;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountEmailLookup as AuthEmailLookup, AccountEmailRead as AuthEmailRead,
    AccountEmailState as AuthEmailState, AccountStop as AuthStop, account_email_states_in,
    account_languages_in, account_stops_in, account_time_zones_in, agent_names_in,
    agent_sponsors_in, deleting_accounts_in, notification_accounts_in,
    notification_tenant_links_in, operator_act_reasons_in, person_identities_in,
    personal_namespaces_in, personal_tenants_in, previous_account_addresses_in, sign_in_names_in,
    tool_codes_in,
};
use lorebay_core::{
    Caller, CallerPolicy, DecisionNotificationRead, FactsReader, IdenticalQuestionAsk, InboxTask,
    LibrarySettings, LinkKind, NotificationObjectKind, NotificationReadCandidate,
    NotificationReadDecision, RequestNotificationFacts, RequestNotificationRead, TenantKind,
    active_tenant_links_in, identical_questions_in, inbox_scope_in, moment_facts,
    notification_names_in, read_comment_notifications_in, read_decisions_in,
    read_inbox_records_by_policy, read_notifications_in, request_notifications_in,
    savable_exports_in, short_link_address, space_paths_in, waiting_agent_sponsors_in,
};
use lorebay_database::{Database, begin_read};
use lorebay_messages::{AccountLanguage, Catalogs, Value};
use lorebay_notifications::{
    ACCOUNT_CONTENT_ERASED_TYPE_KEY, ACCOUNT_EXPORTED_TYPE_KEY, AccountEmailRead,
    AccountEmailState, AccountStop, CommentNoticeFacts, CurrentNotification,
    DECISIONS_ANSWERED_TYPE_KEY, DECISIONS_RECORDED_TYPE_KEY, DecisionFacts, EXPORT_READY_TYPE_KEY,
    EmailLookup, GoalNoticeFacts, IdenticalAsk, NotificationCandidate, NotificationFacts,
    NotificationReadKind, NotificationReader, NotificationSource, RELAY_COPY_TYPE_KEY,
    REQUESTS_ANSWERED_TYPE_KEY, RecipientDirectory, RequestFacts, personal_org, qualified_agent,
};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction};
use url::Url;
use uuid::Uuid;

const COMMENT_TYPE_KEY: &str = "comments.mentioned";

/// Core and Auth backed `RecipientDirectory` over the server's database.
#[derive(Clone)]
pub(crate) struct ServerNotificationDirectory {
    database: Database,
    web_base: Url,
    short_links_released: bool,
    settings: LibrarySettings,
    policy: Arc<dyn CallerPolicy>,
    catalogs: Arc<Catalogs>,
}

impl Debug for ServerNotificationDirectory {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServerNotificationDirectory")
            .finish_non_exhaustive()
    }
}

impl ServerNotificationDirectory {
    pub(crate) fn new(
        database: Database,
        (web_base, short_links_released): (Url, bool),
        (policy, catalogs): (Arc<dyn CallerPolicy>, Arc<Catalogs>),
        settings: LibrarySettings,
    ) -> Self {
        Self {
            database,
            web_base,
            short_links_released,
            settings,
            policy,
            catalogs,
        }
    }

    fn db(&self) -> &DatabaseConnection {
        self.database.connection()
    }

    async fn read_on(
        &self,
        tx: &DatabaseTransaction,
        r: &NotificationReader,
        candidates: &[NotificationCandidate],
    ) -> Result<HashMap<Uuid, CurrentNotification>> {
        let (exports, other): (Vec<_>, Vec<_>) = candidates
            .iter()
            .cloned()
            .partition(|c| c.type_key == EXPORT_READY_TYPE_KEY);
        let (operator_exports, other): (Vec<_>, Vec<_>) = other.into_iter().partition(|c| {
            matches!(
                c.type_key.as_str(),
                ACCOUNT_EXPORTED_TYPE_KEY | ACCOUNT_CONTENT_ERASED_TYPE_KEY
            )
        });
        let (comments, other): (Vec<_>, Vec<_>) = other
            .into_iter()
            .partition(|c| c.type_key == COMMENT_TYPE_KEY);
        let (answers, other): (Vec<_>, Vec<_>) = other.into_iter().partition(|c| {
            matches!(
                c.type_key.as_str(),
                REQUESTS_ANSWERED_TYPE_KEY
                    | DECISIONS_RECORDED_TYPE_KEY
                    | DECISIONS_ANSWERED_TYPE_KEY
                    | RELAY_COPY_TYPE_KEY
            )
        });
        let mut out = read_notifications_on(tx, self, r, &other).await?;
        out.extend(self.export_reads(tx, r, &exports).await?);
        out.extend(self.operator_export_reads(tx, r, &operator_exports).await?);
        out.extend(self.answer_reads(tx, r, &answers).await?);
        out.extend(self.comment_reads(tx, r, &comments).await?);
        Ok(out)
    }

    async fn comment_reads(
        &self,
        tx: &DatabaseTransaction,
        r: &NotificationReader,
        comments: &[NotificationCandidate],
    ) -> Result<HashMap<Uuid, CurrentNotification>> {
        let mut out = HashMap::new();
        if comments.is_empty() {
            return Ok(out);
        }
        let mut reads = HashMap::new();
        if account_is_readable(tx, r).await?
            && let Some(caller) = self.reader_caller(tx, r).await?
        {
            let candidates: Vec<_> = comments.iter().map(core_candidate).collect();
            reads = read_comment_notifications_in(
                tx,
                &caller,
                self.policy.as_ref(),
                (&self.web_base, self.short_links_released),
                &candidates,
            )
            .await?;
        }
        for candidate in comments {
            let current = reads
                .remove(&candidate.id)
                .map_or(CurrentNotification::Denied, |read| {
                    let facts = CommentNoticeFacts {
                        quote: read.quote,
                        erased: read.erased,
                        removal: read.removal,
                        link: read.link,
                        records: read.records,
                    };
                    CurrentNotification::Ready(
                        NotificationFacts::builder()
                            .names(as_values(read.names))
                            .comment(Some(Box::new(facts)))
                            .build(),
                    )
                });
            out.insert(candidate.id, current);
        }
        Ok(out)
    }

    /// An export's mail goes only while its starter could save it.
    async fn export_reads(
        &self,
        tx: &DatabaseTransaction,
        r: &NotificationReader,
        candidates: &[NotificationCandidate],
    ) -> Result<HashMap<Uuid, CurrentNotification>> {
        if candidates.is_empty() {
            return Ok(HashMap::new());
        }
        let export = |c: &NotificationCandidate| c.refs.record.as_ref().map(|record| record.id);
        let mut names = HashMap::new();
        if account_is_readable(tx, r).await?
            && let Some(caller) = self.reader_caller(tx, r).await?
        {
            let ids: Vec<_> = candidates.iter().filter_map(export).collect();
            let asked = (self.policy.as_ref(), self.catalogs.as_ref());
            names = savable_exports_in(tx, asked, &caller, &ids).await?;
        }
        Ok(candidates
            .iter()
            .map(|candidate| {
                let found =
                    export(candidate).and_then(|id| Some((id, export_name(names.get(&id)?))));
                let current = found.map_or(CurrentNotification::Denied, |named| {
                    CurrentNotification::Ready(
                        NotificationFacts::builder()
                            .names(BTreeMap::from([named]))
                            .build(),
                    )
                });
                (candidate.id, current)
            })
            .collect())
    }

    /// An operator export notice reads its reason from `operator_act` scoped to the recipient account.
    async fn operator_export_reads(
        &self,
        tx: &DatabaseTransaction,
        r: &NotificationReader,
        candidates: &[NotificationCandidate],
    ) -> Result<HashMap<Uuid, CurrentNotification>> {
        if candidates.is_empty() {
            return Ok(HashMap::new());
        }
        let act_id = |c: &NotificationCandidate| {
            c.refs
                .record
                .as_ref()
                .filter(|rec| rec.kind == "operator_act")
                .map(|rec| rec.id)
        };
        let mut reasons = HashMap::new();
        if account_is_readable(tx, r).await? {
            let ids: Vec<_> = candidates.iter().filter_map(act_id).collect();
            reasons = operator_act_reasons_in(tx, r.account_id, &ids).await?;
        }
        Ok(candidates
            .iter()
            .map(|candidate| {
                let reason = act_id(candidate).and_then(|id| reasons.remove(&id));
                let current = reason.map_or(CurrentNotification::Denied, |reason| {
                    CurrentNotification::Ready(
                        NotificationFacts::builder()
                            .names(BTreeMap::new())
                            .operator_reason(Some(reason))
                            .build(),
                    )
                });
                (candidate.id, current)
            })
            .collect())
    }

    async fn answer_reads(
        &self,
        tx: &DatabaseTransaction,
        r: &NotificationReader,
        candidates: &[NotificationCandidate],
    ) -> Result<HashMap<Uuid, CurrentNotification>> {
        if candidates.is_empty() {
            return Ok(HashMap::new());
        }
        let mut reads = HashMap::new();
        if account_is_readable(tx, r).await?
            && let Some(caller) = self.reader_caller(tx, r).await?
        {
            let event_ids: Vec<_> = candidates
                .iter()
                .filter_map(|candidate| match candidate.source {
                    NotificationSource::Event { id, .. } => Some(id),
                    NotificationSource::Slot { .. } => None,
                })
                .collect();
            reads = read_decisions_in(
                tx,
                &caller,
                self.policy.as_ref(),
                (&self.web_base, &self.settings),
                &event_ids,
            )
            .await?;
        }
        let mut out = HashMap::with_capacity(candidates.len());
        for candidate in candidates {
            let current = match candidate.source {
                NotificationSource::Event { id, .. } => reads.get(&id).cloned(),
                NotificationSource::Slot { .. } => None,
            }
            .map_or(CurrentNotification::Denied, decision_notification);
            out.insert(candidate.id, current);
        }
        let names = out.values_mut().filter_map(|current| match current {
            CurrentNotification::Ready(facts) => Some(&mut facts.names),
            _ => None,
        });
        word_namespaces(tx, names).await?;
        name_agent_sponsors(tx, candidates, &mut out).await?;
        add_tool_codes(tx, &mut out).await?;
        Ok(out)
    }

    async fn reader_caller(
        &self,
        tx: &DatabaseTransaction,
        r: &NotificationReader,
    ) -> Result<Option<Caller>> {
        let (Some(tid), Some(pid)) = (r.tenant_id, r.person_id) else {
            return Ok(None);
        };
        let Some(current) = recipient_caller(tx, r.account_id, (tid, pid)).await? else {
            return Ok(None);
        };
        let mut caller = r.caller.clone().unwrap_or_else(|| current.clone());
        if caller.account_id != current.account_id
            || caller.tenant_id != current.tenant_id
            || caller.person_id != current.person_id
        {
            return Ok(None);
        }
        caller.tenant_kind = current.tenant_kind;
        caller.org_role = current.org_role;
        Ok(Some(caller))
    }
}

/// The recipient as their own call would arrive; `None` once they have left the namespace.
pub(crate) async fn recipient_caller(
    tx: &DatabaseTransaction,
    account_id: Uuid,
    (tid, pid): (Uuid, Uuid),
) -> Result<Option<Caller>> {
    let mut identities = person_identities_in(tx, tid, &[pid]).await?;
    let Some((account, role)) = identities.remove(&pid).filter(|(id, _)| *id == account_id) else {
        return Ok(None);
    };
    let personal = personal_namespaces_in(tx, &[account]).await?.get(&account) == Some(&(tid, pid));
    let tenant_kind = if personal {
        TenantKind::Personal
    } else {
        TenantKind::Org
    };
    if !personal && role.is_none() {
        return Ok(None);
    }
    Ok(Some(
        Caller::builder()
            .account_id(Some(account.to_string()))
            .tenant_id(tid.to_string())
            .person_id(pid.to_string())
            .tenant_kind(tenant_kind)
            .org_role(if personal { None } else { role })
            .agent(None)
            .agent_sign_in_id(None)
            .build(),
    ))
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

    fn languages<'a>(
        &'a self,
        a: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountLanguage>>> {
        Box::pin(async move { Ok(account_languages_in(self.db(), a).await?) })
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

    fn account_stops<'a>(
        &'a self,
        a: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountStop>>> {
        Box::pin(async move {
            let stops = account_stops_in(self.db(), a).await?;
            Ok(stops
                .into_iter()
                .map(|(id, stop)| (id, from_auth_stop(stop)))
                .collect())
        })
    }

    fn read_notifications<'a>(
        &'a self,
        r: &'a NotificationReader,
        cands: &'a [NotificationCandidate],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, CurrentNotification>>> {
        Box::pin(async move {
            if cands.is_empty() {
                return Ok(HashMap::new());
            }
            let tx = begin_read(self.db()).await?;
            let result = self.read_on(&tx, r, cands).await?;
            tx.commit().await?;
            Ok(result)
        })
    }

    fn read_notifications_in<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        r: &'a NotificationReader,
        cands: &'a [NotificationCandidate],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, CurrentNotification>>> {
        Box::pin(async move { self.read_on(tx, r, cands).await })
    }

    fn read_digest_tasks<'a>(
        &'a self,
        reader: &'a NotificationReader,
        records: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, InboxTask>>> {
        Box::pin(async move {
            if records.is_empty() {
                return Ok(HashMap::new());
            }
            let tx = begin_read(self.db()).await?;
            let mut tasks = HashMap::new();
            if account_is_readable(&tx, reader).await?
                && let Some(caller) = self.reader_caller(&tx, reader).await?
            {
                let scope = inbox_scope_in(&tx, &caller, &caller.tenant_id).await?;
                tasks = read_inbox_records_by_policy(
                    &tx,
                    (self.policy.as_ref(), &caller),
                    &scope,
                    records,
                )
                .await?
                .tasks;
            }
            tx.commit().await?;
            Ok(tasks)
        })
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

    fn names<'a>(&'a self, ids: &'a [Uuid]) -> BoxFuture<'a, Result<BTreeMap<Uuid, Value>>> {
        Box::pin(async move {
            let mut names = notification_names_in(self.db(), ids).await?;
            let miss: Vec<_> = ids
                .iter()
                .copied()
                .filter(|id| !names.contains_key(id))
                .collect();
            names.extend(resolve_auth_names(self.db(), &miss).await?);
            let mut names = as_values(names);
            word_namespaces(self.db(), [&mut names]).await?;
            Ok(names)
        })
    }

    fn space_paths<'a>(&'a self, ids: &'a [Uuid]) -> BoxFuture<'a, Result<BTreeMap<Uuid, String>>> {
        Box::pin(async move { Ok(space_paths_in(self.db(), ids).await?) })
    }

    fn identical_questions<'a>(
        &'a self,
        asks: &'a [IdenticalAsk],
    ) -> BoxFuture<'a, Result<HashSet<(Uuid, Uuid)>>> {
        Box::pin(async move {
            if asks.is_empty() {
                return Ok(HashSet::new());
            }
            let asks: Vec<_> = asks
                .iter()
                .map(|ask| IdenticalQuestionAsk {
                    request_id: ask.request_id,
                    person_id: ask.person_id,
                    tenant_id: ask.tenant_id,
                    earlier: ask.earlier.clone(),
                })
                .collect();
            Ok(identical_questions_in(self.db(), &asks).await?)
        })
    }

    fn moment_facts<'a>(
        &'a self,
        r: &'a NotificationReader,
        eids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, BTreeMap<Uuid, Value>>>> {
        Box::pin(async move { moment_facts_on(self.db(), r, eids).await })
    }

    fn moment_facts_in<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        r: &'a NotificationReader,
        eids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, BTreeMap<Uuid, Value>>>> {
        Box::pin(async move { moment_facts_on(tx, r, eids).await })
    }
}

fn decision_notification(read: DecisionNotificationRead) -> CurrentNotification {
    let facts = DecisionFacts {
        asker_id: read.asker_id,
        can_not_me: read.can_not_me,
        agent_id: read.agent_id,
        vendor_name: read.vendor_name,
        option_label: read.option_label,
        voided: read.voided,
        voided_by: read.voided_by,
        decider_id: read.decider_id,
        decision: read.decision,
        request_kind: read.request_kind,
        target_key: read.target_key,
        target_title: read.target_title,
        words: read.words,
        space_id: read.space_id,
        decided_at: read.decided_at,
        link: read.link,
        decision_id: read.decision_id,
        offered_goal: read.offered_goal,
    };
    CurrentNotification::Ready(
        NotificationFacts::builder()
            .names(as_values(read.names))
            .decision(Some(Box::new(facts)))
            .build(),
    )
}

async fn read_notifications_on(
    conn: &DatabaseTransaction,
    directory: &ServerNotificationDirectory,
    r: &NotificationReader,
    cands: &[NotificationCandidate],
) -> Result<HashMap<Uuid, CurrentNotification>> {
    if cands.is_empty() {
        return Ok(HashMap::new());
    }
    if !account_is_readable(conn, r).await? {
        let deny = |c: &NotificationCandidate| (c.id, CurrentNotification::Denied);
        return Ok(cands.iter().map(deny).collect());
    }
    let core: Vec<_> = cands.iter().map(core_candidate).collect();
    let mut dec = read_notifications_in(conn, r.tenant_id, r.person_id, &core).await?;
    let (prepared, mut out) = prepare_requests_on(conn, directory, r, cands, &mut dec).await?;
    add_request_unresolved_ids(&prepared, &mut dec);
    let ids = unresolved_names(&dec);
    let extra = resolve_names(conn, &ids).await?;
    if let Some(person_id) = r.person_id {
        if !prepared.requests.is_empty() {
            for (candidate_id, facts) in prepared.requests {
                let Some(decision) = dec.remove(&candidate_id) else {
                    continue;
                };
                if let Some(current) = map_request_current(facts, decision, &extra, person_id) {
                    out.insert(candidate_id, current);
                }
            }
        }
        for (candidate_id, (agent_id, sponsor_id)) in prepared.summaries {
            let Some(decision) = dec.remove(&candidate_id) else {
                continue;
            };
            if let Some(current) =
                map_summary_current((agent_id, sponsor_id), decision, &extra, person_id)
            {
                out.insert(candidate_id, current);
            }
        }
    }
    out.extend(map_decisions(
        dec,
        &extra,
        (&directory.web_base, directory.short_links_released),
    ));
    let names = out.values_mut().filter_map(|current| match current {
        CurrentNotification::Ready(facts) => Some(&mut facts.names),
        _ => None,
    });
    word_namespaces(conn, names).await?;
    name_agent_sponsors(conn, cands, &mut out).await?;
    add_tool_codes(conn, &mut out).await?;
    Ok(out)
}

/// Adds the tool of each agent and sign-in the facts name, for its mark.
async fn add_tool_codes<C: ConnectionTrait + Sync>(
    conn: &C,
    out: &mut HashMap<Uuid, CurrentNotification>,
) -> Result<()> {
    let ready = |current: &CurrentNotification| match current {
        CurrentNotification::Ready(facts) => Some(facts.names.keys().copied().collect::<Vec<_>>()),
        _ => None,
    };
    let ids: Vec<Uuid> = out.values().filter_map(ready).flatten().collect();
    let codes = tool_codes_in(conn, &ids).await?;
    for current in out.values_mut() {
        if let CurrentNotification::Ready(facts) = current {
            facts.vendor_codes = facts
                .names
                .keys()
                .filter_map(|id| Some((*id, codes.get(id)?.clone())))
                .collect();
        }
    }
    Ok(())
}

/// Adds the person of each update's agent, unless that person was erased. A request already
/// words its agent with the person.
async fn name_agent_sponsors<C: ConnectionTrait + Sync>(
    conn: &C,
    cands: &[NotificationCandidate],
    out: &mut HashMap<Uuid, CurrentNotification>,
) -> Result<()> {
    let agents: Vec<(Uuid, Uuid)> = cands
        .iter()
        .filter(|c| !matches!(c.kind, NotificationReadKind::Request))
        .filter(|c| matches!(out.get(&c.id), Some(CurrentNotification::Ready(_))))
        .filter_map(|c| Some((c.id, c.agent_id?)))
        .collect();
    if agents.is_empty() {
        return Ok(());
    }
    let ids: Vec<_> = agents.iter().map(|&(_, agent)| agent).collect();
    let sponsors = agent_sponsors_in(conn, &ids).await?;
    let people = present_people(conn, sponsors.values().copied()).await?;
    let names = notification_names_in(conn, &people).await?;
    for (candidate, agent) in agents {
        if let Some(CurrentNotification::Ready(facts)) = out.get_mut(&candidate) {
            facts.agent_sponsor = sponsors
                .get(&agent)
                .and_then(|person| Some((*person, names.get(person)?.clone())));
        }
    }
    Ok(())
}

/// The people whose names may still be read: all but the erased.
async fn present_people<C: ConnectionTrait + Sync>(
    conn: &C,
    people: impl Iterator<Item = Uuid>,
) -> Result<Vec<Uuid>> {
    let mut people: BTreeSet<_> = people.collect();
    let scopes: Vec<_> = people
        .iter()
        .map(|&id| Scope::builder().kind(ScopeKind::Record).id(id).build())
        .collect();
    for tombstone in covering_tombstones(conn, &scopes).await? {
        if tombstone.cause != ErasureCause::Deletion {
            people.remove(&tombstone.scope.id);
        }
    }
    Ok(people.into_iter().collect())
}

#[derive(Default)]
struct PreparedRequests {
    requests: HashMap<Uuid, RequestNotificationFacts>,
    summaries: HashMap<Uuid, (Uuid, Uuid)>,
}

fn add_request_unresolved_ids(
    prepared: &PreparedRequests,
    dec: &mut HashMap<Uuid, NotificationReadDecision>,
) {
    for (id, facts) in &prepared.requests {
        if let Some(NotificationReadDecision::Ready { unresolved_ids, .. }) = dec.get_mut(id) {
            unresolved_ids.insert(facts.asker_person_id);
            unresolved_ids.extend(facts.asker_agent_id);
            unresolved_ids.extend(facts.passed_from);
        }
    }
    for (id, &(agent_id, sponsor_id)) in &prepared.summaries {
        if let Some(NotificationReadDecision::Ready { unresolved_ids, .. }) = dec.get_mut(id) {
            unresolved_ids.insert(agent_id);
            unresolved_ids.insert(sponsor_id);
        }
    }
}

async fn prepare_requests_on(
    conn: &DatabaseTransaction,
    directory: &ServerNotificationDirectory,
    r: &NotificationReader,
    cands: &[NotificationCandidate],
    dec: &mut HashMap<Uuid, NotificationReadDecision>,
) -> Result<(PreparedRequests, HashMap<Uuid, CurrentNotification>)> {
    let eligible = partition_request_candidates(cands, dec);
    let (Some(tenant_id), Some(person_id)) = (r.tenant_id, r.person_id) else {
        for (candidate, _) in eligible.requests.into_iter().chain(eligible.summaries) {
            dec.remove(&candidate);
        }
        return Ok((PreparedRequests::default(), HashMap::new()));
    };
    let mut prepared = PreparedRequests::default();
    let mut out = HashMap::new();
    if !eligible.requests.is_empty() {
        let request_ids: Vec<Uuid> = eligible.requests.iter().map(|(_, id)| *id).collect();
        let reads = if let Some(caller) = directory.reader_caller(conn, r).await? {
            request_notifications_in(
                conn,
                (directory.policy.as_ref(), &caller),
                (directory.web_base.as_str(), &directory.catalogs),
                &request_ids,
            )
            .await?
        } else {
            HashMap::new()
        };
        for (candidate_id, request_id) in eligible.requests {
            match reads.get(&request_id) {
                Some(RequestNotificationRead::Open(facts)) => {
                    prepared
                        .requests
                        .insert(candidate_id, facts.as_ref().clone());
                }
                Some(RequestNotificationRead::Closed) => {
                    dec.remove(&candidate_id);
                    out.insert(candidate_id, CurrentNotification::Resolved);
                }
                None => {
                    dec.remove(&candidate_id);
                }
            }
        }
    }
    if !eligible.summaries.is_empty() {
        let agent_ids: Vec<Uuid> = eligible.summaries.iter().map(|(_, id)| *id).collect();
        let sponsors = waiting_agent_sponsors_in(conn, tenant_id, person_id, &agent_ids).await?;
        for (candidate_id, agent_id) in eligible.summaries {
            if let Some(&sponsor_id) = sponsors.get(&agent_id) {
                prepared
                    .summaries
                    .insert(candidate_id, (agent_id, sponsor_id));
            } else {
                dec.remove(&candidate_id);
                out.insert(candidate_id, CurrentNotification::Resolved);
            }
        }
    }
    Ok((prepared, out))
}

#[derive(Default)]
struct EligibleRequests {
    requests: Vec<(Uuid, Uuid)>,
    summaries: Vec<(Uuid, Uuid)>,
}

fn partition_request_candidates(
    cands: &[NotificationCandidate],
    dec: &mut HashMap<Uuid, NotificationReadDecision>,
) -> EligibleRequests {
    let mut eligible = EligibleRequests::default();
    for c in cands
        .iter()
        .filter(|c| matches!(c.kind, NotificationReadKind::Request))
    {
        if !matches!(dec.get(&c.id), Some(NotificationReadDecision::Ready { .. })) {
            continue;
        }
        if matches!(c.source, NotificationSource::Slot { .. }) {
            let Some(agent_id) = c.agent_id else {
                dec.remove(&c.id);
                continue;
            };
            eligible.summaries.push((c.id, agent_id));
            continue;
        }
        let Some(request_id) = c
            .refs
            .record
            .as_ref()
            .filter(|record| record.kind == "request")
            .map(|record| record.id)
        else {
            dec.remove(&c.id);
            continue;
        };
        eligible.requests.push((c.id, request_id));
    }
    eligible
}

fn unresolved_names(dec: &HashMap<Uuid, NotificationReadDecision>) -> Vec<Uuid> {
    let mut ids = BTreeSet::new();
    for decision in dec.values() {
        if let NotificationReadDecision::Ready { unresolved_ids, .. } = decision {
            ids.extend(unresolved_ids.iter().copied());
        }
    }
    ids.into_iter().collect()
}

fn map_request_current(
    facts: RequestNotificationFacts,
    decision: NotificationReadDecision,
    extra: &BTreeMap<Uuid, String>,
    reader_person_id: Uuid,
) -> Option<CurrentNotification> {
    let NotificationReadDecision::Ready {
        mut names,
        unresolved_ids,
        ..
    } = decision
    else {
        return None;
    };
    for id in unresolved_ids {
        if let Some(name) = extra.get(&id) {
            names.insert(id, name.clone());
        }
    }
    let asker_id = facts.asker_agent_id.unwrap_or(facts.asker_person_id);
    let mut names = as_values(names);
    // The provenance below takes the agent's place among the names.
    let asker_agent_name = facts.asker_agent_id.and_then(|id| names.get(&id).cloned());
    let provenance = request_provenance(&facts, &names, reader_person_id)?;
    if let Some(agent_id) = facts.asker_agent_id {
        names.insert(agent_id, provenance.clone());
    }
    let link = Url::parse(&facts.link).ok()?;
    let request = RequestFacts {
        asker_id,
        asker_agent_id: facts.asker_agent_id,
        asker_agent_name,
        provenance,
        target_key: facts.target_key,
        target_title: facts.target_title,
        missing_target: facts.missing_target,
        words: facts.words,
        options: facts.options,
        blocking_since: facts.blocking_since,
        waiting_since: facts.waiting_since,
        link,
        passed_from: facts.passed_from,
        offer: facts.offer,
        join: facts.kind == "agent_join",
    };
    Some(CurrentNotification::Ready(
        NotificationFacts::builder()
            .names(names)
            .identical_open_requests(facts.identical_open)
            .request(Some(Box::new(request)))
            .build(),
    ))
}

fn map_summary_current(
    (agent_id, sponsor_id): (Uuid, Uuid),
    decision: NotificationReadDecision,
    extra: &BTreeMap<Uuid, String>,
    reader_person_id: Uuid,
) -> Option<CurrentNotification> {
    let NotificationReadDecision::Ready {
        mut names,
        unresolved_ids,
        ..
    } = decision
    else {
        return None;
    };
    for id in unresolved_ids {
        if let Some(name) = extra.get(&id) {
            names.insert(id, name.clone());
        }
    }
    let mut names = as_values(names);
    let agent = agent_for_reader(agent_id, sponsor_id, &names, reader_person_id)?;
    names.insert(agent_id, agent);
    Some(CurrentNotification::Ready(
        NotificationFacts::builder().names(names).build(),
    ))
}

fn agent_for_reader(
    agent_id: Uuid,
    asker_person_id: Uuid,
    names: &BTreeMap<Uuid, Value>,
    reader_person_id: Uuid,
) -> Option<Value> {
    let agent = names.get(&agent_id)?.clone();
    if asker_person_id == reader_person_id {
        return Some(agent);
    }
    let person = names.get(&asker_person_id)?.clone();
    Some(Value::Message(qualified_agent(agent, person)))
}

fn request_provenance(
    facts: &RequestNotificationFacts,
    names: &BTreeMap<Uuid, Value>,
    reader_person_id: Uuid,
) -> Option<Value> {
    let Some(agent_id) = facts.asker_agent_id else {
        return names.get(&facts.asker_person_id).cloned();
    };
    agent_for_reader(agent_id, facts.asker_person_id, names, reader_person_id)
}

async fn moment_facts_on<C: ConnectionTrait + Sync>(
    conn: &C,
    r: &NotificationReader,
    eids: &[Uuid],
) -> Result<HashMap<Uuid, BTreeMap<Uuid, Value>>> {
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
    let facts = moment_facts(conn, &reader, eids).await?;
    let mut facts: HashMap<_, _> = facts
        .into_iter()
        .map(|(event, names)| (event, as_values(names)))
        .collect();
    word_namespaces(conn, facts.values_mut()).await?;
    Ok(facts)
}

/// Words each Personal namespace's stored name in `maps` as answers do.
async fn word_namespaces<'a, C: ConnectionTrait + Sync>(
    conn: &C,
    maps: impl IntoIterator<Item = &'a mut BTreeMap<Uuid, Value>>,
) -> Result<()> {
    let mut maps: Vec<_> = maps.into_iter().collect();
    let ids: Vec<_> = maps
        .iter()
        .flat_map(|names| names.keys().copied())
        .collect();
    let personal = personal_tenants_in(conn, &ids).await?;
    for (id, name) in maps.iter_mut().flat_map(|names| names.iter_mut()) {
        if personal.contains(id) {
            let person = mem::replace(name, Value::Text(String::new()));
            *name = Value::Message(personal_org(person));
        }
    }
    Ok(())
}

/// Stored names as the values notices say.
fn as_values(names: BTreeMap<Uuid, String>) -> BTreeMap<Uuid, Value> {
    let value = |(id, name)| (id, Value::Text(name));
    names.into_iter().map(value).collect()
}

/// What an export holds, as `savable_exports_in` answers it.
fn export_name((kind, stored): &(TenantKind, String)) -> Value {
    let name = Value::Text(stored.clone());
    match kind {
        TenantKind::Org => name,
        TenantKind::Personal => Value::Message(personal_org(name)),
    }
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

fn from_auth_stop(stop: AuthStop) -> AccountStop {
    match stop {
        AuthStop::Restarted { at } => AccountStop::Restarted { at },
        AuthStop::Stopped => AccountStop::Stopped,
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

async fn resolve_names<C: ConnectionTrait + Sync>(
    c: &C,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, String>> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut found = notification_names_in(c, ids).await?;
    let miss: Vec<_> = ids
        .iter()
        .copied()
        .filter(|id| !found.contains_key(id))
        .collect();
    if !miss.is_empty() {
        found.extend(resolve_auth_names(c, &miss).await?);
    }
    Ok(found)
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
    (web_base, short_links_released): (&Url, bool),
) -> HashMap<Uuid, CurrentNotification> {
    let mut out = HashMap::with_capacity(dec.len());
    for (id, d) in dec {
        let cur = match d {
            NotificationReadDecision::Denied => CurrentNotification::Denied,
            NotificationReadDecision::Ready {
                mut names,
                proposal,
                goal,
                unresolved_ids,
            } => {
                for k in unresolved_ids {
                    if let Some(v) = extra.get(&k) {
                        names.insert(k, v.clone());
                    }
                }
                let goal = goal.map(|(title, token)| {
                    let short_link = short_links_released
                        .then(|| short_link_address(web_base.as_str(), LinkKind::Goal, &token));
                    Box::new(GoalNoticeFacts { title, short_link })
                });
                let f = NotificationFacts::builder()
                    .names(as_values(names))
                    .proposal(proposal)
                    .goal(goal)
                    .build();
                CurrentNotification::Ready(f)
            }
        };
        out.insert(id, cur);
    }
    out
}
