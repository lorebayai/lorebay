use std::collections::{BTreeSet, HashMap, HashSet};

use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::sea_query::SimpleExpr;
use sea_orm::{
    ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Select,
};
use uuid::Uuid;

use super::typos::Typed;
use super::{SearchError, SearchGroup, SearchHit, SearchKind, SearchResults, SearchSpace};
use crate::domain::key::{ItemRef, KeyKind, format_key};
use crate::domain::live::{ReadRecord, readable_records};
use crate::domain::person_requests::request_in_space;
use crate::domain::request_reads::conceals_request_details;
use crate::domain::space_access::token_outside_space;
use crate::domain::spaces::person_for;
use crate::domain::stored::require_stored_id;
use crate::domain::{
    check_active_person, display_name_or_derived, file_display_name, resolve_tenant, tenant_space,
};
use crate::entity::{
    space, space_agent_file as agent_file, space_goal as goal, space_knowledge as knowledge,
    space_person_request as request, space_slug as slug, space_task as task,
};
use crate::repository::{
    AgentFileVersionRepository, KnowledgeName, NameRows, OutsideSpaces, SearchNames, SearchRow,
    SearchSpaces, SpaceRepository, current_name, outside_space_ids, readable_spaces_subquery,
    visible_files_query,
};
use crate::search_text::fold;
use crate::{
    CallContext, CallOperation, CallTarget, Caller, LibraryState, LinkKind, OperationHandle,
    PersonRequestError, RequestWords, SHORT_LINKS_SURFACE, SpaceAccessError, TargetKind,
    TenantError, TenantKind, encode_task_id, short_link, short_link_address,
};

const GROUP_HITS: usize = 5;
const PAGE_ROWS: usize = 50;
const PAGES: usize = 4;
const NAMES_COMPARED: u64 = 20_000;

const KINDS: [SearchKind; 5] = [
    SearchKind::Space,
    SearchKind::Goal,
    SearchKind::Task,
    SearchKind::Knowledge,
    SearchKind::File,
];

/// A record a match names, before Core reads it.
#[derive(Clone, Copy)]
pub(super) struct Candidate {
    pub id: Uuid,
    pub space_id: Uuid,
}

/// How a candidate matched, checked again against the record as it is now.
#[derive(Clone, Copy)]
enum Matched<'a> {
    Key,
    Misspelled(&'a [&'a str]),
    Words(&'a [&'a str]),
}

/// A record read from its source table, before Core asks whether the caller may read it.
struct Record {
    candidate: Candidate,
    public_id: String,
    key: Option<String>,
    path: Option<String>,
    name: String,
    stored: String,
    version: Option<i64>,
    short_link: Option<String>,
}

/// The groups filled so far.
#[derive(Default)]
pub(super) struct Found {
    keyed: Option<SearchKind>,
    groups: Vec<SearchGroup>,
}

pub(super) struct Search<'a> {
    state: &'a LibraryState,
    handle: OperationHandle<'a>,
    caller: &'a Caller,
    spaces: SearchSpaces,
}

impl SearchKind {
    pub(super) fn from_stored(kind: &str) -> Option<Self> {
        KINDS
            .into_iter()
            .find(|candidate| candidate.stored() == kind)
    }

    /// The kind's name in the name index.
    const fn stored(self) -> &'static str {
        match self {
            Self::Space => "space",
            Self::Goal => "goal",
            Self::Task => "task",
            Self::Knowledge => "knowledge",
            Self::File => "file",
            Self::Request => "request",
        }
    }

    fn from_letter(letter: char) -> Option<Self> {
        match letter.to_ascii_uppercase() {
            'G' => Some(Self::Goal),
            'T' => Some(Self::Task),
            'K' => Some(Self::Knowledge),
            'F' => Some(Self::File),
            'R' => Some(Self::Request),
            _ => None,
        }
    }
}

