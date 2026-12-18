use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use chrono::{DateTime, FixedOffset};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect,
};
use serde_json::Value;
use uuid::Uuid;

use crate::entity::{
    event, member, space as sp, space_agent_file as saf, space_knowledge as sk,
    space_person as sperson, space_person_request as spr, space_task as stask, space_tenant as st,
    space_tenant_slug as sts,
};

const MEMBER_ACTIVE_STATE: &str = "active";
const READ_BATCH: usize = 500;
const TOMBSTONE_BATCH: usize = READ_BATCH / 2;

/// One candidate notification to recheck against current Core records.
#[derive(Clone, Debug, Eq, PartialEq)]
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
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RelayDecisionRead {
    pub agent_id: Uuid,
    pub lines: Vec<String>,
    pub space_id: Uuid,
    pub subject: String,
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

use ErasureCause::{Deletion, Erasure, Removal};
use NotificationObjectKind::RelayDecision;
use NotificationReadDecision::{Denied, Ready};
use ScopeKind::{File, Record, Space, Tenant};

type IdPair = (Uuid, Uuid);
type IdTriple = (Uuid, Uuid, Uuid);
type NameRow = (Uuid, String);
type OptTimeRow = (Uuid, Option<DateTime<FixedOffset>>);
type ScopedMap = HashMap<Uuid, IdPair>;
type Tombstones = HashSet<(ScopeKind, Uuid, ErasureCause)>;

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

type LoadedObjects = (
    ScopedMap,
    HashMap<Uuid, Uuid>,
    HashMap<Uuid, spr::Model>,
    ScopedMap,
);

struct BatchState {
    admitted: HashSet<Uuid>,
    events: HashMap<Uuid, BTreeSet<Uuid>>,
    files: ScopedMap,
    knowledge: HashMap<Uuid, Uuid>,
    live_spaces: HashSet<Uuid>,
    live_tenants: HashMap<Uuid, bool>,
    names: BTreeMap<Uuid, String>,
    reader_live: bool,
    requests: HashMap<Uuid, spr::Model>,
    tasks: ScopedMap,
    tombstones: Tombstones,
}

impl BatchState {
    async fn load(
        c: &impl ConnectionTrait,
        tid: Option<Uuid>,
        pid: Option<Uuid>,
        cands: &[NotificationReadCandidate],
    ) -> Result<Self, DbErr> {
        let events = load_event_ids(c, cands).await?;
        let (f, k, r, t) = load_objects(c, cands).await?;
        let mut sids: BTreeSet<_> = cands.iter().filter_map(|x| x.space_id).collect();
        sids.extend(r_ids(cands, "space"));
        sids.extend(r.values().filter_map(|v| v.space_id));
        sids.extend(t.values().map(|v| v.1));
        sids.extend(k.values().copied());
        sids.extend(f.values().map(|v| v.1));
        let space_ids: Vec<_> = sids.into_iter().collect();
        let mut tids = r_ids(cands, "tenant");
        tids.extend(tid);
        let tenant_ids = unique_ids(&tids);
        let ts = load_tombstones(c, &tenant_ids, &space_ids, cands, &r).await?;
        let lt = fetch!(c, st, &tenant_ids, Id, [Id, DeletedAt], OptTimeRow);
        let live_t: HashMap<_, _> = lt.into_iter().map(|(id, d)| (id, d.is_none())).collect();
        let ok = tid.is_some_and(|t| live_t.get(&t) == Some(&true) && !erased(&ts, Tenant, t));
        let (reader_live, live_spaces, admitted) = match (ok, tid, pid) {
            (true, Some(tid), Some(pid)) => load_reader_access(c, tid, pid, &space_ids).await?,
            _ => (false, HashSet::new(), HashSet::new()),
        };
        let ev = &events;
        let mut ni: Vec<_> = cands
            .iter()
            .flat_map(|x| cand_names(tid, pid, x, ev, None))
            .collect();
        ni.extend(r.values().filter_map(|v| v.requester_agent_id));
        let names = notification_names_in(c, &unique_ids(&ni)).await?;
        Ok(Self {
            admitted,
            events,
            files: f,
            knowledge: k,
            live_spaces,
            live_tenants: live_t,
            names,
            reader_live,
            requests: r,
            tasks: t,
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
                .any(|(k, id)| deleted(&self.tombstones, ref_scope(k), *id)),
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
        if r.tenant_id != tenant || !self.space_ok(space_id) || erased(&self.tombstones, Record, id)
        {
            return Denied;
        }
        let subj = r
            .resolution_decision
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Decision recorded")
            .to_owned();
        let lines = [r.prompt.as_deref(), r.resolution_text.as_deref()]
            .into_iter()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .collect();
        let rd = RelayDecisionRead {
            agent_id,
            lines,
            space_id,
            subject: subj,
        };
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
        if erased(&self.tombstones, ref_scope(kind), id) {
            return false;
        }
        let owned = |m: &ScopedMap| {
            m.get(&id)
                .is_some_and(|&(t, s)| t == tid && self.space_ok(s))
        };
        match kind {
            "space" => self.space_ok(id),
            "tenant" => self.live_tenants.get(&id).copied().unwrap_or(false),
            "task" => owned(&self.tasks),
            "knowledge" => self.knowledge.get(&id).is_some_and(|&s| self.space_ok(s)),
            "file" => !erased(&self.tombstones, Record, id) && owned(&self.files),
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
        let (mut names, mut unresolved_ids) = (BTreeMap::new(), BTreeSet::new());
        for id in cand_names(tid, pid, c, &self.events, relay.as_ref()) {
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

async fn load_objects(
    c: &impl ConnectionTrait,
    cands: &[NotificationReadCandidate],
) -> Result<LoadedObjects, DbErr> {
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
    let kf = sk::Column::DeletedAt.is_null();
    let kr = fetch!(
        c,
        sk,
        &r_ids(cands, "knowledge"),
        Id,
        [Id, SpaceId],
        IdPair,
        kf
    );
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
    Ok((key_pair(fr), kr.into_iter().collect(), reqs, key_pair(tr)))
}

async fn load_event_ids(
    c: &impl ConnectionTrait,
    cands: &[NotificationReadCandidate],
) -> Result<HashMap<Uuid, BTreeSet<Uuid>>, DbErr> {
    let raw: Vec<_> = cands.iter().filter_map(|x| x.event_id).collect();
    let mut map = HashMap::new();
    for ch in unique_ids(&raw).chunks(READ_BATCH) {
        let ef = event::Column::Id.is_in(ch.iter().copied());
        for row in event::Entity::find().filter(ef).all(c).await? {
            let mut ids = BTreeSet::from_iter([row.tenant_id, row.space_id].into_iter().flatten());
            if let Some(a) = row.actor.as_ref() {
                for k in ["person_id", "agent_id", "sign_in_id", "token_id"] {
                    ids.extend(json_uuid(a, k));
                }
            }
            ids.extend(json_uuid(&row.refs, "space_id"));
            for k in ["record", "outermost"] {
                ids.extend(row.refs.get(k).and_then(|v| json_uuid(v, "id")));
            }
            let strs = row
                .metadata
                .as_object()
                .into_iter()
                .flat_map(|o| o.values());
            ids.extend(strs.filter_map(|v| Uuid::parse_str(v.as_str()?).ok()));
            map.insert(row.id, ids);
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

fn deleted(s: &Tombstones, k: ScopeKind, id: Uuid) -> bool {
    s.contains(&(k, id, Deletion)) || s.contains(&(k, id, Erasure))
}

fn erased(s: &Tombstones, k: ScopeKind, id: Uuid) -> bool {
    deleted(s, k, id) || s.contains(&(k, id, Removal))
}

fn cand_names(
    tid: Option<Uuid>,
    pid: Option<Uuid>,
    c: &NotificationReadCandidate,
    ev: &HashMap<Uuid, BTreeSet<Uuid>>,
    relay: Option<&RelayDecisionRead>,
) -> BTreeSet<Uuid> {
    let mut ids = BTreeSet::from_iter([tid, pid, c.space_id, c.agent_id].into_iter().flatten());
    ids.extend(c.refs.iter().map(|(_, id)| *id));
    if let Some(extra) = c.event_id.and_then(|id| ev.get(&id)) {
        ids.extend(extra.iter().copied());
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
