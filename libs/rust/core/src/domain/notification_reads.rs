use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use chrono::{DateTime, FixedOffset, Utc};
use lorebay_storage::{
    ErasureCause,
    ErasureCause::{Deletion, Erasure, Removal},
    Scope,
    ScopeKind::{self, File, Record, Space, Tenant},
    covering_tombstones,
};
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, JoinType,
    QueryFilter, QueryOrder, QuerySelect, RelationTrait,
};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use self::NotificationObjectKind::RelayDecision;
use self::NotificationReadDecision::{Denied, Ready};
use super::InboxRecords;
use super::agent_file_stores::file_scopes;
use super::agent_files::file_display_name;
use super::catch_up::load_person_mutes;
use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::knowledge::display_name_or_derived;
use super::proposal_notices::{ProposalSource, ProposalWords, load_proposal_words};
use super::short_links::{LinkKind, request_short_link, short_link};
use super::space_access::{SpaceAccessError, check_caller_namespace};
use super::stored::require_stored_id;
use crate::entity::{
    event, member, space as sp, space_agent_file as saf, space_goal as sgoal,
    space_knowledge as sk, space_knowledge_version as skv, space_person as sperson,
    space_person_request as spr, space_slug as spslug, space_task as stask, space_tenant as st,
    space_tenant_slug as sts,
};
use crate::events::tombstone_read_error;
use crate::{CallTarget, Caller, LibraryState, NamespaceIdentity, TenantError};

/// Current display fact for one record referenced by an Inbox update.
#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxRecordFact {
    #[builder(default = None)]
    pub id: Option<String>,
    pub key: String,
    #[builder(default = None)]
    pub kind: Option<String>,
    #[builder(default = None)]
    pub read_command: Option<String>,
    #[builder(default = None)]
    pub state: Option<String>,
    #[builder(default = None)]
    pub title: Option<String>,
    /// The record's short link; `None` when removed, erased, or links aren't released.
    #[builder(default = None)]
    pub short_link: Option<String>,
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
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxScope {
    pub person_id: Uuid,
    #[builder(default = HashMap::new())]
    pub retained_slugs: HashMap<String, Uuid>,
    pub spaces: HashMap<Uuid, InboxSpace>,
    pub namespace: NamespaceIdentity,
    pub tenant_id: Uuid,
}

/// One space openable by the reader in the Inbox's namespace.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxSpace {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    pub slug: String,
}

/// Which read rules apply to a candidate notification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotificationObjectKind {
    DigestUpdate,
    Notice,
    /// Always denied here; read relay candidates by event through `read_decisions_in`.
    RelayDecision {
        record_id: Option<Uuid>,
    },
}

/// Core's access decision and current display facts for one candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NotificationReadDecision {
    Denied,
    Ready {
        names: BTreeMap<Uuid, String>,
        /// Absent when the current proposal has no visible path or reason.
        proposal: Option<ProposalFacts>,
        /// Current goal title and link token when the candidate's record ref is a goal.
        goal: Option<(String, String)>,
        unresolved_ids: BTreeSet<Uuid>,
    },
}

/// What a proposal's notice links or quotes, read for the current update and never stored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProposalFacts {
    Approved { path: String },
    Declined { why: String },
    TakenBack,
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

impl InboxScope {
    /// Matches a space reference by ID, current slug, or retained slug inside openable spaces.
    pub fn resolve_space(&self, reference: &str) -> Option<Uuid> {
        let name = match Reference::parse(reference) {
            Reference::Id(id) => return self.spaces.contains_key(&id).then_some(id),
            Reference::Name(name) if is_id_shaped(name) => return None,
            Reference::Name(name) => name,
        };
        if let Some(space) = self.spaces.values().find(|space| space.slug == name) {
            return Some(space.id);
        }
        self.retained_slugs
            .get(name)
            .copied()
            .filter(|id| self.spaces.contains_key(id))
    }

    /// Returns the IDs of every space openable by the reader in this namespace.
    pub fn visible_space_ids(&self) -> HashSet<Uuid> {
        self.spaces.keys().copied().collect()
    }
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
    ($c:expr, $e:ident, $ids:expr) => {{
        let mut out = Vec::new();
        for ch in unique_ids($ids).chunks(READ_BATCH) {
            out.extend($e::Entity::find().filter($e::Column::Id.is_in(ch.iter().copied())).all($c).await?);
        }
        out
    }};

}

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
            inbox_scope_in(handle.transaction(), caller, namespace).await
        })
        .await
}

/// Verifies namespace access inside an open transaction and returns the caller's person ID,
/// namespace info, and readable spaces. A foreign namespace answers `TenantError::NotFound`.
pub async fn inbox_scope_in(
    tx: &DatabaseTransaction,
    caller: &Caller,
    namespace: &str,
) -> Result<InboxScope, SpaceAccessError> {
    caller.person()?;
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
    let (mut spaces, mut retained_slugs) = readable_inbox_spaces(tx, tenant_id, person_id).await?;
    if let Some(id) = caller.token_space() {
        spaces.retain(|space, _| *space == id);
        retained_slugs.retain(|_, space| *space == id);
    }
    Ok(InboxScope {
        person_id,
        retained_slugs,
        spaces,
        namespace: NamespaceIdentity::new(caller.tenant_kind, tenant),
        tenant_id,
    })
}

/// Reads current record facts without an authorized task title batch.
pub async fn read_inbox_record(
    connection: &impl ConnectionTrait,
    settings: &crate::LibrarySettings,
    scope: &InboxScope,
    target: &InboxRecordRef,
) -> Result<Option<InboxRecordFact>, DbErr> {
    read_authorized_inbox_record(
        connection,
        settings,
        scope,
        target,
        &InboxRecords::default(),
    )
    .await
}