impl Found {
    fn group(&mut self, kind: SearchKind) -> &mut SearchGroup {
        let index = self
            .groups
            .iter()
            .position(|group| group.kind == kind)
            .unwrap_or_else(|| {
                self.groups.push(SearchGroup {
                    kind,
                    items: Vec::new(),
                    more: false,
                });
                self.groups.len() - 1
            });
        &mut self.groups[index]
    }

    /// Adds hits in order, each record once, until the group is full.
    fn add(&mut self, kind: SearchKind, hits: Vec<SearchHit>) -> bool {
        if hits.is_empty() {
            return false;
        }
        let group = self.group(kind);
        for hit in hits {
            if group.items.iter().any(|item| item.id == hit.id) {
                continue;
            }
            if group.items.len() == GROUP_HITS {
                group.more = true;
                break;
            }
            group.items.push(hit);
        }
        group.more
    }

    fn is_full(&self, kind: SearchKind) -> bool {
        self.groups
            .iter()
            .any(|group| group.kind == kind && group.more)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub(super) fn into_results(mut self) -> SearchResults {
        let keyed = self.keyed;
        self.groups.sort_by_key(|group| {
            let order = KINDS
                .iter()
                .position(|&kind| kind == group.kind)
                .unwrap_or(KINDS.len());
            (Some(group.kind) != keyed, order)
        });
        SearchResults {
            groups: self.groups,
        }
    }
}

impl<'a> Search<'a> {
    pub(super) async fn open(
        state: &'a LibraryState,
        handle: OperationHandle<'a>,
        caller: &'a Caller,
        current: Option<Uuid>,
        cached_open: Option<bool>,
    ) -> Result<(Self, Option<bool>), SearchError> {
        check_active_person(handle, caller).await?;
        let agent = if caller.is_agent() {
            Some(require_stored_id(caller.agent()?)?)
        } else {
            None
        };
        let (directory, sees_open) = if agent.is_none()
            && caller.token_space().is_none()
            && caller.tenant_kind == TenantKind::Org
        {
            let person = person_for(handle, caller).await?;
            let open = match cached_open {
                Some(open) => open,
                None => state.sees_open_spaces(handle.transaction(), caller).await?,
            };
            let directory = (open || person.reach).then(|| {
                outside_space_ids(OutsideSpaces {
                    tenant: &caller.tenant_id,
                    person: person.id,
                    reach: person.reach,
                    open,
                })
            });
            (directory, Some(open))
        } else {
            (None, None)
        };
        Ok((
            Self {
                state,
                handle,
                caller,
                spaces: SearchSpaces {
                    tenant: require_stored_id(&caller.tenant_id)?,
                    current,
                    readable: readable_spaces_subquery(
                        caller.person_id(),
                        agent,
                        caller.token_space(),
                    ),
                    directory,
                },
            },
            sees_open,
        ))
    }

    /// Puts the named space's hits first, else `not_found.generic` for one the caller can't see.
    pub(super) async fn enter(&mut self, space: &str) -> Result<Uuid, SearchError> {
        // Postgres refuses a NUL in a text value.
        if space.contains('\0') {
            return Err(SpaceAccessError::NotFound.into());
        }
        let tx = self.handle.transaction();
        let (found, _) = tenant_space(tx, self.caller, space).await?;
        if let Some(error) = token_outside_space(tx, self.caller, Some(found.id)).await? {
            return Err(error.into());
        }
        let seen = space::Entity::find_by_id(found.id)
            .filter(self.spaces.of_spaces(space::Column::Id))
            .one(tx)
            .await?
            .is_some();
        if !seen || self.allowed_spaces(tx, vec![found.id]).await?.is_empty() {
            return Err(SpaceAccessError::NotFound.into());
        }
        self.spaces.current = Some(found.id);
        Ok(found.id)
    }

