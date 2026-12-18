use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use chrono::{DateTime, FixedOffset};
use lorebay_storage::{
    ErasureCause,
    ErasureCause::{Deletion, Erasure, Removal},
    Scope,
    ScopeKind::{self, File, Record, Space, Tenant},
    covering_tombstones,
};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, JoinType, QueryFilter,
    QuerySelect, RelationTrait,
};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use self::NotificationObjectKind::RelayDecision;
use self::NotificationReadDecision::{Denied, Ready};
use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::knowledge::display_name_or_derived;
use super::space_access::{SpaceAccessError, check_caller_namespace};
use super::stored::require_stored_id;
use crate::entity::{
    event, member, space as sp, space_agent_file as saf, space_knowledge as sk,
    space_person as sperson, space_person_request as spr, space_slug as spslug,
    space_task as stask, space_tenant as st, space_tenant_slug as sts,
};
use crate::{CallTarget, Caller, LibraryState, TenantError};

/// Current display fact for one record referenced by an Inbox update.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct InboxRecordFact {
    pub id: Option<String>,
    pub key: String,
    pub kind: Option<String>,
    pub state: Option<String>,
    pub title: Option<String>,
}

/// Identifies a candidate object reference for [`read_inbox_record`].
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxRecordRef {
    pub id: Uuid,
    #[builder(default = None)]
    pub key: Option<String>,
    pub kind: String,
}

/// Verified namespace identity, caller person ID, and openable spaces from one read snapshot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InboxScope {
    pub person_id: Uuid,
    pub spaces: HashMap<Uuid, InboxSpace>,
    pub tenant_id: Uuid,
    pub tenant_name: String,
    pub tenant_slug: String,
}

/// One space openable by the reader in the Inbox's namespace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InboxSpace {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
}

impl InboxScope {
    /// Matches a space reference by ID or current slug inside the reader's openable spaces.
    pub fn resolve_space(&self, reference: &str) -> Option<Uuid> {
        if let Ok(id) = Uuid::parse_str(reference)
            && self.spaces.contains_key(&id)
        {
            return Some(id);
        }
        self.spaces
            .values()
            .find(|space| space.slug == reference)
            .map(|space| space.id)
    }

    /// Returns the IDs of every space openable by the reader in this namespace.
    pub fn visible_space_ids(&self) -> HashSet<Uuid> {
        self.spaces.keys().copied().collect()
    }
}

/// Which read rules apply to a candidate notification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotificationObjectKind {
    DigestUpdate,
    Notice,
    RelayDecision { record_id: Option<Uuid> },
}

/// Core's access decision and resolved display names for one candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NotificationReadDecision {
    Denied,
    Ready {
        names: BTreeMap<Uuid, String>,
        relay_decision: Option<RelayDecisionRead>,
        unresolved_ids: BTreeSet<Uuid>,
    },
}

/// One candidate notification to recheck against current Core records.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationReadCandidate {
    pub agent_id: Option<Uuid>,
    pub event_id: Option<Uuid>,
    pub id: Uuid,
    pub kind: NotificationObjectKind,
    pub refs: Vec<(String, Uuid)>,
    pub space_id: Option<Uuid>,
    pub type_key: String,
}

/// Current request decision summary for a relay copy email.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RelayDecisionRead {
    pub agent_id: Uuid,
    pub lines: Vec<String>,
    pub space_id: Uuid,
    pub subject: String,
}

macro_rules! fetch {
    ($c:expr, $e:ident, $ids:expr, $id:ident, [$($col:ident),+], $row:ty $(, $f:expr)*) => {{
        let base = $e::Entity::find().select_only().columns([$($e::Column::$col),+]);
        $(let base = base.filter($f);)*
        let mut out: Vec<$row> = Vec::new();
        for ch in unique_ids($ids).chunks(READ_BATCH) {
            let q = base.clone().filter($e::Column::$id.is_in(ch.iter().copied()));
            out.extend(q.into_tuple::<$row>().all($c).await?);
        }
        out
    }};
}

