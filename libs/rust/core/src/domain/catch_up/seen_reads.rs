use std::cmp::{Reverse, max, min};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::iter::once;
use std::slice::from_ref;

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Cond, Expr, ExprTrait, Order};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Select};
use serde::{Deserialize, Serialize};
use url::{Position, Url};
use utoipa::ToSchema;
use uuid::Uuid;

use super::as_of::{AsOf, ReadKind};
use super::feed::{
    CHANGE_KINDS, FeedError, FeedFilters, FeedKey, FeedPageRequest, FeedPosition, wire_time,
};
use super::feed_query::{
    BATCH, ChangeAccess, FeedAccess, FeedSpace, allowed_records, card_aliases, col, feed_access,
    readable_changes, requested_cards, resolved_card, since_join, task_key, unseen,
};
use crate::domain::{
    space_access::read_operation_allowed, stored::require_stored_id, tasks::task_in_space,
};
use crate::entity::{indexed_change as change, last_look, space};
use crate::repository::SpaceSlugRepository;
use crate::{
    ActorChannel, CallTarget, Caller, LibraryState, OperationHandle, TargetKind, TaskAccessError,
    TaskError, decode_task_id, encode_task_id,
};
use change::Column as C;

pub const SEEN_STATE_SURFACE: lorebay_types::Surface = lorebay_types::Surface("seen_state");
const OPERATION: &str = "get_since_you_looked";
const HORIZON: TimeDelta = TimeDelta::days(14);
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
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
    fn filters(&self) -> Result<FeedFilters, FeedError> {
        let filters = match self {
            Self::UnseenCards { filters, .. }
                if filters.cards.is_none() && filters.since.is_none() && !filters.include_muted =>
            {
                filters.clone()
            }
            Self::CardStates { cards, .. } if (1..=100).contains(&cards.len()) => FeedFilters {
                cards: Some(cards.iter().copied().collect()),
                ..Default::default()
            },
            Self::Counts {
                space,
                spaces,
                kinds,
                bars,
            } if space.is_none() || spaces.is_empty() => {
                if !(1..=8).contains(&bars.unwrap_or(5)) {
                    return Err(FeedError::Invalid("bars", "Choose from 1 to 8 bars."));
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
            } if spaces.len() <= 100
                && (spaces.is_empty() || (limit.is_none() && cursor.is_none())) =>
            {
                FeedFilters::default()
            }
            Self::Halos { ids } if (1..=100).contains(&ids.len()) => FeedFilters::default(),
            _ => {
                return Err(FeedError::Invalid(
                    "read",
                    "Give the arguments for this seen-state read.",
                ));
            }
        };
        filters.validate()?;
        Ok(filters)
    }
}

/// Checks the seen-state release and browser session before a host parses its read arguments.
pub fn require_seen_state(state: &LibraryState, caller: &Caller) -> Result<(), FeedError> {
    if !state.settings().released.contains(SEEN_STATE_SURFACE) {
        return Err(FeedError::SeenStateUnsupported);
    }
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        let web = Url::parse(&state.settings().web_base).ok();
        let host = web.as_ref().map_or("this host", |url| {
            &url[Position::BeforeHost..Position::AfterPort]
        });
        return Err(FeedError::BrowserOnly(lorebay_http::browser_only_detail(
            host,
        )));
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
    let mut filters = read.filters()?;
    state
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
                    let ids = resolve_space_slugs(&access, spaces).await?;
                    access.spaces(&filters, OPERATION, Some(&ids)).await?
                }
                _ => access.spaces(&filters, OPERATION, None).await?,
            };
            spaces.sort_unstable_by_key(|space| space.identity.id);
            if filters.space.is_some() {
                filters.space = spaces.first().map(|space| space.identity.id.to_string());
            }
            Reader {
                access,
                now: state.read_time(),
                person: require_stored_id(caller.person_id())?,
                spaces: &spaces,
                filters: &filters,
            }
            .read(handle, read)
            .await
        })
        .await
}