/// Reads Inbox detail using titles from the same reader's authorized record batch.
pub async fn read_authorized_inbox_record(
    connection: &impl ConnectionTrait,
    settings: &crate::LibrarySettings,
    scope: &InboxScope,
    target: &InboxRecordRef,
    records: &InboxRecords,
) -> Result<Option<InboxRecordFact>, DbErr> {
    match target.kind.as_str() {
        "goal" => read_inbox_goal(connection, settings, scope, target).await,
        "file" => read_inbox_file(connection, settings, scope, target).await,
        "knowledge" => read_inbox_knowledge(connection, settings, scope, target).await,
        "request" => read_inbox_request(connection, settings, scope, target).await,
        "task" => {
            let title = records
                .tasks
                .get(&target.id)
                .map(|task| task.title.as_str());
            read_inbox_task(connection, settings, scope, target, title).await
        }
        _ => Ok(target.key.clone().map(key_only_fact)),
    }
}

/// Reads first-record links in batches under the same access and removal rules as Inbox detail.
pub async fn read_inbox_record_links(
    c: &impl ConnectionTrait,
    settings: &crate::LibrarySettings,
    scope: &InboxScope,
    refs: &[InboxRecordRef],
    records: &InboxRecords,
) -> Result<HashMap<Uuid, String>, DbErr> {
    let candidates = inbox_link_candidates(c, scope, refs, records).await?;
    let scopes: Vec<_> = candidates
        .iter()
        .flat_map(|(_, _, _, scopes)| scopes)
        .copied()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mut removed = HashSet::new();
    for chunk in scopes.chunks(TOMBSTONE_BATCH) {
        removed.extend(
            covering_tombstones(c, chunk)
                .await
                .map_err(tombstone_read_error)?
                .into_iter()
                .map(|t| t.scope),
        );
    }
    Ok(candidates
        .into_iter()
        .filter(|(_, _, _, scopes)| scopes.iter().all(|scope| !removed.contains(scope)))
        .filter_map(|(id, kind, token, _)| {
            let link = if kind == LinkKind::Request {
                request_short_link(settings, &token)
            } else {
                short_link(settings, kind, &token)
            };
            link.map(|link| (id, link))
        })
        .collect())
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

/// Reads each space's `namespace/space` web path from the IDs of both.
pub async fn space_paths_in(
    c: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, String>, DbErr> {
    let f = spslug::Column::RetainedAt.is_null();
    let spaces = fetch!(
        c,
        spslug,
        ids,
        SpaceId,
        [SpaceId, TenantId],
        (Uuid, Uuid),
        f
    );
    Ok(spaces
        .into_iter()
        .map(|(space, tenant)| (space, format!("{tenant}/{space}")))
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
    names.extend(fetch!(c, sgoal, ids, Id, [Id, Title], NameRow));
    for chunk in ids.chunks(READ_BATCH) {
        let rows: Vec<FileNameRow> = saf::Entity::find()
            .select_only()
            .columns([
                saf::Column::Id,
                saf::Column::FileName,
                saf::Column::LinkTitle,
                saf::Column::LinkAddress,
            ])
            .filter(saf::Column::Id.is_in(chunk.iter().copied()))
            .into_tuple()
            .all(c)
            .await?;
        for (id, file_name, link_title, link_address) in rows {
            if let Some(name) = file_name.or(link_title).or(link_address) {
                names.insert(id, name);
            }
        }
    }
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
pub(super) const READ_BATCH: usize = 500;
pub(super) const TOMBSTONE_BATCH: usize = READ_BATCH / 2;

type FileNameRow = (Uuid, Option<String>, Option<String>, Option<String>);
type GoalObjectRow = (Uuid, Uuid, Uuid, String, String);
type IdPair = (Uuid, Uuid);
type IdTriple = (Uuid, Uuid, Uuid);
type KnowledgeRow = (Uuid, Uuid, Option<DateTime<FixedOffset>>);
type NameRow = (Uuid, String);
type OptTimeRow = (Uuid, Option<DateTime<FixedOffset>>);
type ScopedMap = HashMap<Uuid, IdPair>;
type TaskObjectRow = (Uuid, Uuid, Uuid, Option<Uuid>);
type Tombstones = HashSet<(ScopeKind, Uuid, ErasureCause)>;

struct BatchState {
    active_owner_spaces: HashSet<Uuid>,
    admitted: HashSet<Uuid>,
    events: HashMap<Uuid, EventIds>,
    files: ScopedMap,
    goal_facts: HashMap<Uuid, (String, String)>,
    goals: ScopedMap,
    knowledge: HashMap<Uuid, Uuid>,
    live_spaces: HashSet<Uuid>,
    live_tenants: HashMap<Uuid, bool>,
    muted_agents: HashSet<Uuid>,
    muted_goals: HashSet<Uuid>,
    names: BTreeMap<Uuid, String>,
    proposal_words: HashMap<Uuid, ProposalWords>,
    reader_live: bool,
    removed_records: HashSet<Uuid>,
    requests: HashMap<Uuid, spr::Model>,
    task_goals: HashMap<Uuid, Option<Uuid>>,
    tasks: ScopedMap,
    tombstones: Tombstones,
}

#[derive(Default)]
struct EventIds {
    all: BTreeSet<Uuid>,
    org_removed_transfer: bool,
    proposal: Option<ProposalSource>,
    spaces: BTreeSet<Uuid>,
}

struct NameScope<'a> {
    active_owner_spaces: &'a HashSet<Uuid>,
    admitted: &'a HashSet<Uuid>,
    events: &'a HashMap<Uuid, EventIds>,
    removed_records: &'a HashSet<Uuid>,
}

struct Objects {
    files: ScopedMap,
    goal_facts: HashMap<Uuid, (String, String)>,
    goals: ScopedMap,
    knowledge: HashMap<Uuid, Uuid>,
    removed_records: HashSet<Uuid>,
    requests: HashMap<Uuid, spr::Model>,
    task_goals: HashMap<Uuid, Option<Uuid>>,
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
        let space_ids = collect_space_ids(cands, &objs);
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
        let (reader_live, live_spaces, admitted, active_owner_spaces) = match (ok, tid, pid) {
            (true, Some(tid), Some(pid)) => load_reader_access(c, tid, pid, &space_ids).await?,
            _ => (false, HashSet::new(), HashSet::new(), HashSet::new()),
        };
        let (muted_agents, muted_goals) =
            load_digest_mutes(c, reader_live, tid, pid, cands).await?;
        let scope = NameScope {
            active_owner_spaces: &active_owner_spaces,
            admitted: &admitted,
            events: &events,
            removed_records: &objs.removed_records,
        };
        let names = Self::load_names(c, (tid, pid), cands, &scope, &objs.requests).await?;
        let sources: Vec<_> = events
            .iter()
            .filter_map(|(id, ev)| Some((*id, ev.proposal?)))
            .collect();
        let proposal_words = load_proposal_words(c, &sources).await?;
        Ok(Self {
            active_owner_spaces,
            admitted,
            events,
            files: objs.files,
            goal_facts: objs.goal_facts,
            goals: objs.goals,
            knowledge: objs.knowledge,
            live_spaces,
            live_tenants: live_t,
            muted_agents,
            muted_goals,
            names,
            proposal_words,
            reader_live,
            removed_records: objs.removed_records,
            requests: objs.requests,
            task_goals: objs.task_goals,
            tasks: objs.tasks,
            tombstones: ts,
        })
    }

    async fn load_names(
        c: &impl ConnectionTrait,
        (tid, pid): (Option<Uuid>, Option<Uuid>),
        cands: &[NotificationReadCandidate],
        scope: &NameScope<'_>,
        requests: &HashMap<Uuid, spr::Model>,
    ) -> Result<BTreeMap<Uuid, String>, DbErr> {
        let mut ni: Vec<_> = cands
            .iter()
            .flat_map(|x| scope.visible_ids(tid, pid, x))
            .collect();
        ni.extend(requests.values().filter_map(|v| v.space_id));
        notification_names_in(c, &unique_ids(&ni)).await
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
            (Some(_), Some(_), RelayDecision { .. }) => {
                return Denied;
            }
            (Some(t), Some(_), _) => self.tenant_ok(t, c),
        };
        if !ok {
            return Denied;
        }
        if matches!(c.kind, NotificationObjectKind::DigestUpdate) && self.digest_muted(c) {
            return Denied;
        }
        self.ready(tid, pid, c)
    }

    fn digest_muted(&self, c: &NotificationReadCandidate) -> bool {
        if self.muted_agents.is_empty() && self.muted_goals.is_empty() {
            return false;
        }
        c.agent_id.is_some_and(|id| self.muted_agents.contains(&id))
            || c.refs.iter().any(|(kind, id)| match kind.as_str() {
                "goal" => self.muted_goals.contains(id),
                "task" => self
                    .task_goals
                    .get(id)
                    .and_then(|goal| *goal)
                    .is_some_and(|goal| self.muted_goals.contains(&goal)),
                "request" => self
                    .requests
                    .get(id)
                    .and_then(|req| {
                        req.goal_id.or_else(|| {
                            [req.from_task_id, req.open_task_id]
                                .into_iter()
                                .flatten()
                                .find_map(|tid| self.task_goals.get(&tid).copied().flatten())
                        })
                    })
                    .is_some_and(|goal| self.muted_goals.contains(&goal)),
                _ => false,
            })
    }

    fn tenant_ok(&self, tenant: Uuid, c: &NotificationReadCandidate) -> bool {
        if !self.reader_live {
            return false;
        }
        if matches!(
            c.type_key.as_str(),
            "tenancy.removed_from_org" | "tenancy.org_deleted" | "tokens.stopped"
        ) {
            return true;
        }
        if matches!(
            c.type_key.as_str(),
            "spaces.removed" | "requests.answer_not_sent"
        ) && !self.is_removed_transfer(c)
        {
            let live_s =
                |id| self.live_spaces.contains(&id) && !erased(&self.tombstones, Space, id);
            let ref_s = |(k, id): &(String, Uuid)| {
                ref_scope(k) != Space || !erased(&self.tombstones, Space, *id)
            };
            return c.space_id.is_none_or(live_s) && c.refs.iter().all(ref_s);
        }
        if c.type_key == "spaces.former_owner_returned" {
            return c
                .space_id
                .is_some_and(|id| self.active_owner_spaces.contains(&id) && self.space_ok(id))
                && c.refs.iter().all(|(k, id)| self.ref_ok(tenant, k, *id));
        }
        c.space_id.is_none_or(|id| self.space_ok(id))
            && c.refs.iter().all(|(k, id)| self.ref_ok(tenant, k, *id))
    }

    fn is_removed_transfer(&self, c: &NotificationReadCandidate) -> bool {
        c.type_key == "spaces.removed"
            && c.event_id
                .and_then(|id| self.events.get(&id))
                .is_some_and(|ev| ev.org_removed_transfer)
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
            "goal" => owned(&self.goals),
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
    ) -> NotificationReadDecision {
        let scope = NameScope {
            active_owner_spaces: &self.active_owner_spaces,
            admitted: &self.admitted,
            events: &self.events,
            removed_records: &self.removed_records,
        };
        let (mut names, mut unresolved_ids) = (BTreeMap::new(), BTreeSet::new());
        for id in scope.visible_ids(tid, pid, c) {
            if let Some(n) = self.names.get(&id) {
                names.insert(id, n.clone());
            } else {
                unresolved_ids.insert(id);
            }
        }
        let proposal = c
            .event_id
            .and_then(|id| self.proposal_words.get(&id))
            .and_then(|words| {
                names.insert(words.title.0, words.title.1.clone());
                unresolved_ids.remove(&words.title.0);
                words.facts.clone()
            });
        let goal = c
            .refs
            .first()
            .filter(|(kind, _)| kind == "goal")
            .and_then(|(_, id)| self.goal_facts.get(id).cloned());
        Ready {
            names,
            proposal,
            goal,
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
        let mut ids = cand_names(tid, pid, c, self.events);
        if matches!(
            c.type_key.as_str(),
            "spaces.removed" | "requests.answer_not_sent"
        ) {
            for space_id in removed_space_ids(c, self.events) {
                if !self.admitted.contains(&space_id) {
                    ids.remove(&space_id);
                }
            }
        }
        if c.type_key == "spaces.former_owner_returned"
            && c.space_id
                .is_none_or(|space_id| !self.active_owner_spaces.contains(&space_id))
        {
            if let Some(space_id) = c.space_id {
                ids.remove(&space_id);
            }
            for (kind, id) in &c.refs {
                if kind == "space" {
                    ids.remove(id);
                }
            }
        }
        ids.retain(|id| !self.removed_records.contains(id));
        ids
    }
}

async fn readable_inbox_spaces(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    person_id: Uuid,
) -> Result<(HashMap<Uuid, InboxSpace>, HashMap<String, Uuid>), DbErr> {
    let spaces = current_inbox_spaces(c, tenant_id, person_id).await?;
    let retained_slugs = retained_space_slugs(c, tenant_id, &spaces).await?;
    Ok((spaces, retained_slugs))
}

async fn current_inbox_spaces(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    person_id: Uuid,
) -> Result<HashMap<Uuid, InboxSpace>, DbErr> {
    let mut spaces = inbox_spaces(c, tenant_id, person_id, None).await?;
    let scopes: Vec<_> = spaces
        .keys()
        .map(|&id| Scope::builder().kind(Space).id(id).build())
        .collect();
    for chunk in scopes.chunks(TOMBSTONE_BATCH) {
        let erased = covering_tombstones(c, chunk)
            .await
            .map_err(tombstone_read_error)?;
        for tombstone in erased {
            spaces.remove(&tombstone.scope.id);
        }
    }
    Ok(spaces)
}

pub(super) async fn inbox_spaces(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    person_id: Uuid,
    candidates: Option<&[Uuid]>,
) -> Result<HashMap<Uuid, InboxSpace>, DbErr> {
    let mut query = member::Entity::find()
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
        .filter(spslug::Column::RetainedAt.is_null());
    if let Some(ids) = candidates {
        query = query.filter(sp::Column::Id.is_in(ids.iter().copied()));
    }
    Ok(query
        .into_tuple::<(Uuid, String, String)>()
        .all(c)
        .await?
        .into_iter()
        .map(|(id, name, slug)| (id, InboxSpace { id, name, slug }))
        .collect())
}

async fn retained_space_slugs(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    spaces: &HashMap<Uuid, InboxSpace>,
) -> Result<HashMap<String, Uuid>, DbErr> {
    if spaces.is_empty() {
        return Ok(HashMap::new());
    }
    let space_ids: Vec<_> = spaces.keys().copied().collect();
    let mut slugs = HashMap::new();
    for chunk in space_ids.chunks(READ_BATCH) {
        let rows: Vec<(String, Uuid)> = spslug::Entity::find()
            .select_only()
            .columns([spslug::Column::Slug, spslug::Column::SpaceId])
            .filter(spslug::Column::TenantId.eq(tenant_id))
            .filter(spslug::Column::SpaceId.is_in(chunk.iter().copied()))
            .filter(spslug::Column::RetainedAt.is_not_null())
            .into_tuple()
            .all(c)
            .await?;
        slugs.extend(rows);
    }
    Ok(slugs)
}

type InboxLinkCandidate = (Uuid, LinkKind, String, Vec<Scope>);
type ScopedLinkRow = (Uuid, Uuid, Uuid, String);

fn inbox_link_ids(refs: &[InboxRecordRef], kind: &str) -> Vec<Uuid> {
    refs.iter()
        .filter(|r| r.kind == kind)
        .map(|r| r.id)
        .collect()
}

async fn inbox_link_candidates(
    c: &impl ConnectionTrait,
    scope: &InboxScope,
    refs: &[InboxRecordRef],
    records: &InboxRecords,
) -> Result<Vec<InboxLinkCandidate>, DbErr> {
    let mut candidates = scoped_inbox_links(c, scope, refs).await?;
    let tasks = inbox_link_ids(refs, "task");
    for (id, token) in fetch!(c, stask, &tasks, Id, [Id, LinkToken], NameRow) {
        if records.tasks.contains_key(&id) {
            candidates.push((id, LinkKind::Task, token, Vec::new()));
        }
    }
    let requests: Vec<_> = refs
        .iter()
        .filter(|r| r.kind == "request" && r.key.is_some())
        .map(|r| r.id)
        .collect();
    for (id, tenant, space, token) in fetch!(
        c,
        spr,
        &requests,
        Id,
        [Id, TenantId, SpaceId, LinkToken],
        (Uuid, Uuid, Option<Uuid>, String)
    ) {
        if space.is_some_and(|space| visible_space(scope, tenant, space).is_some()) {
            candidates.push((id, LinkKind::Request, token, Vec::new()));
        }
    }
    let files = inbox_link_ids(refs, "file");
    for file in fetch!(c, saf, &files) {
        if visible_space(scope, file.tenant_id, file.space_id).is_some() {
            candidates.push((
                file.id,
                LinkKind::File,
                file.link_token.clone(),
                file_scopes(file.tenant_id, &file),
            ));
        }
    }
    Ok(candidates)
}

async fn scoped_inbox_links(
    c: &impl ConnectionTrait,
    scope: &InboxScope,
    refs: &[InboxRecordRef],
) -> Result<Vec<InboxLinkCandidate>, DbErr> {
    let goals = inbox_link_ids(refs, "goal");
    let knowledge = inbox_link_ids(refs, "knowledge");
    let goals = fetch!(
        c,
        sgoal,
        &goals,
        Id,
        [Id, TenantId, SpaceId, LinkToken],
        ScopedLinkRow
    );
    let knowledge = fetch!(
        c,
        sk,
        &knowledge,
        Id,
        [Id, TenantId, SpaceId, LinkToken],
        ScopedLinkRow,
        sk::Column::DeletedAt.is_null()
    );
    Ok(goals
        .into_iter()
        .map(|row| (LinkKind::Goal, row))
        .chain(knowledge.into_iter().map(|row| (LinkKind::Knowledge, row)))
        .filter(|(_, (_, tenant, space, _))| visible_space(scope, *tenant, *space).is_some())
        .map(|(kind, (id, _, _, token))| {
            (
                id,
                kind,
                token,
                vec![Scope::builder().kind(Record).id(id).build()],
            )
        })
        .collect())
}

async fn read_inbox_goal(
    c: &impl ConnectionTrait,
    settings: &crate::LibrarySettings,
    scope: &InboxScope,
    target: &InboxRecordRef,
) -> Result<Option<InboxRecordFact>, DbErr> {
    let row: Option<(Uuid, Uuid, i64, String, String, String)> =
        sgoal::Entity::find_by_id(target.id)
            .select_only()
            .columns([
                sgoal::Column::TenantId,
                sgoal::Column::SpaceId,
                sgoal::Column::Number,
                sgoal::Column::Title,
                sgoal::Column::State,
                sgoal::Column::LinkToken,
            ])
            .into_tuple()
            .one(c)
            .await?;
    let Some((tenant_id, space_id, number, title, state, token)) = row else {
        return missing_record_fact(c, "goal", target).await;
    };
    let Some(space) = visible_space(scope, tenant_id, space_id) else {
        return Ok(target.key.clone().map(key_only_fact));
    };
    let key = format_key(KeyKind::Goal, number);
    if let Some(cause) = record_tombstone_cause(c, target.id).await? {
        return Ok(Some(if cause == Erasure {
            erased_fact("goal", key)
        } else {
            removed_fact("goal", key, "Removed".into())
        }));
    }
    Ok(Some(InboxRecordFact {
        short_link: super::short_links::short_link(
            settings,
            super::short_links::LinkKind::Goal,
            &token,
        ),
        id: Some(target.id.to_string()),
        kind: Some("goal".into()),
        read_command: Some(read_command(
            "goal",
            &key,
            &scope.namespace.slug,
            &space.slug,
        )),
        state: Some(inbox_goal_state(&state)),
        title: Some(title),
        key,
    }))
}

async fn read_inbox_request(
    c: &impl ConnectionTrait,
    settings: &crate::LibrarySettings,
    scope: &InboxScope,
    target: &InboxRecordRef,
) -> Result<Option<InboxRecordFact>, DbErr> {
    let Some(mut fact) = target.key.clone().map(key_only_fact) else {
        return Ok(None);
    };
    let row: Option<(Uuid, Option<Uuid>, String)> = spr::Entity::find_by_id(target.id)
        .select_only()
        .columns([
            spr::Column::TenantId,
            spr::Column::SpaceId,
            spr::Column::LinkToken,
        ])
        .into_tuple()
        .one(c)
        .await?;
    if let Some((tenant_id, Some(space_id), token)) = row
        && visible_space(scope, tenant_id, space_id).is_some()
    {
        fact.short_link = super::short_links::request_short_link(settings, &token);
    }
    Ok(Some(fact))
}

async fn read_inbox_task(
    c: &impl ConnectionTrait,
    settings: &crate::LibrarySettings,
    scope: &InboxScope,
    target: &InboxRecordRef,
    title: Option<&str>,
) -> Result<Option<InboxRecordFact>, DbErr> {
    let row: Option<(Uuid, Uuid, Uuid, i64, String, String)> = stask::Entity::find_by_id(target.id)
        .select_only()
        .columns([
            stask::Column::TenantId,
            stask::Column::SpaceId,
            stask::Column::RandomId,
            stask::Column::Number,
            stask::Column::State,
            stask::Column::LinkToken,
        ])
        .into_tuple()
        .one(c)
        .await?;
    let Some((tenant_id, space_id, random_id, number, state, token)) = row else {
        return missing_record_fact(c, "task", target).await;
    };
    let Some(space) = visible_space(scope, tenant_id, space_id) else {
        return Ok(target.key.clone().map(key_only_fact));
    };
    let key = format_key(KeyKind::Task, number);
    if let Some(cause) = record_tombstone_cause(c, target.id).await? {
        return Ok(Some(if cause == Erasure {
            erased_fact("task", key)
        } else {
            removed_fact("task", key, "Removed".into())
        }));
    }
    let Some(title) = title else {
        return Ok(Some(key_only_fact(key)));
    };
    Ok(Some(InboxRecordFact {
        short_link: super::short_links::short_link(
            settings,
            super::short_links::LinkKind::Task,
            &token,
        ),
        id: Some(encode_task_id(random_id)),
        kind: Some("task".into()),
        read_command: Some(read_command(
            "task",
            &key,
            &scope.namespace.slug,
            &space.slug,
        )),
        state: Some(inbox_task_state(&state)),
        title: Some(title.into()),
        key,
    }))
}

async fn read_inbox_file(
    c: &impl ConnectionTrait,
    settings: &crate::LibrarySettings,
    scope: &InboxScope,
    target: &InboxRecordRef,
) -> Result<Option<InboxRecordFact>, DbErr> {
    let row = saf::Entity::find_by_id(target.id).one(c).await?;
    let Some(file) = row else {
        return missing_file_fact(c, target).await;
    };
    let Some(space) = visible_space(scope, file.tenant_id, file.space_id) else {
        return Ok(target.key.clone().map(key_only_fact));
    };
    let key = format_key(KeyKind::File, file.number);
    let scopes = file_scopes(file.tenant_id, &file);
    let tombstones = covering_tombstones(c, &scopes)
        .await
        .map_err(tombstone_read_error)?;
    if !tombstones.is_empty() {
        return Ok(Some(if tombstones.iter().any(|row| row.cause == Erasure) {
            erased_fact("file", key)
        } else {
            removed_fact("file", key, "Removed".into())
        }));
    }
    Ok(Some(InboxRecordFact {
        short_link: short_link(settings, LinkKind::File, &file.link_token),
        id: Some(file.id.to_string()),
        kind: Some("file".into()),
        read_command: Some(read_command(
            "file",
            &key,
            &scope.namespace.slug,
            &space.slug,
        )),
        state: file.link_address.as_ref().map(|_| "Link".into()),
        title: Some(file_display_name(&file)),
        key,
    }))
}

async fn missing_file_fact(
    c: &impl ConnectionTrait,
    target: &InboxRecordRef,
) -> Result<Option<InboxRecordFact>, DbErr> {
    let Some(key) = target.key.clone() else {
        return Ok(None);
    };
    let scope = [Scope::builder().kind(File).id(target.id).build()];
    let tombstones = covering_tombstones(c, &scope)
        .await
        .map_err(tombstone_read_error)?;
    if tombstones.iter().any(|row| row.cause == Erasure) {
        return Ok(Some(erased_fact("file", key)));
    }
    Ok(Some(removed_fact("file", key, "Removed".into())))
}

async fn read_inbox_knowledge(
    c: &impl ConnectionTrait,
    settings: &crate::LibrarySettings,
    scope: &InboxScope,
    target: &InboxRecordRef,
) -> Result<Option<InboxRecordFact>, DbErr> {
    let Some((
        tenant_id,
        space_id,
        number,
        path,
        display_name,
        derived_display_name,
        deleted_at,
        latest,
        token,
    )) = load_inbox_knowledge_row(c, target.id).await?
    else {
        return missing_record_fact(c, "knowledge", target).await;
    };
    let Some(space) = visible_space(scope, tenant_id, space_id) else {
        return Ok(target.key.clone().map(key_only_fact));
    };
    let key = format_key(KeyKind::Knowledge, number);
    let cause = record_tombstone_cause(c, target.id).await?;
    if cause == Some(Erasure) {
        return Ok(Some(erased_fact("knowledge", key)));
    }
    if deleted_at.is_some() || cause.is_some() {
        let title = removed_knowledge_title(c, tenant_id, target.id, deleted_at).await?;
        return Ok(Some(removed_fact("knowledge", key, title)));
    }
    Ok(Some(live_knowledge_fact(
        settings,
        scope,
        &space.slug,
        (
            target.id,
            key,
            path,
            display_name,
            derived_display_name,
            latest,
            token,
        ),
    )))
}

type InboxKnowledgeRow = (
    Uuid,
    Uuid,
    i64,
    String,
    Option<String>,
    Option<String>,
    Option<DateTime<FixedOffset>>,
    Option<i64>,
    String,
);

async fn load_inbox_knowledge_row(
    c: &impl ConnectionTrait,
    id: Uuid,
) -> Result<Option<InboxKnowledgeRow>, DbErr> {
    sk::Entity::find_by_id(id)
        .select_only()
        .columns([
            sk::Column::TenantId,
            sk::Column::SpaceId,
            sk::Column::Number,
            sk::Column::Path,
            sk::Column::DisplayName,
            sk::Column::DerivedDisplayName,
            sk::Column::DeletedAt,
            sk::Column::LatestVersion,
            sk::Column::LinkToken,
        ])
        .into_tuple()
        .one(c)
        .await
}

fn live_knowledge_fact(
    settings: &crate::LibrarySettings,
    scope: &InboxScope,
    space_slug: &str,
    (id, key, path, display_name, derived_display_name, latest, token): (
        Uuid,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<i64>,
        String,
    ),
) -> InboxRecordFact {
    InboxRecordFact {
        short_link: super::short_links::short_link(
            settings,
            super::short_links::LinkKind::Knowledge,
            &token,
        ),
        id: Some(id.to_string()),
        kind: Some("knowledge".into()),
        read_command: Some(read_command(
            "knowledge",
            &key,
            &scope.namespace.slug,
            space_slug,
        )),
        state: Some(inbox_knowledge_state(latest)),
        title: Some(display_name_or_derived(
            &path,
            display_name.as_deref(),
            derived_display_name.as_deref(),
        )),
        key,
    }
}

async fn missing_record_fact(
    c: &impl ConnectionTrait,
    kind: &str,
    target: &InboxRecordRef,
) -> Result<Option<InboxRecordFact>, DbErr> {
    let Some(key) = target.key.clone() else {
        return Ok(None);
    };
    if record_tombstone_cause(c, target.id).await? == Some(Erasure) {
        return Ok(Some(erased_fact(kind, key)));
    }
    Ok(Some(removed_fact(kind, key, "Removed".into())))
}

async fn record_tombstone_cause(
    c: &impl ConnectionTrait,
    id: Uuid,
) -> Result<Option<ErasureCause>, DbErr> {
    let scope = [Scope::builder().kind(Record).id(id).build()];
    let rows = covering_tombstones(c, &scope)
        .await
        .map_err(tombstone_read_error)?;
    if rows.iter().any(|row| row.cause == Erasure) {
        return Ok(Some(Erasure));
    }
    Ok(rows.first().map(|row| row.cause))
}

async fn removed_knowledge_title(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    knowledge_id: Uuid,
    deleted_at: Option<DateTime<FixedOffset>>,
) -> Result<String, DbErr> {
    let version: Option<(Uuid, DateTime<FixedOffset>)> = skv::Entity::find()
        .select_only()
        .columns([skv::Column::AppliedBy, skv::Column::CreatedAt])
        .filter(skv::Column::TenantId.eq(tenant_id))
        .filter(skv::Column::KnowledgeId.eq(knowledge_id))
        .filter(skv::Column::Kind.eq("deletion"))
        .order_by_desc(skv::Column::Version)
        .into_tuple()
        .one(c)
        .await?;
    let Some((applied_by, created_at)) = version else {
        return Ok(match deleted_at {
            Some(at) => format!("Removed · {}", format_month_day(at)),
            None => "Removed".into(),
        });
    };
    let date = format_month_day(created_at);
    let actor: Option<String> = sperson::Entity::find_by_id(applied_by)
        .select_only()
        .column(sperson::Column::Name)
        .filter(sperson::Column::TenantId.eq(tenant_id))
        .into_tuple()
        .one(c)
        .await?;
    Ok(match actor.filter(|name| !name.trim().is_empty()) {
        Some(name) => format!("Removed by {name} · {date}"),
        None => format!("Removed · {date}"),
    })
}

async fn is_tombstoned(c: &impl ConnectionTrait, kind: ScopeKind, id: Uuid) -> Result<bool, DbErr> {
    let scope = [Scope::builder().kind(kind).id(id).build()];
    let rows = covering_tombstones(c, &scope)
        .await
        .map_err(tombstone_read_error)?;
    Ok(!rows.is_empty())
}

fn visible_space(scope: &InboxScope, tenant_id: Uuid, space_id: Uuid) -> Option<&InboxSpace> {
    (tenant_id == scope.tenant_id)
        .then(|| scope.spaces.get(&space_id))
        .flatten()
}

pub(super) fn inbox_task_state(state: &str) -> String {
    match state {
        "canceled" => "Canceled".into(),
        "done" => "Done".into(),
        "failed" => "Failed".into(),
        "planned" => "Planned".into(),
        "waiting" => "Waiting on a person".into(),
        "working" => "Working".into(),
        _ => state.to_owned(),
    }
}

fn inbox_goal_state(state: &str) -> String {
    match state {
        "achieved" => "Achieved".into(),
        "active" => "Active".into(),
        "declined" => "Declined".into(),
        "dropped" => "Dropped".into(),
        "proposed" => "Proposed".into(),
        _ => state.to_owned(),
    }
}

pub(super) fn inbox_knowledge_state(latest: Option<i64>) -> String {
    if latest.is_some() {
        "In force"
    } else {
        "Proposed"
    }
    .into()
}

pub(super) fn format_month_day(at: DateTime<FixedOffset>) -> String {
    at.with_timezone(&Utc).format("%b %-d").to_string()
}

pub(super) fn read_command(
    noun: &str,
    key: &str,
    namespace_slug: &str,
    space_slug: &str,
) -> String {
    format!("lorebay {noun} show {key} --space {namespace_slug}/{space_slug}")
}

fn key_only_fact(key: String) -> InboxRecordFact {
    InboxRecordFact {
        short_link: None,
        key,
        ..InboxRecordFact::default()
    }
}

pub(super) fn erased_fact(kind: &str, key: String) -> InboxRecordFact {
    InboxRecordFact {
        short_link: None,
        key,
        kind: Some(kind.into()),
        state: Some("Erased".into()),
        title: Some("Erased".into()),
        ..InboxRecordFact::default()
    }
}

pub(super) fn removed_fact(kind: &str, key: String, title: String) -> InboxRecordFact {
    InboxRecordFact {
        short_link: None,
        key,
        kind: Some(kind.into()),
        state: Some("Removed".into()),
        title: Some(title),
        ..InboxRecordFact::default()
    }
}

async fn load_request_objects(
    c: &impl ConnectionTrait,
    cands: &[NotificationReadCandidate],
) -> Result<HashMap<Uuid, spr::Model>, DbErr> {
    let rids = r_ids(cands, "request");
    let mut reqs = HashMap::new();
    for ch in unique_ids(&rids).chunks(READ_BATCH) {
        let rf = spr::Column::Id.is_in(ch.iter().copied());
        let rows = spr::Entity::find().filter(rf).all(c).await?;
        reqs.extend(rows.into_iter().map(|r| (r.id, r)));
    }
    Ok(reqs)
}

async fn load_digest_mutes(
    c: &impl ConnectionTrait,
    reader_live: bool,
    tid: Option<Uuid>,
    pid: Option<Uuid>,
    cands: &[NotificationReadCandidate],
) -> Result<(HashSet<Uuid>, HashSet<Uuid>), DbErr> {
    let (true, Some(tid), Some(pid)) = (reader_live, tid, pid) else {
        return Ok((HashSet::new(), HashSet::new()));
    };
    if !cands
        .iter()
        .any(|cand| matches!(cand.kind, NotificationObjectKind::DigestUpdate))
    {
        return Ok((HashSet::new(), HashSet::new()));
    }
    let mut agents = HashSet::new();
    let mut goals = HashSet::new();
    for row in load_person_mutes(c, tid, pid, None).await? {
        if let Some(agent_id) = row.agent_id {
            agents.insert(agent_id);
        }
        if let Some(goal_id) = row.goal_id {
            goals.insert(goal_id);
        }
    }
    Ok((agents, goals))
}

async fn load_objects(
    c: &impl ConnectionTrait,
    cands: &[NotificationReadCandidate],
) -> Result<Objects, DbErr> {
    let reqs = load_request_objects(c, cands).await?;
    let (tasks, task_goals, goals, goal_facts) = load_tasks_and_goals(c, cands, &reqs).await?;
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
    let ff = saf::Column::CompletedAt.is_not_null();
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
        goal_facts,
        goals,
        knowledge,
        removed_records,
        requests: reqs,
        task_goals,
        tasks,
    })
}