    /// Adds every record with exactly the key `q` names.
    pub(super) async fn by_key(&self, q: &str, found: &mut Found) -> Result<(), SearchError> {
        let (space, key) = match q.rsplit_once('#') {
            Some((space, key)) => (Some(space).filter(|space| !space.is_empty()), key),
            None => (None, q),
        };
        // Folding reads full-width letters and every dash as typed.
        let key = fold(key);
        let mut letters = key.chars();
        let Some(kind) = letters.next().and_then(SearchKind::from_letter) else {
            return Ok(());
        };
        if kind == SearchKind::Request
            && conceals_request_details(self.state, self.handle.transaction(), self.caller).await?
        {
            return Ok(());
        }
        let rest = letters.as_str();
        let digits = rest.strip_prefix(' ').unwrap_or(rest);
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Ok(());
        }
        let Ok(number) = digits.parse::<i64>() else {
            return Ok(());
        };
        let Some(narrowed) = self.narrowed(space).await? else {
            return Ok(());
        };
        let candidates = self.numbered(kind, number, narrowed).await?;
        // Each request is read by itself, so read no more than the group needs.
        let rows = if kind == SearchKind::Request {
            GROUP_HITS + 1
        } else {
            PAGE_ROWS
        };
        for page in candidates.chunks(rows) {
            let hits = self.hits(kind, page, Matched::Key).await?;
            if found.add(kind, hits) {
                break;
            }
        }
        if found.groups.iter().any(|group| group.kind == kind) {
            found.keyed = Some(kind);
        }
        Ok(())
    }

    /// The space a `space#` or `namespace/space#` prefix names, or `None` when it names none
    /// of this namespace.
    async fn narrowed(&self, prefix: Option<&str>) -> Result<Option<Option<Uuid>>, SearchError> {
        let Some(prefix) = prefix else {
            return Ok(Some(None));
        };
        let space = match prefix.split_once('/') {
            Some((namespace, space)) => {
                match resolve_tenant(self.handle.transaction(), namespace).await {
                    Ok(named) if named.id == self.caller.tenant_id => space,
                    Ok(_) | Err(TenantError::NotFound) => return Ok(None),
                    Err(error) => return Err(error.into()),
                }
            }
            None => prefix,
        };
        let id = slug::Entity::find()
            .select_only()
            .column(slug::Column::SpaceId)
            .filter(slug::Column::TenantId.eq(self.spaces.tenant))
            .filter(slug::Column::Slug.eq(space))
            // A space the caller can't open reads as one that doesn't exist.
            .filter(self.spaces.of_records(slug::Column::SpaceId))
            .into_tuple::<Uuid>()
            .one(self.handle.transaction())
            .await?;
        Ok(id.map(Some))
    }

    /// The records of one kind numbered `number`, the current space's first.
    async fn numbered(
        &self,
        kind: SearchKind,
        number: i64,
        space: Option<Uuid>,
    ) -> Result<Vec<Candidate>, SearchError> {
        macro_rules! numbered {
            ($entity:ident, $rows:expr) => {{
                let mut query = $rows
                    .select_only()
                    .columns([$entity::Column::Id, $entity::Column::SpaceId])
                    .filter($entity::Column::TenantId.eq(self.spaces.tenant))
                    .filter($entity::Column::Number.eq(number))
                    .filter(self.spaces.of_records($entity::Column::SpaceId));
                if let Some(space) = space {
                    query = query.filter($entity::Column::SpaceId.eq(space));
                }
                let order = self.spaces.order($entity::Column::SpaceId);
                self.candidates(query, (order, $entity::Column::Id)).await
            }};
        }
        match kind {
            SearchKind::Goal => numbered!(goal, goal::Entity::find()),
            SearchKind::Task => numbered!(task, task::Entity::find()),
            SearchKind::Knowledge => numbered!(knowledge, knowledge::Entity::find()),
            SearchKind::Request => numbered!(request, request::Entity::find()),
            SearchKind::File => {
                let mut query = visible_files_query()
                    .select_only()
                    .columns([agent_file::Column::Id, agent_file::Column::SpaceId])
                    .filter(agent_file::Column::TenantId.eq(self.spaces.tenant))
                    .filter(agent_file::Column::Number.eq(number))
                    .filter(self.spaces.of_records(agent_file::Column::SpaceId));
                if let Some(space) = space {
                    query = query.filter(agent_file::Column::SpaceId.eq(space));
                }
                let order = self.spaces.order(agent_file::Column::SpaceId);
                self.candidates(query, (order, agent_file::Column::Id))
                    .await
            }
            SearchKind::Space => Ok(Vec::new()),
        }
    }