/// Asks the caller policy with `operation`, then answers the person's tenant, person ID and
/// Verifies namespace access once and returns the caller's person ID, namespace info, and
/// readable spaces from one snapshot. A foreign namespace answers `TenantError::NotFound`.
pub async fn inbox_scope(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    operation: &'static str,
) -> Result<InboxScope, SpaceAccessError> {
    caller.person()?;
    state
        .run_read(caller, operation, CallTarget::None, async |handle| {
            let tx = handle.transaction();
            let tenant = check_caller_namespace(tx, caller, namespace).await?;
            let (tenant_id, person_id) = (
                require_stored_id(&tenant.id)?,
                require_stored_id(caller.person_id())?,
            );
            let person_ok = sperson::Entity::find_by_id(person_id)
                .filter(sperson::Column::TenantId.eq(tenant_id))
                .filter(sperson::Column::RemovedAt.is_null())
                .filter(sperson::Column::Left.eq(false))
                .one(tx)
                .await?
                .is_some();
            if !person_ok || is_tombstoned(tx, Tenant, tenant_id).await? {
                return Err(TenantError::NotFound.into());
            }
            Ok(InboxScope {
                person_id,
                spaces: readable_inbox_spaces(tx, tenant_id, person_id).await?,
                tenant_id,
                tenant_name: tenant.name,
                tenant_slug: tenant.slug,
            })
        })
        .await
}

/// Reads current record facts for Inbox detail, distinguishing removed records from lost access.
pub async fn read_inbox_record(
    connection: &impl ConnectionTrait,
    scope: &InboxScope,
    target: &InboxRecordRef,
) -> Result<Option<InboxRecordFact>, DbErr> {
    match target.kind.as_str() {
        "knowledge" => read_inbox_knowledge(connection, scope, target).await,
        "task" => read_inbox_task(connection, scope, target).await,
        _ => Ok(target.key.clone().map(|key| InboxRecordFact {
            key,
            ..InboxRecordFact::default()
        })),
    }
}

async fn readable_inbox_spaces(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    person_id: Uuid,
) -> Result<HashMap<Uuid, InboxSpace>, DbErr> {
    let rows: Vec<(Uuid, String, String)> = member::Entity::find()
        .select_only()
        .columns([sp::Column::Id, sp::Column::Name])
        .column(spslug::Column::Slug)
        .join(JoinType::InnerJoin, member::Relation::Space.def())
        .join(JoinType::InnerJoin, sp::Relation::SpaceSlug.def())
        .filter(sp::Column::TenantId.eq(tenant_id))
        .filter(member::Column::AccountId.eq(person_id))
        .filter(member::Column::AgentId.is_null())
        .filter(member::Column::State.eq(MEMBER_ACTIVE_STATE))
        .filter(member::Column::RemovedAt.is_null())
        .filter(spslug::Column::RetainedAt.is_null())
        .into_tuple()
        .all(c)
        .await?;
    let scopes: Vec<_> = rows
        .iter()
        .map(|(id, _, _)| Scope::builder().kind(Space).id(*id).build())
        .collect();
    let mut hidden = HashSet::new();
    for chunk in scopes.chunks(TOMBSTONE_BATCH) {
        let erased = covering_tombstones(c, chunk)
            .await
            .map_err(|e| DbErr::Custom(e.to_string()))?;
        hidden.extend(erased.into_iter().map(|t| t.scope.id));
    }
    Ok(rows
        .into_iter()
        .filter(|(id, _, _)| !hidden.contains(id))
        .map(|(id, name, slug)| (id, InboxSpace { id, name, slug }))
        .collect())
}