async fn load_tasks_and_goals(
    c: &impl ConnectionTrait,
    cands: &[NotificationReadCandidate],
    reqs: &HashMap<Uuid, spr::Model>,
) -> Result<
    (
        HashMap<Uuid, (Uuid, Uuid)>,
        HashMap<Uuid, Option<Uuid>>,
        HashMap<Uuid, (Uuid, Uuid)>,
        HashMap<Uuid, (String, String)>,
    ),
    DbErr,
> {
    let mut task_ids = r_ids(cands, "task");
    task_ids.extend(
        reqs.values()
            .flat_map(|req| [req.from_task_id, req.open_task_id].into_iter().flatten()),
    );
    let tr = fetch!(
        c,
        stask,
        &unique_ids(&task_ids),
        Id,
        [Id, TenantId, SpaceId, GoalId],
        TaskObjectRow
    );
    let mut tasks = HashMap::with_capacity(tr.len());
    let mut task_goals = HashMap::with_capacity(tr.len());
    for (id, tenant_id, space_id, goal_id) in tr {
        tasks.insert(id, (tenant_id, space_id));
        task_goals.insert(id, goal_id);
    }
    let gr = fetch!(
        c,
        sgoal,
        &r_ids(cands, "goal"),
        Id,
        [Id, TenantId, SpaceId, Title, LinkToken],
        GoalObjectRow
    );
    let mut goals = HashMap::with_capacity(gr.len());
    let mut goal_facts = HashMap::with_capacity(gr.len());
    for (id, tenant_id, space_id, title, link_token) in gr {
        goals.insert(id, (tenant_id, space_id));
        goal_facts.insert(id, (title, link_token));
    }
    Ok((tasks, task_goals, goals, goal_facts))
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
            let org_removed_transfer = row.kind == "member.removed"
                && row.metadata.get("cause").and_then(Value::as_str) == Some("person_removed");
            let proposal = proposal_source(&row);
            let ids = EventIds {
                all,
                org_removed_transfer,
                proposal,
                spaces,
            };
            map.insert(row.id, ids);
        }
    }
    Ok(map)
}