    async fn candidates<E: EntityTrait>(
        &self,
        query: Select<E>,
        (order, id): (SimpleExpr, E::Column),
    ) -> Result<Vec<Candidate>, SearchError> {
        let rows = query
            .order_by_asc(order)
            .order_by_asc(id)
            .limit((PAGE_ROWS * PAGES) as u64)
            .into_tuple::<(Uuid, Uuid)>()
            .all(self.handle.transaction())
            .await?;
        Ok(rows
            .into_iter()
            .map(|(id, space_id)| Candidate { id, space_id })
            .collect())
    }

    /// Adds each kind's records whose names hold every word.
    pub(super) async fn by_name(
        &self,
        words: &[&str],
        found: &mut Found,
    ) -> Result<(), SearchError> {
        let names = SearchNames(self.handle.transaction(), &self.spaces);
        for kind in KINDS {
            // The key alone may have filled a group past its limit.
            if found.is_full(kind) {
                continue;
            }
            for page in 0..PAGES {
                let offset = (page * PAGE_ROWS) as u64;
                let rows = names
                    .matching(kind.stored(), words, (offset, PAGE_ROWS as u64))
                    .await?;
                let candidates = rows
                    .iter()
                    .map(|row| Candidate {
                        id: row.object_id,
                        space_id: row.space_id,
                    })
                    .collect::<Vec<_>>();
                let hits = self.hits(kind, &candidates, Matched::Words(words)).await?;
                if found.add(kind, hits) || rows.len() < PAGE_ROWS {
                    break;
                }
            }
        }
        Ok(())
    }

    /// The names a misspelling is compared with: spaces first, then records.
    pub(super) async fn names_to_compare(&self) -> Result<Vec<SearchRow>, SearchError> {
        let names = SearchNames(self.handle.transaction(), &self.spaces);
        let mut rows = names.newest(NameRows::Spaces, NAMES_COMPARED).await?;
        let left = NAMES_COMPARED - rows.len() as u64;
        if left > 0 {
            rows.extend(names.newest(NameRows::Records, left).await?);
        }
        Ok(rows)
    }

    pub(super) async fn by_misspelled_name(
        &self,
        words: &[&str],
        close: Vec<(SearchKind, Vec<Candidate>)>,
        found: &mut Found,
    ) -> Result<(), SearchError> {
        for (kind, candidates) in close {
            let hits = self
                .hits(kind, &candidates, Matched::Misspelled(words))
                .await?;
            found.add(kind, hits);
        }
        Ok(())
    }

    /// The candidates the caller may open that still match, in the candidates' order.
    async fn hits(
        &self,
        kind: SearchKind,
        candidates: &[Candidate],
        matched: Matched<'_>,
    ) -> Result<Vec<SearchHit>, SearchError> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let mut records = if kind == SearchKind::Request {
            self.requests(candidates).await?
        } else {
            self.records(kind, candidates).await?
        };
        records.retain(|_, record| match matched {
            Matched::Key => true,
            Matched::Words(words) => words.iter().all(|word| record.stored.contains(word)),
            Matched::Misspelled(words) => Typed::new(words).mistakes(&record.stored).is_some(),
        });
        if records.is_empty() {
            return Ok(Vec::new());
        }
        let allowed = self.allowed(kind, records.values()).await?;
        records.retain(|id, _| allowed.contains(id));
        let space_ids = records
            .values()
            .map(|record| record.candidate.space_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let spaces = SpaceRepository::builder()
            .connection(self.handle.transaction())
            .build()
            .identities(&self.caller.tenant_id, &space_ids, self.handle.catalogs())
            .await?;
        Ok(candidates
            .iter()
            .filter_map(|candidate| records.remove(&candidate.id))
            .filter_map(|record| {
                let space = spaces.get(&record.candidate.space_id)?;
                Some(SearchHit {
                    kind,
                    id: record.public_id,
                    key: record.key,
                    path: record.path,
                    name: record.name,
                    version: record.version,
                    short_link: record.short_link,
                    space: SearchSpace {
                        id: space.id.clone(),
                        slug: space.slug.clone(),
                        name: space.name.clone(),
                    },
                    space_archived: space.state == "archived",
                })
            })
            .collect())
    }