async fn read_inbox_task(
    c: &impl ConnectionTrait,
    scope: &InboxScope,
    target: &InboxRecordRef,
) -> Result<Option<InboxRecordFact>, DbErr> {
    let row: Option<(Uuid, Uuid, Uuid, String, i64, String)> = stask::Entity::find_by_id(target.id)
        .select_only()
        .columns([
            stask::Column::TenantId,
            stask::Column::SpaceId,
            stask::Column::RandomId,
            stask::Column::Title,
            stask::Column::Number,
            stask::Column::State,
        ])
        .into_tuple()
        .one(c)
        .await?;
    let Some((tenant_id, space_id, random_id, title, number, state)) = row else {
        return Ok(target.key.clone().map(|k| removed_fact("task", k)));
    };
    if tenant_id != scope.tenant_id || !scope.spaces.contains_key(&space_id) {
        return Ok(target.key.clone().map(|key| InboxRecordFact {
            key,
            ..InboxRecordFact::default()
        }));
    }
    let key = format_key(KeyKind::Task, number);
    if is_tombstoned(c, Record, target.id).await? {
        return Ok(Some(removed_fact("task", key)));
    }
    Ok(Some(InboxRecordFact {
        id: Some(encode_task_id(random_id)),
        key,
        kind: Some("task".into()),
        state: Some(state),
        title: Some(title),
    }))
}

async fn read_inbox_knowledge(
    c: &impl ConnectionTrait,
    scope: &InboxScope,
    target: &InboxRecordRef,
) -> Result<Option<InboxRecordFact>, DbErr> {
    type Row = (
        Uuid,
        Uuid,
        i64,
        String,
        Option<String>,
        Option<DateTime<FixedOffset>>,
        Option<i64>,
    );
    let row: Option<Row> = sk::Entity::find_by_id(target.id)
        .select_only()
        .columns([
            sk::Column::TenantId,
            sk::Column::SpaceId,
            sk::Column::Number,
            sk::Column::Path,
            sk::Column::DisplayName,
            sk::Column::DeletedAt,
            sk::Column::LatestVersion,
        ])
        .into_tuple()
        .one(c)
        .await?;
    let Some((tenant_id, space_id, number, path, display_name, deleted_at, latest)) = row else {
        return Ok(target.key.clone().map(|k| removed_fact("knowledge", k)));
    };
    if tenant_id != scope.tenant_id || !scope.spaces.contains_key(&space_id) {
        return Ok(target.key.clone().map(|key| InboxRecordFact {
            key,
            ..InboxRecordFact::default()
        }));
    }
    let key = format_key(KeyKind::Knowledge, number);
    if deleted_at.is_some() || is_tombstoned(c, Record, target.id).await? {
        return Ok(Some(removed_fact("knowledge", key)));
    }
    Ok(Some(InboxRecordFact {
        id: Some(target.id.to_string()),
        key,
        kind: Some("knowledge".into()),
        state: Some(
            if latest.is_some() {
                "in_force"
            } else {
                "proposed"
            }
            .into(),
        ),
        title: Some(display_name_or_derived(&path, display_name.as_deref())),
    }))
}

async fn is_tombstoned(c: &impl ConnectionTrait, kind: ScopeKind, id: Uuid) -> Result<bool, DbErr> {
    let scope = [Scope::builder().kind(kind).id(id).build()];
    let rows = covering_tombstones(c, &scope)
        .await
        .map_err(|e| DbErr::Custom(e.to_string()))?;
    Ok(!rows.is_empty())
}

fn removed_fact(kind: &str, key: String) -> InboxRecordFact {
    InboxRecordFact {
        key,
        kind: Some(kind.into()),
        state: Some("removed".into()),
        ..InboxRecordFact::default()
    }
}

/// Retains only `(tenant_id, person_id)` pairs whose tenant is not deleted and whose person is active in it.
pub async fn active_tenant_links_in(
    c: &impl ConnectionTrait,
    links: &[(Uuid, Uuid)],
) -> Result<HashSet<IdPair>, DbErr> {
    if links.is_empty() {
        return Ok(HashSet::new());
    }
    let tids: Vec<_> = links.iter().map(|&(t, _)| t).collect();
    let pids: Vec<_> = links.iter().map(|&(_, p)| p).collect();
    let tf = st::Column::DeletedAt.is_null();
    let live_tenants: HashSet<Uuid> = fetch!(c, st, &tids, Id, [Id], Uuid, tf)
        .into_iter()
        .collect();
    let pf = Condition::all()
        .add(sperson::Column::RemovedAt.is_null())
        .add(sperson::Column::Left.eq(false));
    let active_people: HashSet<IdPair> = fetch!(c, sperson, &pids, Id, [Id, TenantId], IdPair, pf)
        .into_iter()
        .collect();
    Ok(links
        .iter()
        .copied()
        .filter(|&(t, p)| live_tenants.contains(&t) && active_people.contains(&(p, t)))
        .collect())
}

