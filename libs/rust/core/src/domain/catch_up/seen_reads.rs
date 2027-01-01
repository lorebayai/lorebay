use std::cmp::{Reverse, max};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;
use std::sync::Arc;

use crate::domain::previews::browser_only_refusal;
use chrono::{DateTime, Utc};
use lorebay_messages::message;
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Cond, Expr, ExprTrait, Order};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Select};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::as_of::{AsOf, CardSpan, ReadKind};
use super::coverage::Coverage;
use super::feed::{
    CHANGE_KINDS, FeedError, FeedFilters, FeedKey, FeedPageRequest, FeedPosition, wire_time,
};
use super::feed_query::{
    ChangeAccess, FeedAccess, FeedSpace, ObjectIds, QUERY_PART, RecordRead, allow_targets,
    allowed_records, col, feed_access, first_permitted_change, goal_key, has_peer_change,
    live_cards, readable_changes, requested_cards, resolved_card, task_key, unseen,
};
use super::mutes::{ActiveMutes, count_active_mutes};
use crate::domain::{
    space_access::read_operation_allowed, stored::require_stored_id, tasks::task_in_space,
};
use crate::entity::{change_card as card, indexed_change as change, last_look, space};
use crate::repository::{GoalRepository, SpaceRepository, SpaceSlugRepository, TaskRepository};
use crate::{
    ActorChannel, CallTarget, Caller, LibraryState, OperationHandle, TargetKind, TaskAccessError,
    TaskError, encode_task_id, messages,
};
use change::Column as C;

pub const SEEN_STATE_SURFACE: lorebay_types::Surface = lorebay_types::Surface("seen_state");
pub(super) const OPERATION: &str = "get_since_you_looked";
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SeenMutes {
    #[default]
    Apply,
    Show,
}

#[derive(Debug)]
pub enum SeenRead {
    CardStates {
        cards: Vec<Uuid>,
        mutes: SeenMutes,
    },
    ChangedSpaces {
        spaces: Vec<Uuid>,
        limit: Option<usize>,
        cursor: Option<String>,
    },
    Counts {
        space: Option<String>,
        spaces: Vec<String>,
        kinds: BTreeSet<String>,
        bars: Option<usize>,
    },
    Halos {
        ids: Vec<String>,
    },
    LiveView {
        space: String,
        goal: Option<String>,
        task: Option<String>,
    },
    UnseenCards {
        filters: FeedFilters,
        mutes: SeenMutes,
        limit: Option<usize>,
        cursor: Option<String>,
    },
}

type Counts = BTreeMap<String, usize>;

#[derive(Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub enum SeenState {
    CardStates {
        items: Vec<CardState>,
        as_of: String,
    },
    ChangedSpaces {
        items: Vec<ChangedSpace>,
        next_cursor: Option<String>,
    },
    Counts {
        total: usize,
        by_kind: BTreeMap<String, usize>,
        bars: Vec<CountBar>,
        #[schema(value_type = Option<String>, format = "uuid")]
        current_goals: Option<Uuid>,
    },
    Halos {
        items: Vec<Halo>,
    },
    LiveView {
        last_looked_at: Option<String>,
        total: usize,
        by_subkind: BTreeMap<String, usize>,
        objects: Vec<String>,
        as_of: String,
    },
    UnseenCards {
        items: Vec<UnseenCard>,
        next_cursor: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        more: Option<Vec<SpaceCount>>,
        muted: MuteCounts,
        as_of: String,
    },
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UnseenCard {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub newest_at: String,
}
#[derive(Debug, Serialize, ToSchema)]
pub struct SpaceCount {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub count: usize,
}
#[derive(Debug, Default, Serialize, ToSchema)]
pub struct MuteCounts {
    pub agents: usize,
    pub goals: usize,
}
#[derive(Debug, Serialize, ToSchema)]
pub struct CardState {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub unseen: bool,
    #[schema(value_type = Vec<String>)]
    pub unseen_changes: Vec<Uuid>,
}
#[derive(Debug, Serialize, ToSchema)]
pub struct CountBar {
    #[serde(flatten)]
    pub subject: CountSubject,
    pub count: usize,
    pub by_kind: BTreeMap<String, usize>,
    pub update: Option<()>,
}
#[derive(Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub enum CountSubject {
    Goal {
        #[schema(value_type = Option<String>, format = "uuid", required = true)]
        goal: Option<Uuid>,
    },
    Space {
        #[schema(value_type = String, format = "uuid")]
        space: Uuid,
    },
}
#[derive(Debug, Serialize, ToSchema)]
pub struct ChangedSpace {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
}
#[derive(Debug, Serialize, ToSchema)]
pub struct Halo {
    pub id: String,
    pub count: usize,
}