fn proposal_source(row: &event::Model) -> Option<ProposalSource> {
    let record = row.refs.get("record").and_then(|v| json_uuid(v, "id"))?;
    match row.kind.as_str() {
        "knowledge.approved" => Some(ProposalSource::Approved {
            tenant: row.tenant_id?,
            request: json_uuid(&row.metadata, "request")?,
            entry: record,
            decision: json_uuid(&row.metadata, "decision")?,
        }),
        "knowledge.out_of_date" | "knowledge.proposal_ended" => Some(ProposalSource::OutOfDate {
            request: json_uuid(&row.metadata, "proposal_request"),
            entry: record,
            proposal: json_uuid(&row.metadata, "proposal"),
        }),
        "knowledge.declined" => Some(ProposalSource::Declined {
            request: record,
            decision: json_uuid(&row.metadata, "decision")?,
        }),
        _ => None,
    }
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
            .map_err(tombstone_read_error)?;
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
) -> Result<(bool, HashSet<Uuid>, HashSet<Uuid>, HashSet<Uuid>), DbErr> {
    let pf = Condition::all()
        .add(sperson::Column::TenantId.eq(tid))
        .add(sperson::Column::Id.eq(pid))
        .add(sperson::Column::RemovedAt.is_null())
        .add(sperson::Column::Left.eq(false));
    if sperson::Entity::find().filter(pf).one(c).await?.is_none() {
        return Ok((false, HashSet::new(), HashSet::new(), HashSet::new()));
    }
    let sf = sp::Column::TenantId.eq(tid);
    let space_rows = fetch!(
        c,
        sp,
        sids,
        Id,
        [Id, State, Visibility],
        (Uuid, String, Option<String>),
        sf
    );
    let live = space_rows.iter().map(|(id, _, _)| *id).collect();
    let active_private: HashSet<Uuid> = space_rows
        .into_iter()
        .filter_map(|(id, state, visibility)| {
            (state == "active" && visibility.as_deref() == Some("private")).then_some(id)
        })
        .collect();
    let mf = Condition::all()
        .add(member::Column::AccountId.eq(pid))
        .add(member::Column::AgentId.is_null())
        .add(member::Column::State.eq(MEMBER_ACTIVE_STATE))
        .add(member::Column::RemovedAt.is_null());
    let member_rows = fetch!(
        c,
        member,
        sids,
        SpaceId,
        [SpaceId, Role],
        (Uuid, String),
        mf
    );
    let admitted = member_rows.iter().map(|(id, _)| *id).collect();
    let active_owner_spaces = member_rows
        .into_iter()
        .filter_map(|(id, role)| (role == "owner" && active_private.contains(&id)).then_some(id))
        .collect();
    Ok((true, live, admitted, active_owner_spaces))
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
) -> BTreeSet<Uuid> {
    let mut ids = BTreeSet::from_iter([tid, pid, c.space_id, c.agent_id].into_iter().flatten());
    ids.extend(c.refs.iter().map(|(_, id)| *id));
    if let Some(extra) = c.event_id.and_then(|id| ev.get(&id)) {
        ids.extend(extra.all.iter().copied());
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

fn collect_space_ids(cands: &[NotificationReadCandidate], objs: &Objects) -> Vec<Uuid> {
    let mut sids: BTreeSet<_> = cands.iter().filter_map(|x| x.space_id).collect();
    sids.extend(r_ids(cands, "space"));
    sids.extend(objs.requests.values().filter_map(|v| v.space_id));
    sids.extend(objs.tasks.values().map(|v| v.1));
    sids.extend(objs.goals.values().map(|v| v.1));
    sids.extend(objs.knowledge.values().copied());
    sids.extend(objs.files.values().map(|v| v.1));
    sids.into_iter().collect()
}

pub(super) fn unique_ids<T: Eq + Hash + Copy + Ord>(ids: &[T]) -> Vec<T> {
    Vec::from_iter(BTreeSet::from_iter(ids.iter().copied()))
}