/// Reads each tenant's active namespace slug, ignoring retained former slugs.
pub async fn namespace_slugs_in(
    c: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, String>, DbErr> {
    let f = sts::Column::RetainedAt.is_null();
    Ok(fetch!(c, sts, ids, TenantId, [TenantId, Slug], NameRow, f)
        .into_iter()
        .collect())
}

/// Reads current display names by ID for people, spaces and tenants.
pub async fn notification_names_in(
    c: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, String>, DbErr> {
    let mut names = BTreeMap::new();
    names.extend(fetch!(c, sperson, ids, Id, [Id, Name], NameRow));
    names.extend(fetch!(c, sp, ids, Id, [Id, Name], NameRow));
    names.extend(fetch!(c, st, ids, Id, [Id, Name], NameRow));
    Ok(names)
}

/// Rechecks each candidate's current Core access and returns resolved names for readable items.
pub async fn read_notifications_in(
    c: &impl ConnectionTrait,
    tid: Option<Uuid>,
    pid: Option<Uuid>,
    cands: &[NotificationReadCandidate],
) -> Result<HashMap<Uuid, NotificationReadDecision>, DbErr> {
    if cands.is_empty() {
        return Ok(HashMap::new());
    }
    let s = BatchState::load(c, tid, pid, cands).await?;
    Ok(cands
        .iter()
        .map(|x| (x.id, s.decide(tid, pid, x)))
        .collect())
}

const MEMBER_ACTIVE_STATE: &str = "active";
const READ_BATCH: usize = 500;
const TOMBSTONE_BATCH: usize = READ_BATCH / 2;

type IdPair = (Uuid, Uuid);
type IdTriple = (Uuid, Uuid, Uuid);
type KnowledgeRow = (Uuid, Uuid, Option<DateTime<FixedOffset>>);
type NameRow = (Uuid, String);
type OptTimeRow = (Uuid, Option<DateTime<FixedOffset>>);
type ScopedMap = HashMap<Uuid, IdPair>;
type Tombstones = HashSet<(ScopeKind, Uuid, ErasureCause)>;

struct BatchState {
    admitted: HashSet<Uuid>,
    events: HashMap<Uuid, EventIds>,
    files: ScopedMap,
    knowledge: HashMap<Uuid, Uuid>,
    live_spaces: HashSet<Uuid>,
    live_tenants: HashMap<Uuid, bool>,
    names: BTreeMap<Uuid, String>,
    reader_live: bool,
    removed_records: HashSet<Uuid>,
    requests: HashMap<Uuid, spr::Model>,
    tasks: ScopedMap,
    tombstones: Tombstones,
}

#[derive(Default)]
struct EventIds {
    all: BTreeSet<Uuid>,
    spaces: BTreeSet<Uuid>,
}

struct NameScope<'a> {
    admitted: &'a HashSet<Uuid>,
    events: &'a HashMap<Uuid, EventIds>,
    removed_records: &'a HashSet<Uuid>,
}

struct Objects {
    files: ScopedMap,
    knowledge: HashMap<Uuid, Uuid>,
    removed_records: HashSet<Uuid>,
    requests: HashMap<Uuid, spr::Model>,
    tasks: ScopedMap,
}

impl BatchState {
    async fn load(
        c: &impl ConnectionTrait,
        tid: Option<Uuid>,
        pid: Option<Uuid>,
        cands: &[NotificationReadCandidate],
    ) -> Result<Self, DbErr> {
        let events = load_event_ids(c, cands).await?;
        let mut objs = load_objects(c, cands).await?;
        let mut sids: BTreeSet<_> = cands.iter().filter_map(|x| x.space_id).collect();
        sids.extend(r_ids(cands, "space"));
        sids.extend(objs.requests.values().filter_map(|v| v.space_id));
        sids.extend(objs.tasks.values().map(|v| v.1));
        sids.extend(objs.knowledge.values().copied());
        sids.extend(objs.files.values().map(|v| v.1));
        let space_ids: Vec<_> = sids.into_iter().collect();
        let mut tids = r_ids(cands, "tenant");
        tids.extend(tid);
        let tenant_ids = unique_ids(&tids);
        let ts = load_tombstones(c, &tenant_ids, &space_ids, cands, &objs.requests).await?;
        objs.removed_records.extend(
            ts.iter()
                .filter(|(k, _, cause)| matches!(k, Record | File) && *cause != Deletion)
                .map(|(_, id, _)| *id),
        );
        let lt = fetch!(c, st, &tenant_ids, Id, [Id, DeletedAt], OptTimeRow);
        let live_t: HashMap<_, _> = lt.into_iter().map(|(id, d)| (id, d.is_none())).collect();
        let ok = tid.is_some_and(|t| live_t.get(&t) == Some(&true) && !erased(&ts, Tenant, t));
        let (reader_live, live_spaces, admitted) = match (ok, tid, pid) {
            (true, Some(tid), Some(pid)) => load_reader_access(c, tid, pid, &space_ids).await?,
            _ => (false, HashSet::new(), HashSet::new()),
        };
        let scope = NameScope {
            admitted: &admitted,
            events: &events,
            removed_records: &objs.removed_records,
        };
        let mut ni: Vec<_> = cands
            .iter()
            .flat_map(|x| scope.visible_ids(tid, pid, x, None))
            .collect();
        ni.extend(objs.requests.values().filter_map(|v| v.space_id));
        let names = notification_names_in(c, &unique_ids(&ni)).await?;
        Ok(Self {
            admitted,
            events,
            files: objs.files,
            knowledge: objs.knowledge,
            live_spaces,
            live_tenants: live_t,
            names,
            reader_live,
            removed_records: objs.removed_records,
            requests: objs.requests,
            tasks: objs.tasks,
            tombstones: ts,
        })
    }

    fn decide(
        &self,
        tid: Option<Uuid>,
        pid: Option<Uuid>,
        c: &NotificationReadCandidate,
    ) -> NotificationReadDecision {
        let ok = match (tid, pid, c.kind) {
            (None, _, RelayDecision { .. }) | (Some(_), None, _) => false,
            (None, _, _) => !c
                .refs
                .iter()
                .any(|(k, id)| ref_denied(&self.tombstones, ref_scope(k), *id)),
            (Some(_), Some(_), RelayDecision { record_id }) => {
                return self.decide_relay(tid, pid, c, record_id);
            }
            (Some(t), Some(_), _) => self.tenant_ok(t, c),
        };
        if !ok {
            return Denied;
        }
        self.ready(tid, pid, c, None)
    }

    fn decide_relay(
        &self,
        tid: Option<Uuid>,
        pid: Option<Uuid>,
        c: &NotificationReadCandidate,
        rid: Option<Uuid>,
    ) -> NotificationReadDecision {
        let (Some(tenant), Some(id)) = (tid, rid) else {
            return Denied;
        };
        let Some(r) = self.requests.get(&id).filter(|_| self.reader_live) else {
            return Denied;
        };
        let (Some(space_id), Some(agent_id)) = (r.space_id, r.requester_agent_id) else {
            return Denied;
        };
        if r.tenant_id != tenant
            || !self.space_ok(space_id)
            || has_deletion(&self.tombstones, Record, id)
        {
            return Denied;
        }
        let subj = r
            .resolution_decision
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Decision recorded")
            .to_owned();
        let lines: Vec<_> = [r.prompt.as_deref(), r.resolution_text.as_deref()]
            .into_iter()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .collect();
        let rd = RelayDecisionRead::builder()
            .agent_id(agent_id)
            .lines(lines)
            .space_id(space_id)
            .subject(subj)
            .build();
        self.ready(tid, pid, c, Some(rd))
    }

    fn tenant_ok(&self, tenant: Uuid, c: &NotificationReadCandidate) -> bool {
        if !self.reader_live {
            return false;
        }
        if matches!(
            c.type_key.as_str(),
            "tenancy.removed_from_org" | "tenancy.org_deleted"
        ) {
            return true;
        }
        if c.type_key == "spaces.removed" {
            let live_s =
                |id| self.live_spaces.contains(&id) && !erased(&self.tombstones, Space, id);
            let ref_s = |(k, id): &(String, Uuid)| {
                ref_scope(k) != Space || !erased(&self.tombstones, Space, *id)
            };
            return c.space_id.is_none_or(live_s) && c.refs.iter().all(ref_s);
        }
        c.space_id.is_none_or(|id| self.space_ok(id))
            && c.refs.iter().all(|(k, id)| self.ref_ok(tenant, k, *id))
    }

    fn space_ok(&self, id: Uuid) -> bool {
        self.live_spaces.contains(&id)
            && self.admitted.contains(&id)
            && !erased(&self.tombstones, Space, id)
    }

    fn ref_ok(&self, tid: Uuid, kind: &str, id: Uuid) -> bool {
        if ref_denied(&self.tombstones, ref_scope(kind), id) {
            return false;
        }
        let owned = |m: &ScopedMap| {
            m.get(&id)
                .is_some_and(|&(t, s)| t == tid && self.space_ok(s))
        };
        match kind {
            "space" => self.space_ok(id),
            "tenant" => id == tid && self.live_tenants.get(&id) == Some(&true),
            "task" => owned(&self.tasks),
            "knowledge" => self.knowledge.get(&id).is_some_and(|&s| self.space_ok(s)),
            "file" => !has_deletion(&self.tombstones, Record, id) && owned(&self.files),
            "request" => self
                .requests
                .get(&id)
                .is_some_and(|r| r.tenant_id == tid && r.space_id.is_none_or(|s| self.space_ok(s))),
            _ => true,
        }
    }

    fn ready(
        &self,
        tid: Option<Uuid>,
        pid: Option<Uuid>,
        c: &NotificationReadCandidate,
        relay: Option<RelayDecisionRead>,
    ) -> NotificationReadDecision {
        let scope = NameScope {
            admitted: &self.admitted,
            events: &self.events,
            removed_records: &self.removed_records,
        };
        let (mut names, mut unresolved_ids) = (BTreeMap::new(), BTreeSet::new());
        for id in scope.visible_ids(tid, pid, c, relay.as_ref()) {
            if let Some(n) = self.names.get(&id) {
                names.insert(id, n.clone());
            } else {
                unresolved_ids.insert(id);
            }
        }
        Ready {
            names,
            relay_decision: relay,
            unresolved_ids,
        }
    }
}

impl NameScope<'_> {
    fn visible_ids(
        &self,
        tid: Option<Uuid>,
        pid: Option<Uuid>,
        c: &NotificationReadCandidate,
        relay: Option<&RelayDecisionRead>,
    ) -> BTreeSet<Uuid> {
        if matches!(
            c.type_key.as_str(),
            "tenancy.removed_from_org" | "tenancy.org_deleted"
        ) {
            return [tid, pid]
                .into_iter()
                .flatten()
                .filter(|id| !self.removed_records.contains(id))
                .collect();
        }
        let mut ids = cand_names(tid, pid, c, self.events, relay);
        if c.type_key == "spaces.removed" {
            for space_id in removed_space_ids(c, self.events) {
                if !self.admitted.contains(&space_id) {
                    ids.remove(&space_id);
                }
            }
        }
        ids.retain(|id| !self.removed_records.contains(id));
        ids
    }
}