    /// The candidates' current rows, in the spaces the caller may read them from.
    async fn records(
        &self,
        kind: SearchKind,
        candidates: &[Candidate],
    ) -> Result<HashMap<Uuid, Record>, SearchError> {
        let records = match kind {
            SearchKind::File => self.file_records(candidates).await?,
            SearchKind::Goal => self.goal_records(candidates).await?,
            SearchKind::Knowledge => self.knowledge_records(candidates).await?,
            SearchKind::Request => Vec::new(),
            SearchKind::Space => self.space_records(candidates).await?,
            SearchKind::Task => self.task_records(candidates).await?,
        };
        Ok(by_id(records))
    }

    /// `query` cut to the candidates that are still in a space the caller can open.
    fn scoped<E: EntityTrait>(
        &self,
        query: Select<E>,
        (id, tenant, space): (E::Column, E::Column, E::Column),
        candidates: &[Candidate],
    ) -> Select<E> {
        query
            .filter(id.is_in(candidates.iter().map(|candidate| candidate.id)))
            .filter(tenant.eq(self.spaces.tenant))
            .filter(self.spaces.of_records(space))
    }

    async fn file_records(&self, candidates: &[Candidate]) -> Result<Vec<Record>, SearchError> {
        use agent_file::Column;
        let columns = (Column::Id, Column::TenantId, Column::SpaceId);
        let rows = self
            .scoped(visible_files_query(), columns, candidates)
            .all(self.handle.transaction())
            .await?;
        let current = AgentFileVersionRepository::builder()
            .connection(self.handle.transaction())
            .build()
            .current_for_files(&rows)
            .await?;
        Ok(rows
            .iter()
            .map(|row| Record {
                candidate: Candidate {
                    id: row.id,
                    space_id: row.space_id,
                },
                public_id: row.id.to_string(),
                key: Some(format_key(KeyKind::File, row.number)),
                path: None,
                name: file_display_name(row),
                stored: current_name(row),
                version: current
                    .get(&row.id)
                    .and_then(|version| version.version_number),
                short_link: short_link(self.state.settings(), LinkKind::File, &row.link_token),
            })
            .collect())
    }

    async fn goal_records(&self, candidates: &[Candidate]) -> Result<Vec<Record>, SearchError> {
        use goal::Column;
        let columns = (Column::Id, Column::TenantId, Column::SpaceId);
        let rows = self
            .scoped(goal::Entity::find(), columns, candidates)
            .all(self.handle.transaction())
            .await?;
        Ok(rows
            .iter()
            .map(|row| Record {
                candidate: Candidate {
                    id: row.id,
                    space_id: row.space_id,
                },
                public_id: row.id.to_string(),
                key: Some(format_key(KeyKind::Goal, row.number)),
                path: None,
                name: row.title.clone(),
                stored: current_name(row),
                version: None,
                short_link: Some(short_link_address(
                    &self.state.settings().web_base,
                    LinkKind::Goal,
                    &row.link_token,
                )),
            })
            .collect())
    }