impl SeenRead {
    fn filters(&self, filter_ids: usize) -> Result<FeedFilters, FeedError> {
        let filters = match self {
            Self::UnseenCards { filters, .. }
                if filters.cards.is_none()
                    && filters.since.is_none()
                    && filters.within.is_none()
                    && !filters.include_muted =>
            {
                filters.clone()
            }
            Self::CardStates { cards, .. } if (1..=filter_ids).contains(&cards.len()) => {
                FeedFilters {
                    cards: Some(cards.iter().copied().collect()),
                    ..Default::default()
                }
            }
            Self::Counts {
                space,
                spaces,
                kinds,
                bars,
            } if space.is_none() || spaces.is_empty() => {
                if bars.is_some_and(|bars| !(1..=8).contains(&bars)) {
                    return Err(FeedError::Invalid(
                        "bars",
                        message!(messages, "core-validation-failed-seen-bars"),
                    ));
                }
                FeedFilters {
                    space: space.clone(),
                    kinds: kinds.clone(),
                    ..Default::default()
                }
            }
            Self::LiveView { space, goal, task } if goal.is_some() != task.is_some() => {
                FeedFilters {
                    space: Some(space.clone()),
                    goal: goal.clone(),
                    ..Default::default()
                }
            }
            Self::ChangedSpaces {
                spaces,
                limit,
                cursor,
            } if spaces.len() <= filter_ids
                && (spaces.is_empty() || (limit.is_none() && cursor.is_none())) =>
            {
                FeedFilters::default()
            }
            Self::Halos { ids } if (1..=filter_ids).contains(&ids.len()) => FeedFilters::default(),
            _ => {
                return Err(FeedError::Invalid(
                    "read",
                    message!(messages, "core-validation-failed-seen-read"),
                ));
            }
        };
        filters.validate(filter_ids)?;
        Ok(filters)
    }
}

/// Checks the seen-state release and browser session before a host parses its read arguments.
pub fn require_seen_state(state: &LibraryState, caller: &Caller) -> Result<(), FeedError> {
    if !state.settings().released.contains(SEEN_STATE_SURFACE) {
        return Err(FeedError::SeenStateUnsupported);
    }
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Err(FeedError::BrowserOnly(browser_only_refusal(state)));
    }
    Ok(())
}

/// Reads a web-session person's seen state within their current space and record access.
pub async fn get_since_you_looked(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    read: SeenRead,
) -> Result<SeenState, FeedError> {
    require_seen_state(state, caller)?;
    let mut filters = read.filters(state.settings().core.filter_ids)?;
    let mut coverage = Coverage::default();
    let now = state.read_time();
    let (result, tenant) = state
        .run_server_read(async |handle| {
            let (access, _) = feed_access(
                handle,
                state,
                caller,
                namespace,
                (filters.space.as_deref(), OPERATION),
            )
            .await?;
            let mut spaces = match &read {
                SeenRead::ChangedSpaces { .. } => Vec::new(),
                SeenRead::Counts { spaces, .. } if !spaces.is_empty() => {
                    let ids = resolve_spaces(&access, spaces).await?;
                    access.spaces(&filters, OPERATION, Some(&ids)).await?
                }
                _ => access.spaces(&filters, OPERATION, None).await?,
            };
            spaces.sort_unstable_by_key(|space| space.identity.id);
            if filters.space.is_some() {
                filters.space = spaces.first().map(|space| space.identity.id.to_string());
            }
            if filters.goal.is_some() {
                filters.goal = spaces
                    .first()
                    .and_then(|space| space.goal)
                    .map(|id| id.to_string());
            }
            let (loaded_mutes, applied_mutes) =
                load_seen_mutes(access.tx, caller, access.tenant, &read, &mut spaces).await?;
            let tenant = access.tenant;
            let result = Reader {
                access,
                now,
                person: require_stored_id(caller.person_id())?,
                spaces: &spaces,
                filters: &filters,
                mutes: applied_mutes,
                muted_source: loaded_mutes,
            }
            .read(handle, read, &mut coverage)
            .await?;
            Ok::<_, FeedError>((result, tenant))
        })
        .await?;
    coverage.store(state, caller, tenant, now).await?;
    Ok(result)
}