async fn load_objects(
    c: &impl ConnectionTrait,
    cands: &[NotificationReadCandidate],
) -> Result<Objects, DbErr> {
    let mut rids = r_ids(cands, "request");
    for x in cands {
        if let RelayDecision {
            record_id: Some(id),
        } = x.kind
        {
            rids.push(id);
        }
    }
    let mut reqs = HashMap::new();
    for ch in unique_ids(&rids).chunks(READ_BATCH) {
        let rf = spr::Column::Id.is_in(ch.iter().copied());
        let rows = spr::Entity::find().filter(rf).all(c).await?;
        reqs.extend(rows.into_iter().map(|r| (r.id, r)));
    }
    let tr = fetch!(
        c,
        stask,
        &r_ids(cands, "task"),
        Id,
        [Id, TenantId, SpaceId],
        IdTriple
    );
    let kr = fetch!(
        c,
        sk,
        &r_ids(cands, "knowledge"),
        Id,
        [Id, SpaceId, DeletedAt],
        KnowledgeRow
    );
    let mut knowledge = HashMap::with_capacity(kr.len());
    let mut removed_records = HashSet::new();
    for (id, space_id, deleted_at) in kr {
        knowledge.insert(id, space_id);
        if deleted_at.is_some() {
            removed_records.insert(id);
        }
    }
    let ff = saf::Column::RefusedAt.is_null();
    let fr = fetch!(
        c,
        saf,
        &r_ids(cands, "file"),
        Id,
        [Id, TenantId, SpaceId],
        IdTriple,
        ff
    );
    Ok(Objects {
        files: key_pair(fr),
        knowledge,
        removed_records,
        requests: reqs,
        tasks: key_pair(tr),
    })
}