    async fn knowledge_records(
        &self,
        candidates: &[Candidate],
    ) -> Result<Vec<Record>, SearchError> {
        use knowledge::Column;
        let columns = (Column::Id, Column::TenantId, Column::SpaceId);
        let published = knowledge::Entity::find()
            .filter(Column::LatestVersion.is_not_null())
            .filter(Column::DeletedAt.is_null());
        let rows = self
            .scoped(published, columns, candidates)
            .select_only()
            .columns([Column::Id, Column::TenantId, Column::SpaceId])
            .columns([
                Column::Number,
                Column::LinkToken,
                Column::Path,
                Column::DisplayName,
                Column::DerivedDisplayName,
            ])
            .into_model::<KnowledgeName>()
            .all(self.handle.transaction())
            .await?;
        Ok(rows
            .iter()
            .map(|row| Record {
                candidate: Candidate {
                    id: row.id,
                    space_id: row.space_id,
                },
                public_id: row.id.to_string(),
                key: None,
                path: Some(row.path.clone()),
                name: display_name_or_derived(
                    &row.path,
                    row.display_name.as_deref(),
                    row.derived_display_name.as_deref(),
                ),
                stored: current_name(row),
                version: None,
                short_link: short_link(self.state.settings(), LinkKind::Knowledge, &row.link_token),
            })
            .collect())
    }

    async fn task_records(&self, candidates: &[Candidate]) -> Result<Vec<Record>, SearchError> {
        use task::Column;
        let columns = (Column::Id, Column::TenantId, Column::SpaceId);
        let rows = self
            .scoped(task::Entity::find(), columns, candidates)
            .all(self.handle.transaction())
            .await?;
        Ok(rows
            .iter()
            .map(|row| Record {
                candidate: Candidate {
                    id: row.id,
                    space_id: row.space_id,
                },
                public_id: encode_task_id(row.random_id),
                key: Some(format_key(KeyKind::Task, row.number)),
                path: None,
                name: row.title.clone(),
                stored: current_name(row),
                version: None,
                short_link: short_link(self.state.settings(), LinkKind::Task, &row.link_token),
            })
            .collect())
    }

    /// Spaces the caller can open or sees in the directory; only the former have short links.
    async fn space_records(&self, candidates: &[Candidate]) -> Result<Vec<Record>, SearchError> {
        let tx = self.handle.transaction();
        let ids = candidates.iter().map(|candidate| candidate.id);
        let rows = space::Entity::find()
            .filter(space::Column::Id.is_in(ids.clone()))
            .filter(space::Column::TenantId.eq(self.spaces.tenant))
            .filter(self.spaces.of_spaces(space::Column::Id))
            .all(tx)
            .await?;
        let settings = self.state.settings();
        let readable = if settings.released.contains(SHORT_LINKS_SURFACE) {
            space::Entity::find()
                .select_only()
                .column(space::Column::Id)
                .filter(space::Column::Id.is_in(ids))
                .filter(space::Column::TenantId.eq(self.spaces.tenant))
                .filter(self.spaces.of_records(space::Column::Id))
                .into_tuple::<Uuid>()
                .all(tx)
                .await?
        } else {
            Vec::new()
        };
        Ok(rows
            .iter()
            .map(|row| Record {
                candidate: Candidate {
                    id: row.id,
                    space_id: row.id,
                },
                public_id: row.id.to_string(),
                key: None,
                path: None,
                name: row.name.clone(),
                stored: current_name(row),
                version: None,
                short_link: readable.contains(&row.id).then(|| {
                    short_link_address(&settings.web_base, LinkKind::Space, &row.link_token)
                }),
            })
            .collect())
    }

