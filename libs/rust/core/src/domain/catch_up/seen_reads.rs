use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_storage::{ScopeKind, non_removal_tombstones};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Cond, Expr, ExprTrait};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::as_of::{AsOf, ReadKind};
use super::feed::{
    CHANGE_KINDS, FeedError, FeedFilters, FeedKey, FeedPageRequest, FeedPosition, wire_time,
};
use super::feed_query::{
    BATCH, ChangeAccess, FeedAccess, FeedSpace, allowed_records, col, feed_spaces, rank_cards,
    readable_changes, requested_cards, resolved_card, since_join, task_key, unseen,
};
use crate::domain::{
    space_access::read_operation_allowed, stored::require_stored_id, tasks::task_in_space,
};
use crate::entity::{indexed_change::Column as C, last_look, space_task};
use crate::{
    ActorChannel, CallTarget, Caller, LibraryState, OperationHandle, TargetKind, TaskAccessError,
    TaskError, decode_task_id, encode_task_id,
};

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
        more: Vec<SpaceCount>,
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
        #[schema(value_type = Option<String>, format = "uuid")]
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

/// Reads a web-session person's seen state within their current space and record access.
pub async fn get_since_you_looked(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    read: SeenRead,
) -> Result<SeenState, FeedError> {
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Err(FeedError::BrowserOnly);
    }
    let mut filters = read.filters()?;
    state
        .run_server_read(async |handle| {
            let now = state.read_time();
            let (access, _, mut spaces) =
                feed_spaces(handle, state, caller, namespace, (&filters, OPERATION)).await?;
            if filters.space.is_some() {
                filters.space = spaces.first().map(|space| space.identity.id.to_string());
            }
            spaces.sort_unstable_by_key(|space| space.identity.id);
            let reader = Reader {
                access,
                now,
                person: require_stored_id(caller.person_id())?,
                spaces: &spaces,
                filters: &filters,
            };
            match read {
                SeenRead::UnseenCards {
                    mutes,
                    limit,
                    cursor,
                    ..
                } => reader.unseen_cards(mutes, limit, cursor).await,
                SeenRead::CardStates { mutes, .. } => reader.card_states(mutes).await,
                SeenRead::Counts { spaces, bars, .. } => {
                    reader.counts(&spaces, bars.unwrap_or(5)).await
                }
                SeenRead::ChangedSpaces {
                    spaces,
                    limit,
                    cursor,
                } => reader.changed_spaces(&spaces, limit, cursor).await,
                SeenRead::Halos { ids } => reader.halos(ids).await,
                SeenRead::LiveView {
                    task: Some(task), ..
                } => reader.live_view(handle, &task).await,
                SeenRead::LiveView { .. } => Err(FeedError::NotFound),
            }
        })
        .await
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