async fn load_event_ids(
    c: &impl ConnectionTrait,
    cands: &[NotificationReadCandidate],
) -> Result<HashMap<Uuid, EventIds>, DbErr> {
    let raw: Vec<_> = cands.iter().filter_map(|x| x.event_id).collect();
    let mut map = HashMap::new();
    for ch in unique_ids(&raw).chunks(READ_BATCH) {
        let ef = event::Column::Id.is_in(ch.iter().copied());
        for row in event::Entity::find().filter(ef).all(c).await? {
            let mut all = BTreeSet::from_iter([row.tenant_id, row.space_id].into_iter().flatten());
            let mut spaces = BTreeSet::from_iter(row.space_id);
            if let Some(a) = row.actor.as_ref() {
                for k in ["person_id", "agent_id", "sign_in_id", "token_id"] {
                    all.extend(json_uuid(a, k));
                }
            }
            if let Some(space_id) = json_uuid(&row.refs, "space_id") {
                all.insert(space_id);
                spaces.insert(space_id);
            }
            for k in ["record", "outermost"] {
                all.extend(row.refs.get(k).and_then(|v| json_uuid(v, "id")));
            }
            let strs = row
                .metadata
                .as_object()
                .into_iter()
                .flat_map(|o| o.values());
            all.extend(strs.filter_map(|v| Uuid::parse_str(v.as_str()?).ok()));
            map.insert(row.id, EventIds { all, spaces });
        }
    }
    Ok(map)
}