    /// Requests are read one at a time, under the single read's own rules.
    async fn requests(
        &self,
        candidates: &[Candidate],
    ) -> Result<HashMap<Uuid, Record>, SearchError> {
        let mut records = Vec::new();
        for &candidate in candidates {
            let read = request_in_space(
                (self.handle, self.state),
                self.caller,
                &candidate.space_id.to_string(),
                ItemRef::Id(&candidate.id.to_string()),
            )
            .await;
            let request = match read {
                Ok((request, _)) => request,
                // A request that stopped being readable since it was matched is left out.
                Err(PersonRequestError::NotFound) => continue,
                Err(PersonRequestError::Access(error)) if error.problem().is_some() => continue,
                Err(PersonRequestError::Database(error)) => return Err(error.into()),
                Err(error) => return Err(anyhow::Error::from(error).into()),
            };
            let details = request.details;
            let name = match details.words {
                Some(RequestWords::Achievement(_)) => details.achievement_title.unwrap_or_default(),
                Some(RequestWords::BlockedGoal { needs }) => needs,
                Some(RequestWords::Ownership { ask, .. }) => ask,
                Some(RequestWords::Question(words)) => words.question,
                Some(RequestWords::Approval(words)) => words.action,
                Some(RequestWords::Result(words)) => words.headline,
                Some(RequestWords::Proposal(words)) => words
                    .note
                    .or_else(|| details.target.as_ref().map(|target| target.title.clone()))
                    .unwrap_or_default(),
                None => String::new(),
            };
            records.push(Record {
                candidate,
                public_id: details.id,
                key: details.key,
                path: None,
                name,
                stored: String::new(),
                version: None,
                short_link: details.short_link,
            });
        }
        Ok(by_id(records))
    }

    /// Records not erased or deleted that the Host lets the caller read.
    async fn allowed<'r>(
        &self,
        kind: SearchKind,
        records: impl Iterator<Item = &'r Record>,
    ) -> Result<HashSet<Uuid>, SearchError> {
        let tx = self.handle.transaction();
        let (operation, target) = match kind {
            SearchKind::Space => {
                let ids = records.map(|record| record.candidate.id).collect();
                return self.allowed_spaces(tx, ids).await;
            }
            SearchKind::Goal => ("get_goal", TargetKind::Goal),
            SearchKind::Task => ("get_task", TargetKind::Task),
            SearchKind::Knowledge => ("get_knowledge", TargetKind::KnowledgeEntry),
            SearchKind::File => ("get_file", TargetKind::File),
            SearchKind::Request => ("get_request", TargetKind::Request),
        };
        let records = records
            .map(|record| ReadRecord {
                tenant_id: self.spaces.tenant,
                space_id: record.candidate.space_id,
                id: record.candidate.id,
                target_id: record.public_id.clone(),
            })
            .collect();
        Ok(readable_records(
            self.state,
            tx,
            Some(self.caller),
            (operation, target),
            records,
        )
        .await?)
    }

    // No target kind names a space, so this asks as `get_space` does.
    async fn allowed_spaces(
        &self,
        tx: &DatabaseTransaction,
        ids: Vec<Uuid>,
    ) -> Result<HashSet<Uuid>, SearchError> {
        let scopes = ids
            .iter()
            .map(|&id| Scope {
                kind: ScopeKind::Space,
                id,
            })
            .chain([Scope {
                kind: ScopeKind::Tenant,
                id: self.spaces.tenant,
            }])
            .collect::<Vec<_>>();
        let gone = covering_tombstones(tx, &scopes)
            .await
            .map_err(anyhow::Error::from)?
            .into_iter()
            .filter(|row| row.cause != ErasureCause::Removal)
            .map(|row| row.scope.id)
            .collect::<HashSet<_>>();
        if gone.contains(&self.spaces.tenant) {
            return Ok(HashSet::new());
        }
        let live = ids
            .into_iter()
            .filter(|id| !gone.contains(id))
            .map(|id| (id, id.to_string()))
            .collect::<Vec<_>>();
        let calls = live
            .iter()
            .map(|(_, space)| CallContext {
                caller: self.caller,
                operation: CallOperation::Read("get_space"),
                target: CallTarget::Space(space),
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            })
            .collect::<Vec<_>>();
        let answers = self.state.allow_caller_policy_batch(tx, &calls).await?;
        Ok(live
            .iter()
            .zip(answers)
            .filter(|(_, answer)| matches!(answer, crate::Allowance::Allowed))
            .map(|((id, _), _)| *id)
            .collect())
    }
}

fn by_id(records: Vec<Record>) -> HashMap<Uuid, Record> {
    records
        .into_iter()
        .map(|record| (record.candidate.id, record))
        .collect()
}