async fn resolve_space_slugs(
    access: &FeedAccess<'_>,
    slugs: &[String],
) -> Result<HashSet<Uuid>, FeedError> {
    let slugs = slugs.iter().cloned().collect::<BTreeSet<_>>();
    let slugs = slugs.into_iter().collect::<Vec<_>>();
    let repo = SpaceSlugRepository::builder().connection(access.tx).build();
    let mut ids = HashSet::new();
    for chunk in slugs.chunks(BATCH as usize) {
        let rows = repo.by_slugs(&access.caller.tenant_id, chunk).await?;
        if rows.len() != chunk.len() {
            return Err(FeedError::NotFound);
        }
        ids.extend(rows.into_iter().map(|row| row.space_id));
    }
    Ok(ids)
}

struct Reader<'a> {
    access: FeedAccess<'a>,
    now: DateTime<Utc>,
    person: Uuid,
    spaces: &'a [FeedSpace],
    filters: &'a FeedFilters,
}

#[derive(sea_orm::FromQueryResult)]
struct RecentChange {
    change_id: Uuid,
    resolved_id: Uuid,
    event_time: DateTimeWithTimeZone,
    kind: String,
    subkind: String,
    object_kind: String,
    object_id: Uuid,
    task_key: Uuid,
    unseen: bool,
    #[sea_orm(nested)]
    access: ChangeAccess,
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
enum Scan {
    History,
    RecentCards,
    SinceJoin,
    Unseen,
}

impl Reader<'_> {
    async fn read(
        &self,
        handle: OperationHandle<'_>,
        read: SeenRead,
    ) -> Result<SeenState, FeedError> {
        match read {
            SeenRead::UnseenCards {
                mutes,
                limit,
                cursor,
                ..
            } => self.unseen_cards(mutes, limit, cursor).await,
            SeenRead::CardStates { mutes, .. } => self.card_states(mutes).await,
            SeenRead::Counts { spaces, bars, .. } => {
                self.counts(spaces.is_empty(), bars.unwrap_or(5)).await
            }
            SeenRead::Halos { ids } => self.halos(ids).await,
            SeenRead::LiveView {
                task: Some(task), ..
            } => self.live_view(handle, &task).await,
            SeenRead::LiveView { .. } => Err(FeedError::NotFound),
            SeenRead::ChangedSpaces {
                spaces,
                limit,
                cursor,
            } => self.changed_spaces(&spaces, limit, cursor).await,
        }
    }