async fn load_tombstones(
    c: &impl ConnectionTrait,
    tids: &[Uuid],
    sids: &[Uuid],
    cands: &[NotificationReadCandidate],
    reqs: &HashMap<Uuid, spr::Model>,
) -> Result<Tombstones, DbErr> {
    let mut sc: HashSet<_> = tids.iter().map(|&id| (Tenant, id)).collect();
    sc.extend(sids.iter().map(|&id| (Space, id)));
    sc.extend(reqs.keys().map(|&id| (Record, id)));
    for x in cands {
        if let RelayDecision {
            record_id: Some(id),
        } = x.kind
        {
            sc.insert((Record, id));
        }
        for (k, id) in &x.refs {
            sc.insert((ref_scope(k), *id));
            if k == "file" {
                sc.insert((Record, *id));
            }
        }
    }
    let mk = |(k, id)| Scope::builder().kind(k).id(id).build();
    let scopes: Vec<_> = sc.into_iter().map(mk).collect();
    let mut set = HashSet::new();
    for ch in scopes.chunks(TOMBSTONE_BATCH) {
        let rows = covering_tombstones(c, ch)
            .await
            .map_err(|e| DbErr::Custom(e.to_string()))?;
        set.extend(
            rows.into_iter()
                .map(|r| (r.scope.kind, r.scope.id, r.cause)),
        );
    }
    Ok(set)
}