async fn load_seen_mutes(
    tx: &sea_orm::DatabaseTransaction,
    caller: &Caller,
    tenant: Uuid,
    read: &SeenRead,
    spaces: &mut [FeedSpace],
) -> Result<(Option<Arc<ActiveMutes>>, Option<Arc<ActiveMutes>>), FeedError> {
    let apply_mutes = match read {
        SeenRead::UnseenCards { mutes, .. } | SeenRead::CardStates { mutes, .. } => {
            *mutes == SeenMutes::Apply
        }
        _ => true,
    };
    let need_mutes = apply_mutes || matches!(read, SeenRead::UnseenCards { .. });
    let loaded_mutes = if need_mutes {
        ActiveMutes::load(tx, caller, tenant, apply_mutes)
            .await?
            .map(Arc::new)
    } else {
        None
    };
    let applied_mutes = apply_mutes.then(|| loaded_mutes.clone()).flatten();
    if let Some(mutes) = &applied_mutes {
        for space in spaces {
            space.mutes = Some(mutes.clone());
        }
    }
    Ok((loaded_mutes, applied_mutes))
}

async fn resolve_spaces(
    access: &FeedAccess<'_>,
    references: &[String],
) -> Result<HashSet<Uuid>, FeedError> {
    let unique = references.iter().cloned().collect::<BTreeSet<_>>();
    let (mut id_tokens, mut slug_tokens) = (Vec::new(), Vec::new());
    for value in unique {
        match Reference::parse(&value) {
            Reference::Id(id) => id_tokens.push(id.to_string()),
            Reference::Name(name) if is_id_shaped(name) => return Err(FeedError::NotFound),
            Reference::Name(_) => slug_tokens.push(value),
        }
    }
    let mut ids = HashSet::new();
    let spaces = SpaceRepository::builder().connection(access.tx).build();
    for chunk in id_tokens.chunks(QUERY_PART as usize) {
        let rows = spaces.live_by_ids(chunk.to_vec()).await?;
        if rows.len() != chunk.len() || rows.iter().any(|row| row.tenant_id != access.tenant) {
            return Err(FeedError::NotFound);
        }
        ids.extend(rows.into_iter().map(|row| row.id));
    }
    let repo = SpaceSlugRepository::builder().connection(access.tx).build();
    for chunk in slug_tokens.chunks(QUERY_PART as usize) {
        let rows = repo.by_slugs(&access.caller.tenant_id, chunk).await?;
        if rows.len() != chunk.len() {
            return Err(FeedError::NotFound);
        }
        ids.extend(rows.into_iter().map(|row| row.space_id));
    }
    Ok(ids)
}

pub(super) struct Reader<'a> {
    pub access: FeedAccess<'a>,
    pub now: DateTime<Utc>,
    pub person: Uuid,
    pub spaces: &'a [FeedSpace],
    pub filters: &'a FeedFilters,
    pub mutes: Option<Arc<ActiveMutes>>,
    pub muted_source: Option<Arc<ActiveMutes>>,
}

pub(super) type ChangeCursor = (DateTimeWithTimeZone, Uuid);
type ChangePage = (Vec<RecentChange>, Option<ChangeCursor>);

#[derive(sea_orm::FromQueryResult)]
pub(super) struct RecentChange {
    pub change_id: Uuid,
    resolved_id: Uuid,
    pub event_time: DateTimeWithTimeZone,
    kind: String,
    subkind: String,
    object_kind: String,
    object_id: Uuid,
    task_key: Uuid,
    pub unseen: bool,
    pub outermost_id: Option<Uuid>,
    pub version_id: Option<Uuid>,
    pub goal_id: Option<Uuid>,
    #[sea_orm(nested)]
    pub access: ChangeAccess,
}