impl Reader<'_> {
    async fn scan(
        &self,
        space: &FeedSpace,
        (cards, extra, only_unseen): (Option<&[Uuid]>, Cond, bool),
        mut visit: impl FnMut(RecentChange) -> bool,
    ) -> Result<(), FeedError> {
        let Some(joined_at) = space.joined_at else {
            return Ok(());
        };
        let unseen = unseen(self.person, joined_at.with_timezone(&Utc));
        let query = readable_changes(self.access.tenant, cards, self.filters, from_ref(space))
            .filter(C::SpaceId.eq(space.identity.id))
            .filter(C::EventTime.gte((self.now - HORIZON).fixed_offset()))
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
            .expr_as(resolved_card(), "resolved_id")
            .expr_as(Expr::case(unseen.clone(), true).finally(false), "unseen")
            .order_by_desc(C::EventTime)
            .order_by_desc(C::ChangeId)
            .limit(BATCH);
        let query = if only_unseen {
            query.filter(unseen)
        } else {
            query
        };
        let mut after = None;
        loop {
            let mut query = query.clone();
            if let Some((at, id)) = after {
                query = query.filter(
                    Expr::tuple([col(C::EventTime), col(C::ChangeId)])
                        .lt(Expr::tuple([Expr::val(at), Expr::val(id)])),
                );
            }
            let rows = query
                .into_model::<RecentChange>()
                .all(self.access.tx)
                .await?;
            after = rows
                .last()
                .filter(|_| rows.len() == BATCH as usize)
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
        }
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
        self.scan(space, (ids, Cond::all(), false), |row| {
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
        })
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
        let (boundary, limit) = (page.boundary, page.limit);
        let (mut ranked, mut totals) = self.rank_unseen(&page).await?;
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
                *totals.entry(space).or_default() -= 1;
                UnseenCard {
                    id,
                    newest_at: wire_time(last),
                }
            })
            .collect();
        let more = totals
            .into_iter()
            .filter(|(_, count)| *count > 0 && boundary.is_none() && self.filters.space.is_none())
            .map(|(id, count)| SpaceCount { id, count })
            .collect();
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
                *totals.entry(space.identity.id).or_default() += 1;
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
        let ids = requested.keys().copied().collect::<Vec<_>>();
        let mut items = Vec::new();
        for space in self.spaces {
            let windows = self.card_windows(space, Some(&ids)).await?;
            let old = ids
                .iter()
                .copied()
                .filter(|id| !windows.contains_key(id))
                .collect::<Vec<_>>();
            let old = rank_cards(&self.access, space, &old, self.filters).await?;
            for id in windows
                .keys()
                .copied()
                .chain(old.into_iter().map(|(_, id)| id))
            {
                let window = windows.get(&id);
                for &alias in &requested[&id] {
                    token
                        .cards
                        .extend(window.map(|window| (alias, window.first, window.last)));
                    items.push(CardState {
                        id: alias,
                        unseen: window.is_some_and(|window| window.unseen),
                        unseen_changes: window
                            .map(|window| window.changes.clone())
                            .unwrap_or_default(),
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

    async fn counts(&self, slugs: &[String], limit: usize) -> Result<SeenState, FeedError> {
        let mut bars = Vec::new();
        let mut by_kind = empty_counts();
        let mut current_goals = None;
        for space in self
            .spaces
            .iter()
            .filter(|space| slugs.is_empty() || slugs.contains(&space.identity.slug))
        {
            let id = space.identity.id;
            let single = self.filters.space.is_some();
            let mut counts = empty_counts();
            let mut ever_unseen = false;
            let eligible = space.joined_at.map_or_else(Cond::all, |joined| {
                since_join(self.person, joined.with_timezone(&Utc))
            });
            self.scan(space, (None, eligible, !single), |row| {
                ever_unseen = true;
                if row.unseen {
                    *counts.entry(row.kind).or_default() += 1;
                }
                true
            })
            .await?;
            let count = counts.values().sum();
            if single && !ever_unseen && space.joined_at.is_some() {
                current_goals = Some(id);
            }
            if single || count > 0 {
                for (kind, count) in &counts {
                    *by_kind.entry(kind.clone()).or_default() += count;
                }
                let subject = if single {
                    CountSubject::Goal { goal: None }
                } else {
                    CountSubject::Space { space: id }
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
        Ok(SeenState::Counts {
            total: by_kind.values().sum(),
            by_kind,
            bars,
            current_goals,
        })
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
        let mut items = Vec::new();
        let mut next_cursor = None;
        for space in self.spaces.iter().rev() {
            let id = space.identity.id;
            if page.boundary.is_some_and(|(_, bound)| id >= bound)
                || (!ids.is_empty() && !ids.contains(&id))
            {
                continue;
            }
            let mut changed = false;
            self.scan(space, (None, Cond::all(), true), |_| {
                changed = true;
                false
            })
            .await?;
            if !changed {
                continue;
            }
            if ids.is_empty() && items.len() == page.limit {
                next_cursor = items
                    .last()
                    .map(|item: &ChangedSpace| page.cursor((0, item.id)));
                break;
            }
            items.push(ChangedSpace { id });
        }
        Ok(SeenState::ChangedSpaces { items, next_cursor })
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
            self.scan(space, (None, filter.clone(), true), |row| {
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
            (None, Cond::all().add(C::TaskId.eq(task_id)), true),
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
        let tombstone = [
            (ScopeKind::Tenant, self.access.tenant),
            (ScopeKind::Space, space_id),
            (ScopeKind::Record, task.id),
        ]
        .into_iter()
        .fold(Cond::all(), |query, (scope, id)| {
            query.add(Expr::exists(non_removal_tombstones(scope, Expr::val(id))).not())
        });
        if !read_operation_allowed(
            self.access.tx,
            self.access.state,
            self.access.caller,
            CallTarget::Object(TargetKind::Task, &key),
            "get_task",
        )
        .await?
            || space_task::Entity::find_by_id(task.id)
                .filter(tombstone)
                .one(self.access.tx)
                .await?
                .is_none()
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