async fn load_reader_access(
    c: &impl ConnectionTrait,
    tid: Uuid,
    pid: Uuid,
    sids: &[Uuid],
) -> Result<(bool, HashSet<Uuid>, HashSet<Uuid>), DbErr> {
    let pf = Condition::all()
        .add(sperson::Column::TenantId.eq(tid))
        .add(sperson::Column::Id.eq(pid))
        .add(sperson::Column::RemovedAt.is_null())
        .add(sperson::Column::Left.eq(false));
    if sperson::Entity::find().filter(pf).one(c).await?.is_none() {
        return Ok((false, HashSet::new(), HashSet::new()));
    }
    let sf = sp::Column::TenantId.eq(tid);
    let live = HashSet::from_iter(fetch!(c, sp, sids, Id, [Id], Uuid, sf));
    let mf = Condition::all()
        .add(member::Column::AccountId.eq(pid))
        .add(member::Column::AgentId.is_null())
        .add(member::Column::State.eq(MEMBER_ACTIVE_STATE))
        .add(member::Column::RemovedAt.is_null());
    let admitted = HashSet::from_iter(fetch!(c, member, sids, SpaceId, [SpaceId], Uuid, mf));
    Ok((true, live, admitted))
}

fn json_uuid(v: &Value, k: &str) -> Option<Uuid> {
    Uuid::parse_str(v.get(k)?.as_str()?).ok()
}

fn has_deletion(s: &Tombstones, k: ScopeKind, id: Uuid) -> bool {
    s.contains(&(k, id, Deletion))
}

fn deleted(s: &Tombstones, k: ScopeKind, id: Uuid) -> bool {
    has_deletion(s, k, id) || s.contains(&(k, id, Erasure))
}

fn erased(s: &Tombstones, k: ScopeKind, id: Uuid) -> bool {
    deleted(s, k, id) || s.contains(&(k, id, Removal))
}

fn ref_denied(s: &Tombstones, k: ScopeKind, id: Uuid) -> bool {
    match k {
        Record | File => has_deletion(s, k, id),
        _ => erased(s, k, id),
    }
}

fn removed_space_ids(c: &NotificationReadCandidate, events: &HashMap<Uuid, EventIds>) -> Vec<Uuid> {
    let mut ids: Vec<_> = c.space_id.into_iter().collect();
    ids.extend(
        c.refs
            .iter()
            .filter_map(|(k, id)| (k == "space").then_some(*id)),
    );
    if let Some(ev) = c.event_id.and_then(|id| events.get(&id)) {
        ids.extend(ev.spaces.iter().copied());
    }
    ids
}

fn cand_names(
    tid: Option<Uuid>,
    pid: Option<Uuid>,
    c: &NotificationReadCandidate,
    ev: &HashMap<Uuid, EventIds>,
    relay: Option<&RelayDecisionRead>,
) -> BTreeSet<Uuid> {
    let mut ids = BTreeSet::from_iter([tid, pid, c.space_id, c.agent_id].into_iter().flatten());
    ids.extend(c.refs.iter().map(|(_, id)| *id));
    if let Some(extra) = c.event_id.and_then(|id| ev.get(&id)) {
        ids.extend(extra.all.iter().copied());
    }
    if let Some(d) = relay {
        ids.extend([d.agent_id, d.space_id]);
    }
    ids
}

fn key_pair(rows: Vec<IdTriple>) -> ScopedMap {
    rows.into_iter().map(|(id, t, s)| (id, (t, s))).collect()
}

fn ref_scope(kind: &str) -> ScopeKind {
    match kind {
        "file" => File,
        "space" => Space,
        "tenant" => Tenant,
        _ => Record,
    }
}

fn r_ids(cs: &[NotificationReadCandidate], k: &str) -> Vec<Uuid> {
    cs.iter()
        .flat_map(|c| &c.refs)
        .filter_map(|(r, i)| (r == k).then_some(*i))
        .collect()
}

fn unique_ids<T: Eq + Hash + Copy + Ord>(ids: &[T]) -> Vec<T> {
    Vec::from_iter(BTreeSet::from_iter(ids.iter().copied()))
}