impl RecentChange {
    fn public_id(&self) -> String {
        if self.object_kind == "task" {
            encode_task_id(self.task_key)
        } else {
            self.object_id.to_string()
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Scan {
    RecentCards,
    Unseen,
}

impl Reader<'_> {
    /// The oldest change "what changed since" still reaches, `history.catch_up` ago.
    pub(super) fn caught_up_from(&self) -> DateTimeWithTimeZone {
        (self.now - self.access.state.settings().core.catch_up).fixed_offset()
    }

    async fn read(
        &self,
        handle: OperationHandle<'_>,
        read: SeenRead,
        coverage: &mut Coverage,
    ) -> Result<SeenState, FeedError> {
        match read {
            SeenRead::UnseenCards {
                mutes,
                limit,
                cursor,
                ..
            } => self.unseen_cards(mutes, limit, cursor, coverage).await,
            SeenRead::CardStates { mutes, .. } => self.card_states(mutes, coverage).await,
            SeenRead::Counts { spaces, bars, .. } => {
                let shown = usize::from(self.access.state.settings().core.spaces.change_bars);
                self.counts(spaces.is_empty(), bars.unwrap_or(shown)).await
            }
            SeenRead::Halos { ids } => self.halos(ids).await,
            SeenRead::LiveView {
                task: Some(task), ..
            } => self.live_view(handle, &task, coverage).await,
            SeenRead::LiveView {
                goal: Some(goal), ..
            } => self.live_view(handle, &goal, coverage).await,
            SeenRead::LiveView { .. } => Err(FeedError::NotFound),
            SeenRead::ChangedSpaces {
                spaces,
                limit,
                cursor,
            } => self.changed_spaces(&spaces, limit, cursor).await,
        }
    }

    pub(super) fn change_query(
        &self,
        space: &FeedSpace,
        cards: Option<&[Uuid]>,
        extra: Cond,
        mode: Scan,
    ) -> Option<Select<change::Entity>> {
        let mut query = readable_changes(self.access.tenant, cards, self.filters, from_ref(space))
            .filter(C::SpaceId.eq(space.identity.id))
            .filter(C::EventTime.gte(self.caught_up_from()))
            .filter(self.window_candidates(space, cards, mode, &extra))
            .filter(extra)
            .select_only()
            .columns([
                C::ChangeId,
                C::EventTime,
                C::Kind,
                C::Subkind,
                C::ObjectKind,
                C::ObjectId,
                C::RecordKind,
                C::RecordId,
                C::OutermostId,
                C::VersionId,
                C::GoalId,
            ])
            .expr_as(task_key(), "task_key")
            .expr_as(goal_key(), "goal_key")
            .expr_as(resolved_card(), "resolved_id");
        let unseen = unseen(self.person, space.joined_at?.with_timezone(&Utc));
        let flag = match mode {
            Scan::Unseen => {
                query = query.filter(unseen);
                Expr::val(true)
            }
            Scan::RecentCards => Expr::case(unseen, true).finally(false).into(),
        };
        Some(query.expr_as(flag, "unseen"))
    }

    pub(super) async fn scan(
        &self,
        space: &FeedSpace,
        (cards, extra, mode): (Option<&[Uuid]>, Cond, Scan),
        probe: bool,
        mut visit: impl FnMut(RecentChange) -> bool,
    ) -> Result<(), FeedError> {
        let Some(query) = self.change_query(space, cards, extra, mode) else {
            return Ok(());
        };
        let mut size = if probe {
            1
        } else {
            self.access.state.settings().core.feed_batch
        };
        let mut after = None;
        loop {
            let (rows, next) = self.page(query.clone(), after, size, false).await?;
            for row in rows {
                if !visit(row) {
                    return Ok(());
                }
            }
            if next.is_none() {
                return Ok(());
            }
            after = next;
            size = self.access.state.settings().core.feed_batch;
        }
    }

    pub(super) async fn unseen_page(
        &self,
        space: &FeedSpace,
        (cards, extra): (Option<&[Uuid]>, Cond),
        after: Option<ChangeCursor>,
        limit: u64,
    ) -> Result<ChangePage, FeedError> {
        let Some(query) = self.change_query(space, cards, extra, Scan::Unseen) else {
            return Ok((Vec::new(), None));
        };
        self.page(query, after, limit, true).await
    }

    async fn page(
        &self,
        mut query: Select<change::Entity>,
        after: Option<ChangeCursor>,
        limit: u64,
        lookahead: bool,
    ) -> Result<ChangePage, FeedError> {
        if let Some((at, id)) = after {
            let key = Expr::tuple([col(C::EventTime), col(C::ChangeId)]);
            let bound = Expr::tuple([Expr::val(at), Expr::val(id)]);
            query = query.filter(key.lt(bound));
        }
        let mut rows = query
            .order_by_desc(C::EventTime)
            .order_by_desc(C::ChangeId)
            .limit(limit + u64::from(lookahead))
            .into_model::<RecentChange>()
            .all(self.access.tx)
            .await?;
        let more = rows.len() >= (limit + u64::from(lookahead)) as usize;
        rows.truncate(limit as usize);
        let next = rows
            .last()
            .filter(|_| more)
            .map(|row| (row.event_time, row.change_id));
        let allowed = allowed_records(&self.access, rows.iter().map(|row| &row.access)).await?;
        rows.retain(|row| row.access.readable(&allowed));
        Ok((rows, next))
    }

    async fn has_unseen_change(&self, space: &FeedSpace) -> Result<bool, FeedError> {
        let mut found = false;
        self.scan(space, (None, Cond::all(), Scan::Unseen), true, |_| {
            found = true;
            false
        })
        .await?;
        Ok(found)
    }

    async fn card_windows(
        &self,
        space: &FeedSpace,
        ids: Option<&[Uuid]>,
    ) -> Result<HashMap<Uuid, CardWindow>, FeedError> {
        let mut windows = HashMap::new();
        if ids.is_some_and(<[Uuid]>::is_empty) {
            return Ok(windows);
        }
        self.scan(space, (ids, Cond::all(), Scan::RecentCards), false, |row| {
            let at = row.event_time.with_timezone(&Utc);
            let window = windows
                .entry(row.resolved_id)
                .or_insert_with(|| CardWindow {
                    first: at,
                    last: at,
                    endpoint: row.change_id,
                    changes: Vec::new(),
                });
            window.first = at;
            if row.unseen {
                window.changes.push(row.change_id);
            }
            true
        })
        .await?;
        Ok(windows)
    }

    fn position(&self, kind: ReadKind, target: Option<Uuid>, mutes: SeenMutes) -> AsOf {
        AsOf::new(
            &self.access,
            (self.now, self.person),
            (kind, self.filters.clone(), target, mutes),
        )
    }

    /// The default and largest page of a read, whose default is larger across all spaces.
    fn page_bounds(&self, all_spaces: bool) -> (u16, u16) {
        let pages = self.access.state.settings().core.pages;
        let default = if all_spaces { pages.seen } else { pages.list };
        (default, pages.largest)
    }

    async fn unseen_cards(
        &self,
        mutes: SeenMutes,
        limit: Option<usize>,
        cursor: Option<String>,
        coverage: &mut Coverage,
    ) -> Result<SeenState, FeedError> {
        let mut token = self.position(ReadKind::UnseenCards, None, mutes);
        let bounds = self.page_bounds(self.filters.space.is_none());
        let page = FeedPosition {
            limit,
            cursor,
            ..Default::default()
        }
        .page(
            self.access.caller,
            "unseen_cards",
            &(self.filters, mutes),
            bounds,
        )?;
        let include_more = page.boundary.is_none() && self.filters.space.is_none();
        let limit = page.limit;
        let mut all = Vec::new();
        let (mut ranked, mut totals) = self.rank_unseen(&page, include_more, &mut all).await?;
        token.position = coverage.add(all);
        let next_cursor = if ranked.len() > limit {
            ranked.pop_first();
            ranked.first_key_value().map(|(&key, _)| page.cursor(key))
        } else {
            None
        };
        let items = ranked
            .into_iter()
            .rev()
            .map(|((_, id), (space, window))| {
                let last = window.last;
                token
                    .cards
                    .push(window.span(id, coverage.add(vec![(space, window.changes.clone())])));
                if let Some(total) = totals.get_mut(&space) {
                    *total -= 1;
                }
                UnseenCard {
                    id,
                    newest_at: wire_time(last),
                }
            })
            .collect();
        let more = include_more.then(|| {
            totals
                .into_iter()
                .filter(|(_, count)| *count > 0)
                .map(|(id, count)| SpaceCount { id, count })
                .collect()
        });
        let muted = self.unseen_mute_counts().await?;
        Ok(SeenState::UnseenCards {
            items,
            next_cursor,
            more,
            muted,
            as_of: token.seal(&self.access)?,
        })
    }

    async fn unseen_mute_counts(&self) -> Result<MuteCounts, FeedError> {
        let Some(mutes) = &self.muted_source else {
            return Ok(MuteCounts::default());
        };
        let space = self
            .filters
            .space
            .as_ref()
            .and_then(|_| self.spaces.first().map(|space| space.identity.id));
        let (agents, goals) =
            count_active_mutes(self.access.tx, self.access.tenant, mutes, space).await?;
        Ok(MuteCounts { agents, goals })
    }

    async fn rank_unseen(
        &self,
        page: &FeedPageRequest,
        include_more: bool,
        all: &mut Vec<(Uuid, Vec<Uuid>)>,
    ) -> Result<(RankedCards, BTreeMap<Uuid, usize>), FeedError> {
        let mut ranked = BTreeMap::new();
        let mut totals = BTreeMap::<Uuid, usize>::new();
        for space in self.spaces {
            let space_id = space.identity.id;
            let mut changes = Vec::new();
            for (id, window) in self.card_windows(space, None).await? {
                changes.extend(window.changes.iter().copied());
                let key = (window.last.timestamp_millis(), id);
                if window.changes.is_empty() || page.boundary.is_some_and(|bound| key >= bound) {
                    continue;
                }
                if include_more {
                    *totals.entry(space_id).or_default() += 1;
                }
                ranked.insert(key, (space_id, window));
                if ranked.len() > page.limit + 1 {
                    ranked.pop_first();
                }
            }
            all.push((space_id, changes));
        }
        Ok((ranked, totals))
    }

    async fn card_states(
        &self,
        mutes: SeenMutes,
        coverage: &mut Coverage,
    ) -> Result<SeenState, FeedError> {
        let mut token = self.position(ReadKind::CardStates, None, mutes);
        let requested = requested_cards(self.access.tx, self.access.tenant, self.filters)
            .await?
            .unwrap_or_default();
        let mut by_space = HashMap::<_, Vec<_>>::new();
        for (&id, card) in &requested {
            by_space.entry(card.space).or_default().push(id);
        }
        let mut items = Vec::new();
        for space in self.spaces {
            let Some(ids) = by_space.remove(&space.identity.id) else {
                continue;
            };
            let mut windows = self.card_windows(space, Some(&ids)).await?;
            for id in ids {
                let Some(window) = self
                    .card_state_window(space, id, windows.remove(&id))
                    .await?
                else {
                    continue;
                };
                let position = coverage.add(vec![(space.identity.id, window.changes.clone())]);
                for &alias in &requested[&id].aliases {
                    token.cards.push(window.span(alias, position));
                    items.push(CardState {
                        id: alias,
                        unseen: !window.changes.is_empty(),
                        unseen_changes: window.changes.clone(),
                    });
                }
            }
        }
        items.sort_unstable_by_key(|item| item.id);
        token.cards.sort_unstable_by_key(|span| span.id);
        Ok(SeenState::CardStates {
            items,
            as_of: token.seal(&self.access)?,
        })
    }

    async fn card_state_window(
        &self,
        space: &FeedSpace,
        id: Uuid,
        recent: Option<CardWindow>,
    ) -> Result<Option<CardWindow>, FeedError> {
        if recent.is_some() {
            return Ok(recent);
        }
        use card::Column as D;
        let Some((lo, hi)) = live_cards(self.access.tenant)
            .filter(D::SpaceId.eq(space.identity.id))
            .filter(D::Id.eq(id))
            .select_only()
            .columns([D::FirstAt, D::LastAt])
            .into_tuple::<(DateTimeWithTimeZone, DateTimeWithTimeZone)>()
            .one(self.access.tx)
            .await?
        else {
            return Ok(None);
        };
        let changes = readable_changes(self.access.tenant, None, self.filters, from_ref(space))
            .filter(C::SpaceId.eq(space.identity.id))
            .filter(C::EventTime.between(lo, hi))
            .filter(resolved_card().eq(id));
        let Some((first, first_id)) =
            first_permitted_change(&self.access, changes.clone(), Order::Asc).await?
        else {
            return Ok(None);
        };
        let (last, endpoint) = first_permitted_change(&self.access, changes, Order::Desc)
            .await?
            .unwrap_or((first, first_id));
        Ok(Some(CardWindow {
            first,
            last,
            endpoint,
            changes: Vec::new(),
        }))
    }

    async fn counts(
        &self,
        allow_current_goals: bool,
        limit: usize,
    ) -> Result<SeenState, FeedError> {
        let mut bars = Vec::new();
        let mut by_kind = empty_counts();
        let single = self.filters.space.is_some();
        for space in self.spaces {
            let mut visible = self.goal_counts(space).await?;
            if single && visible.is_empty() {
                visible.insert(None, empty_counts());
            }
            let mut space_counts = empty_counts();
            for (goal, counts) in visible {
                for (kind, count) in &counts {
                    *by_kind.entry(kind.clone()).or_default() += count;
                    *space_counts.entry(kind.clone()).or_default() += count;
                }
                if single {
                    bars.push(CountBar {
                        subject: CountSubject::Goal { goal },
                        count: counts.values().sum(),
                        by_kind: counts,
                        update: None,
                    });
                }
            }
            let count = space_counts.values().sum();
            if !single && count > 0 {
                bars.push(CountBar {
                    subject: CountSubject::Space {
                        space: space.identity.id,
                    },
                    count,
                    by_kind: space_counts,
                    update: None,
                });
            }
        }
        bars.sort_by_key(|bar| Reverse(bar.count));
        bars.truncate(limit);
        let total = by_kind.values().sum();
        let current_goals = if allow_current_goals && total == 0 {
            self.current_goals().await?
        } else {
            None
        };
        Ok(SeenState::Counts {
            total,
            by_kind,
            bars,
            current_goals,
        })
    }

    async fn goal_counts(
        &self,
        space: &FeedSpace,
    ) -> Result<BTreeMap<Option<Uuid>, Counts>, FeedError> {
        let mut grouped = BTreeMap::<Option<Uuid>, Counts>::new();
        self.scan(space, (None, Cond::all(), Scan::Unseen), false, |row| {
            *grouped
                .entry(row.goal_id)
                .or_insert_with(empty_counts)
                .entry(row.kind)
                .or_default() += 1;
            true
        })
        .await?;
        if self.filters.space.is_none() {
            return Ok(grouped);
        }
        let goals = grouped.keys().flatten().copied().map(RecordRead::Goal);
        let allowed = allow_targets(&self.access, goals).await?;
        let mut visible = BTreeMap::<Option<Uuid>, Counts>::new();
        for (goal, counts) in grouped {
            let goal = goal.filter(|id| allowed.contains(&RecordRead::Goal(*id)));
            let bar = visible.entry(goal).or_insert_with(empty_counts);
            for (kind, count) in counts {
                *bar.entry(kind).or_default() += count;
            }
        }
        Ok(visible)
    }

    async fn current_goals(&self) -> Result<Option<Uuid>, FeedError> {
        let mut latest = None;
        for space in self.spaces {
            let Some(joined_at) = space.joined_at else {
                continue;
            };
            if has_peer_change(&self.access, space, self.filters, (self.person, joined_at)).await? {
                return Ok(None);
            }
            latest = max(latest, Some((joined_at, space.identity.id)));
        }
        Ok(latest.map(|(_, id)| id))
    }

    async fn changed_spaces(
        &self,
        ids: &[Uuid],
        limit: Option<usize>,
        cursor: Option<String>,
    ) -> Result<SeenState, FeedError> {
        let ids = &Vec::from_iter(ids.iter().copied().collect::<BTreeSet<_>>());
        let bounds = self.page_bounds(false);
        let page = FeedPosition {
            limit,
            cursor,
            ..Default::default()
        }
        .page(self.access.caller, "changed_spaces", &(), bounds)?;
        let mut before = page.boundary.map(|(_, id)| id);
        let membership = self.access.membership_filter()?;
        let size = (page.limit + 1) as u64;
        let mut items = Vec::<ChangedSpace>::new();
        loop {
            let membership = FeedAccess::member_page(&membership, ids, before);
            let mut condition = Cond::all().add(membership);
            if let Some(id) = before {
                condition = condition.add(space::Column::Id.lt(id));
            }
            if !ids.is_empty() {
                condition = condition.add(space::Column::Id.is_in(ids.iter().copied()));
            }
            let rows = self
                .access
                .space_candidates(OPERATION, condition, ids.is_empty().then_some(size))
                .await?;
            before = rows
                .last()
                .filter(|_| ids.is_empty() && rows.len() == size as usize)
                .map(|row| row.0);
            for row in rows {
                let Some(mut space) = self
                    .access
                    .readable_space(row, self.filters, OPERATION)
                    .await?
                else {
                    continue;
                };
                space.mutes = self.mutes.clone();
                if !self.has_unseen_change(&space).await? {
                    continue;
                }
                if ids.is_empty() && items.len() == page.limit {
                    let next_cursor = items.last().map(|item| page.cursor((0, item.id)));
                    return Ok(SeenState::ChangedSpaces { items, next_cursor });
                }
                items.push(ChangedSpace {
                    id: space.identity.id,
                });
            }
            if before.is_none() {
                return Ok(SeenState::ChangedSpaces {
                    items,
                    next_cursor: None,
                });
            }
        }
    }

    async fn halos(&self, ids: Vec<String>) -> Result<SeenState, FeedError> {
        let filter = ObjectIds::parse(
            &ids,
            FeedError::Invalid("ids", message!(messages, "core-validation-failed-seen-ids")),
        )?
        .condition();
        let mut counts = Counts::new();
        for space in self.spaces {
            self.scan(space, (None, filter.clone(), Scan::Unseen), false, |row| {
                *counts.entry(row.public_id()).or_default() += 1;
                true
            })
            .await?;
        }
        Ok(SeenState::Halos {
            items: counts
                .into_iter()
                .map(|(id, count)| Halo { id, count })
                .collect(),
        })
    }

    async fn live_view(
        &self,
        handle: OperationHandle<'_>,
        key: &str,
        coverage: &mut Coverage,
    ) -> Result<SeenState, FeedError> {
        let space = self.spaces.first().ok_or(FeedError::NotFound)?;
        let space_id = space.identity.id;
        let (object_id, condition) = if let Some(id) = space.goal {
            (id, C::GoalId.eq(id))
        } else {
            let id = self.access.live_task(handle, space_id, key).await?;
            (id, C::TaskId.eq(id))
        };
        let mut token = self.position(ReadKind::LiveView, Some(object_id), SeenMutes::Apply);
        let last_looked_at = if space.joined_at.is_some() {
            last_look::Entity::find_by_id((self.access.tenant, self.person, object_id))
                .filter(last_look::Column::SpaceId.eq(space_id))
                .filter(last_look::Column::LookedAt.gte(self.caught_up_from()))
                .one(self.access.tx)
                .await?
                .map(|row| wire_time(row.looked_at.with_timezone(&Utc)))
        } else {
            None
        };
        let mut objects = BTreeSet::new();
        let mut by_subkind = Counts::new();
        let mut ids = Vec::new();
        self.scan(
            space,
            (None, Cond::all().add(condition), Scan::RecentCards),
            false,
            |row| {
                if row.unseen {
                    ids.push(row.change_id);
                    if objects.len() < 1_000 {
                        objects.insert(row.public_id());
                    }
                    *by_subkind.entry(row.subkind).or_default() += 1;
                }
                true
            },
        )
        .await?;
        token.position = coverage.add(vec![(space_id, ids)]);
        Ok(SeenState::LiveView {
            last_looked_at,
            total: by_subkind.values().sum(),
            by_subkind,
            objects: objects.into_iter().collect(),
            as_of: token.seal(&self.access)?,
        })
    }
}

impl FeedAccess<'_> {
    pub(super) async fn live_goal(
        &self,
        handle: OperationHandle<'_>,
        space_id: Uuid,
        reference: &str,
    ) -> Result<Uuid, FeedError> {
        let repo = GoalRepository::builder().connection(self.tx).build();
        let goal = match handle {
            OperationHandle::Read(..) => repo.by_space_and_number(space_id, reference).await?,
            OperationHandle::Write(..) => repo.share_in_space(space_id, reference).await?,
        }
        .filter(|goal| goal.tenant_id == self.tenant)
        .ok_or(FeedError::NotFound)?;
        let scopes = [
            Scope {
                kind: ScopeKind::Tenant,
                id: self.tenant,
            },
            Scope {
                kind: ScopeKind::Space,
                id: space_id,
            },
            Scope {
                kind: ScopeKind::Record,
                id: goal.id,
            },
        ];
        if !read_operation_allowed(
            self.tx,
            self.state,
            self.caller,
            CallTarget::Object(TargetKind::Goal, &goal.id.to_string()),
            "get_goal",
        )
        .await?
            || covering_tombstones(self.tx, &scopes)
                .await
                .map_err(anyhow::Error::from)?
                .iter()
                .any(|row| row.cause != ErasureCause::Removal)
        {
            return Err(FeedError::NotFound);
        }
        Ok(goal.id)
    }

    pub(super) async fn live_task(
        &self,
        handle: OperationHandle<'_>,
        space_id: Uuid,
        key: &str,
    ) -> Result<Uuid, FeedError> {
        let task = task_in_space(handle, self.caller, &space_id.to_string(), key)
            .await
            .map_err(task_error)?;
        if matches!(handle, OperationHandle::Write(..))
            && TaskRepository::builder()
                .connection(self.tx)
                .build()
                .share_ids(&[task.id])
                .await?
                .into_iter()
                .all(|locked| locked.tenant_id != self.tenant || locked.space_id != space_id)
        {
            return Err(FeedError::NotFound);
        }
        let key = encode_task_id(task.random_id);
        let scopes = [
            Scope {
                kind: ScopeKind::Tenant,
                id: self.tenant,
            },
            Scope {
                kind: ScopeKind::Space,
                id: space_id,
            },
            Scope {
                kind: ScopeKind::Record,
                id: task.id,
            },
        ];
        if !read_operation_allowed(
            self.tx,
            self.state,
            self.caller,
            CallTarget::Object(TargetKind::Task, &key),
            "get_task",
        )
        .await?
            || covering_tombstones(self.tx, &scopes)
                .await
                .map_err(anyhow::Error::from)?
                .iter()
                .any(|row| row.cause != ErasureCause::Removal)
        {
            return Err(FeedError::NotFound);
        }
        Ok(task.id)
    }
}

fn task_error(error: TaskError) -> FeedError {
    match error {
        TaskError::NotFound | TaskError::Access(TaskAccessError::NotFound) => FeedError::NotFound,
        TaskError::Database(error) | TaskError::Access(TaskAccessError::Database(error)) => {
            error.into()
        }
        TaskError::Access(TaskAccessError::Space(error)) => error.into(),
        other => anyhow::Error::from(other).into(),
    }
}

type RankedCards = BTreeMap<FeedKey, (Uuid, CardWindow)>;

struct CardWindow {
    first: DateTime<Utc>,
    last: DateTime<Utc>,
    endpoint: Uuid,
    changes: Vec<Uuid>,
}

impl CardWindow {
    fn span(&self, id: Uuid, position: Option<Uuid>) -> CardSpan {
        CardSpan {
            id,
            first: self.first,
            last: self.last,
            endpoint: self.endpoint,
            position,
        }
    }
}

fn empty_counts() -> Counts {
    CHANGE_KINDS
        .into_iter()
        .map(|kind| (kind.to_owned(), 0))
        .collect()
}