    fn change_query(
        &self,
        space: &FeedSpace,
        cards: Option<&[Uuid]>,
        extra: Cond,
        mode: Scan,
    ) -> Option<Select<change::Entity>> {
        let mut query = readable_changes(self.access.tenant, cards, self.filters, from_ref(space))
            .filter(C::SpaceId.eq(space.identity.id))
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
            ])
            .expr_as(task_key(), "task_key")
            .expr_as(resolved_card(), "resolved_id");
        if matches!(mode, Scan::Unseen | Scan::RecentCards) {
            query = query.filter(C::EventTime.gte((self.now - HORIZON).fixed_offset()));
        }
        let joined = || space.joined_at.map(|joined| joined.with_timezone(&Utc));
        let flag = match mode {
            Scan::Unseen => {
                query = query.filter(unseen(self.person, joined()?));
                Expr::val(true)
            }
            Scan::RecentCards => Expr::case(unseen(self.person, joined()?), true)
                .finally(false)
                .into(),
            Scan::SinceJoin => {
                query = query.filter(since_join(self.person, joined()?));
                Expr::val(false)
            }
            Scan::History => Expr::val(false),
        };
        Some(query.expr_as(flag, "unseen"))
    }

    async fn scan(
        &self,
        space: &FeedSpace,
        (cards, extra, mode): (Option<&[Uuid]>, Cond, Scan),
        (ascending, probe): (bool, bool),
        mut visit: impl FnMut(RecentChange) -> bool,
    ) -> Result<(), FeedError> {
        let Some(query) = self.change_query(space, cards, extra, mode) else {
            return Ok(());
        };
        let order = if ascending { Order::Asc } else { Order::Desc };
        let query = query
            .order_by(C::EventTime, order.clone())
            .order_by(C::ChangeId, order);
        let mut size = if probe { 1 } else { BATCH };
        let mut after = None;
        loop {
            let mut query = query.clone().limit(size);
            if let Some((at, id)) = after {
                let key = Expr::tuple([col(C::EventTime), col(C::ChangeId)]);
                let bound = Expr::tuple([Expr::val(at), Expr::val(id)]);
                query = query.filter(if ascending {
                    key.gt(bound)
                } else {
                    key.lt(bound)
                });
            }
            let rows = query
                .into_model::<RecentChange>()
                .all(self.access.tx)
                .await?;
            after = rows
                .last()
                .filter(|_| rows.len() == size as usize)
                .map(|row| (row.event_time, row.change_id));
            let allowed = allowed_records(&self.access, rows.iter().map(|row| &row.access)).await?;
            for row in rows.into_iter().filter(|row| row.access.readable(&allowed)) {
                if !visit(row) {
                    return Ok(());
                }
            }
            if after.is_none() {
                return Ok(());
            }
            size = BATCH;
        }
    }

    async fn first_change(
        &self,
        space: &FeedSpace,
        extra: Cond,
        mode: Scan,
        ascending: bool,
    ) -> Result<Option<DateTime<Utc>>, FeedError> {
        let mut found = None;
        self.scan(space, (None, extra, mode), (ascending, true), |row| {
            found = Some(row.event_time.with_timezone(&Utc));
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
        self.scan(
            space,
            (ids, Cond::all(), Scan::RecentCards),
            (false, false),
            |row| {
                let at = row.event_time.with_timezone(&Utc);
                let window = windows
                    .entry(row.resolved_id)
                    .or_insert_with(|| CardWindow {
                        first: at,
                        last: at,
                        unseen: false,
                        changes: Vec::new(),
                    });
                window.first = at;
                window.unseen |= row.unseen;
                if row.unseen && ids.is_some() {
                    window.changes.push(row.change_id);
                }
                true
            },
        )
        .await?;
        Ok(windows)
    }

    async fn position(
        &self,
        kind: ReadKind,
        target: Option<Uuid>,
        mutes: SeenMutes,
    ) -> Result<AsOf, FeedError> {
        AsOf::read(
            &self.access,
            (self.now, self.person),
            (kind, self.filters.clone(), target, mutes),
        )
        .await
    }

    async fn unseen_cards(
        &self,
        mutes: SeenMutes,
        limit: Option<usize>,
        cursor: Option<String>,
    ) -> Result<SeenState, FeedError> {
        let mut token = self.position(ReadKind::UnseenCards, None, mutes).await?;
        let default = if self.filters.space.is_none() { 50 } else { 25 };
        let page = FeedPosition {
            limit,
            cursor,
            ..Default::default()
        }
        .page(
            self.access.caller,
            "unseen_cards",
            &(self.filters, mutes),
            default,
        )?;
        let include_more = page.boundary.is_none() && self.filters.space.is_none();
        let limit = page.limit;
        let (mut ranked, mut totals) = self.rank_unseen(&page, include_more).await?;
        let next_cursor = if ranked.len() > limit {
            ranked.pop_first();
            ranked.first_key_value().map(|(&key, _)| page.cursor(key))
        } else {
            None
        };
        let items = ranked
            .into_iter()
            .rev()
            .map(|((_, id), (space, first, last))| {
                token.cards.push((id, first, last));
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
        Ok(SeenState::UnseenCards {
            items,
            next_cursor,
            more,
            muted: MuteCounts::default(),
            as_of: token.seal(&self.access)?,
        })
    }

    async fn rank_unseen(
        &self,
        page: &FeedPageRequest,
        include_more: bool,
    ) -> Result<(RankedCards, BTreeMap<Uuid, usize>), FeedError> {
        let mut ranked = BTreeMap::new();
        let mut totals = BTreeMap::<Uuid, usize>::new();
        for space in self.spaces {
            for (
                id,
                CardWindow {
                    first,
                    last,
                    unseen,
                    ..
                },
            ) in self.card_windows(space, None).await?
            {
                let key = (last.timestamp_millis(), id);
                if !unseen || page.boundary.is_some_and(|bound| key >= bound) {
                    continue;
                }
                if include_more {
                    *totals.entry(space.identity.id).or_default() += 1;
                }
                ranked.insert(key, (space.identity.id, first, last));
                if ranked.len() > page.limit + 1 {
                    ranked.pop_first();
                }
            }
        }
        Ok((ranked, totals))
    }

    async fn card_states(&self, mutes: SeenMutes) -> Result<SeenState, FeedError> {
        let mut token = self.position(ReadKind::CardStates, None, mutes).await?;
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
                for &alias in &requested[&id].aliases {
                    token.cards.push((alias, window.first, window.last));
                    items.push(CardState {
                        id: alias,
                        unseen: window.unseen,
                        unseen_changes: window.changes.clone(),
                    });
                }
            }
        }
        items.sort_unstable_by_key(|item| item.id);
        token.cards.sort_unstable_by_key(|span| span.0);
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
        let mut span: Option<(DateTime<Utc>, DateTime<Utc>)> = None;
        let aliases = card_aliases(&self.access, space.identity.id, id).await?;
        for card in once(id).chain(aliases) {
            let part = || Cond::all().add(C::CardId.eq(card));
            let Some(first) = self
                .first_change(space, part(), Scan::History, true)
                .await?
            else {
                continue;
            };
            let last = self
                .first_change(space, part(), Scan::History, false)
                .await?
                .unwrap_or(first);
            span = Some(span.map_or((first, last), |(lo, hi)| (min(lo, first), max(hi, last))));
        }
        Ok(span.map(|(first, last)| CardWindow {
            first,
            last,
            unseen: false,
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
            let mut counts = empty_counts();
            self.scan(
                space,
                (None, Cond::all(), Scan::Unseen),
                (false, false),
                |row| {
                    *counts.entry(row.kind).or_default() += 1;
                    true
                },
            )
            .await?;
            let count = counts.values().sum();
            if single || count > 0 {
                for (kind, count) in &counts {
                    *by_kind.entry(kind.clone()).or_default() += count;
                }
                let subject = if single {
                    CountSubject::Goal { goal: None }
                } else {
                    CountSubject::Space {
                        space: space.identity.id,
                    }
                };
                bars.push(CountBar {
                    subject,
                    count,
                    by_kind: counts,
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

    async fn current_goals(&self) -> Result<Option<Uuid>, FeedError> {
        let mut latest = None;
        for space in self.spaces {
            if let Some(joined_at) = space.joined_at {
                if self
                    .first_change(space, Cond::all(), Scan::SinceJoin, false)
                    .await?
                    .is_some()
                {
                    return Ok(None);
                }
                latest = max(latest, Some((joined_at, space.identity.id)));
            }
        }
        Ok(latest.map(|(_, id)| id))
    }

    async fn changed_spaces(
        &self,
        ids: &[Uuid],
        limit: Option<usize>,
        cursor: Option<String>,
    ) -> Result<SeenState, FeedError> {
        let page = FeedPosition {
            limit,
            cursor,
            ..Default::default()
        }
        .page(self.access.caller, "changed_spaces", &(), 25)?;
        let mut before = page.boundary.map(|(_, id)| id);
        let membership = self.access.membership_filter()?;
        let size = (page.limit + 1) as u64;
        let mut items = Vec::<ChangedSpace>::new();
        loop {
            let mut condition = Cond::all().add(membership.clone());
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
                let Some(space) = self
                    .access
                    .readable_space(row, self.filters, OPERATION)
                    .await?
                else {
                    continue;
                };
                if self
                    .first_change(&space, Cond::all(), Scan::Unseen, false)
                    .await?
                    .is_none()
                {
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
        let (mut tasks, mut objects) = (HashSet::new(), HashSet::new());
        for id in ids {
            if let Ok(id) = Uuid::parse_str(&id) {
                objects.insert(id);
            } else if let Some(id) = decode_task_id(&id) {
                tasks.insert(id);
            } else {
                return Err(FeedError::Invalid("ids", "Give public object IDs."));
            }
        }
        let filter = Cond::any()
            .add(C::ObjectKind.ne("task").and(C::ObjectId.is_in(objects)))
            .add(C::ObjectKind.eq("task").and(task_key().is_in(tasks)));
        let mut counts = Counts::new();
        for space in self.spaces {
            self.scan(
                space,
                (None, filter.clone(), Scan::Unseen),
                (false, false),
                |row| {
                    *counts.entry(row.public_id()).or_default() += 1;
                    true
                },
            )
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
    ) -> Result<SeenState, FeedError> {
        let space = self.spaces.first().ok_or(FeedError::NotFound)?;
        let space_id = space.identity.id;
        let task_id = self.live_task(handle, space_id, key).await?;
        let token = self
            .position(ReadKind::LiveView, Some(task_id), SeenMutes::Apply)
            .await?;
        let last_looked_at = if space.joined_at.is_some() {
            last_look::Entity::find_by_id((self.access.tenant, self.person, task_id))
                .filter(last_look::Column::SpaceId.eq(space_id))
                .filter(last_look::Column::LookedAt.gte((self.now - HORIZON).fixed_offset()))
                .one(self.access.tx)
                .await?
                .map(|row| wire_time(row.looked_at.with_timezone(&Utc)))
        } else {
            None
        };
        let mut objects = BTreeSet::new();
        let mut by_subkind = Counts::new();
        self.scan(
            space,
            (None, Cond::all().add(C::TaskId.eq(task_id)), Scan::Unseen),
            (false, false),
            |row| {
                if objects.len() < 1_000 {
                    objects.insert(row.public_id());
                }
                *by_subkind.entry(row.subkind).or_default() += 1;
                true
            },
        )
        .await?;
        Ok(SeenState::LiveView {
            last_looked_at,
            total: by_subkind.values().sum(),
            by_subkind,
            objects: objects.into_iter().collect(),
            as_of: token.seal(&self.access)?,
        })
    }
    async fn live_task(
        &self,
        handle: OperationHandle<'_>,
        space_id: Uuid,
        key: &str,
    ) -> Result<Uuid, FeedError> {
        let task = task_in_space(handle, self.access.caller, &space_id.to_string(), key)
            .await
            .map_err(task_error)?;
        let key = encode_task_id(task.random_id);
        let scopes = [
            Scope {
                kind: ScopeKind::Tenant,
                id: self.access.tenant,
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
            self.access.tx,
            self.access.state,
            self.access.caller,
            CallTarget::Object(TargetKind::Task, &key),
            "get_task",
        )
        .await?
            || covering_tombstones(self.access.tx, &scopes)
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

type RankedCards = BTreeMap<FeedKey, (Uuid, DateTime<Utc>, DateTime<Utc>)>;

struct CardWindow {
    first: DateTime<Utc>,
    last: DateTime<Utc>,
    unseen: bool,
    changes: Vec<Uuid>,
}

fn empty_counts() -> Counts {
    CHANGE_KINDS
        .into_iter()
        .map(|kind| (kind.to_owned(), 0))
        .collect()
}
