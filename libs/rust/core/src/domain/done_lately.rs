use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use lorebay_storage::{ScopeKind, non_removal_tombstones};
use sea_orm::sea_query::{Alias, CaseStatement, Expr, Query};
use sea_orm::{
    ColumnTrait, Condition, DatabaseTransaction, EntityTrait, JoinType, QueryFilter, QuerySelect,
    RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::latest_results::open_spaces;
use super::space_access::{
    READ_ROLES, SpaceAccessError, check_active_person, check_space, read_operation_allowed,
};
use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{space_goal as goal, space_task, space_task_result as result};
use crate::operation::OperationAccess;
use crate::repository::SpaceRepository;
use crate::{AgentFileError, CallTarget, Caller, LibraryState, OperationHandle, SpaceIdentity};

const WEEKS: i32 = 8;

/// Accepted results per week, one series per space, over the last eight weeks starting Monday.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DoneLately {
    /// The space asked for; `None` when the figure is the reader's own.
    pub space: Option<SpaceIdentity>,
    pub time_zone: String,
    pub start: i64,
    pub end: i64,
    pub series: Vec<DoneLatelySeries>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DoneLatelySeries {
    pub space: SpaceIdentity,
    /// Oldest first; the last week is the current one.
    pub weeks: Vec<DoneLatelyWeek>,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DoneLatelyWeek {
    pub start: i64,
    pub accepted: u64,
}

/// The space a figure or list is asked for, by each name the caller sent; empty for none.
#[derive(Clone, Copy, Debug, Default)]
pub struct NamedSpace<'a> {
    /// A space's slug or ID.
    pub slug_or_id: Option<&'a str>,
    /// A space's ID, never read as a slug.
    pub id: Option<&'a str>,
}

/// Which results the reader's own figure counts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DoneLatelyGoals {
    /// Every one in the spaces the reader joined, whoever made it.
    All,
    /// Those on the reader's goals or made by their agents.
    #[default]
    Mine,
}

/// Counts a person's accepted results, or a space's; `goals` is ignored for a space.
///
/// A space the caller may not read, and two names for different spaces, are refused.
/// `time_zone` is the reader's IANA zone; an unknown or missing one reads as UTC.
pub async fn read_done_lately(
    state: &LibraryState,
    caller: &Caller,
    named: NamedSpace<'_>,
    (goals, time_zone): (DoneLatelyGoals, Option<&str>),
) -> Result<DoneLately, AgentFileError> {
    caller.person()?;
    let zone = time_zone
        .and_then(|name| TimeZone::get(name).ok().map(|zone| (name, zone)))
        .unwrap_or(("UTC", TimeZone::UTC));
    state
        .run_read(caller, "get_figure", CallTarget::None, async |handle| {
            let (identity, spaces) =
                asked_spaces(state, handle, caller, (named, "get_figure")).await?;
            let now = state.now_millis()?;
            count(handle, caller, (identity, spaces, goals), (now, &zone)).await
        })
        .await
}

/// The space named and that one alone; with none named, every open space the reader joined.
pub(super) async fn asked_spaces(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (named, operation): (NamedSpace<'_>, &'static str),
) -> Result<(Option<SpaceIdentity>, HashMap<Uuid, SpaceIdentity>), AgentFileError> {
    if named.slug_or_id.is_none() && named.id.is_none() {
        let spaces = open_spaces(state, handle, caller, operation).await?;
        return Ok((None, spaces));
    }
    check_active_person(handle, caller).await?;
    let identity = one_space(state, handle, caller, (named, operation)).await?;
    let spaces = HashMap::from([(require_stored_id(&identity.id)?, identity.clone())]);
    Ok((Some(identity), spaces))
}

/// The one space the names agree on, each one allowed before any two are compared.
async fn one_space(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (named, operation): (NamedSpace<'_>, &'static str),
) -> Result<SpaceIdentity, AgentFileError> {
    let by_name = match named.slug_or_id {
        Some(space) => Some(allowed_space(state, handle, caller, (space, operation)).await?),
        None => None,
    };
    let by_id = match named.id {
        Some(id) => {
            let spaces = SpaceRepository::builder()
                .connection(handle.transaction())
                .build();
            // `check_space` would read an unknown ID as a slug.
            spaces
                .live_by_id(id)
                .await?
                .filter(|space| Some(space.tenant_id) == stored_id(&caller.tenant_id))
                .ok_or(SpaceAccessError::NotFound)?;
            Some(allowed_space(state, handle, caller, (id, operation)).await?)
        }
        None => None,
    };
    match (by_name, by_id) {
        (Some(name), Some(id)) if name.id != id.id => {
            Err(AgentFileError::InvalidFilter("space_id"))
        }
        (name, id) => name.or(id).ok_or(AgentFileError::NotFound),
    }
}

/// A space the caller reads and the host's policy allows; any other answers as not found.
async fn allowed_space(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (space, operation): (&str, &'static str),
) -> Result<SpaceIdentity, AgentFileError> {
    let tx = handle.transaction();
    let found = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    let id = found.space.id.to_string();
    let target = CallTarget::Space(&id);
    if !read_operation_allowed(tx, state, caller, target, operation).await? {
        return Err(SpaceAccessError::NotFound.into());
    }
    Ok(found.identity(handle).await?)
}

async fn count(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (space, spaces, goals): (
        Option<SpaceIdentity>,
        HashMap<Uuid, SpaceIdentity>,
        DoneLatelyGoals,
    ),
    (now, (name, zone)): (i64, &(&str, TimeZone)),
) -> Result<DoneLately, AgentFileError> {
    let weeks = week_starts(now, zone)?;
    let starts: Vec<_> = weeks.iter().map(|(_, start)| *start).collect();
    let owner = match (&space, goals) {
        (None, DoneLatelyGoals::Mine) => Some(require_stored_id(caller.person_id())?),
        _ => None,
    };
    let tenant = require_stored_id(&caller.tenant_id)?;
    let rows = accepted(handle.transaction(), (tenant, owner), &spaces, &starts).await?;
    let mut counts: BTreeMap<Uuid, Vec<u64>> = BTreeMap::new();
    for (space_id, week, total) in rows {
        let week = usize::try_from(week).map_err(anyhow::Error::from)?;
        let series = counts
            .entry(space_id)
            .or_insert_with(|| vec![0; starts.len()]);
        if let Some(count) = series.get_mut(week) {
            *count += u64::try_from(total).map_err(anyhow::Error::from)?;
        }
    }
    if let Some(identity) = &space {
        let id = require_stored_id(&identity.id)?;
        counts.entry(id).or_insert_with(|| vec![0; starts.len()]);
    }
    let series = counts
        .into_iter()
        .filter_map(|(id, counts)| {
            let weeks = starts
                .iter()
                .zip(counts)
                .map(|(start, accepted)| DoneLatelyWeek {
                    start: *start,
                    accepted,
                })
                .collect();
            Some(DoneLatelySeries {
                space: spaces.get(&id)?.clone(),
                weeks,
            })
        })
        .collect();
    Ok(DoneLately {
        space,
        time_zone: (*name).to_owned(),
        start: starts[0],
        end: now,
        series,
    })
}

/// The last eight Mondays, oldest first, each with the instant its day starts.
fn week_starts(now: i64, zone: &TimeZone) -> Result<Vec<(Date, i64)>, AgentFileError> {
    let today = Timestamp::from_millisecond(now)
        .map_err(anyhow::Error::from)?
        .to_zoned_datetime(zone.clone())
        .date();
    let since_monday = i32::from(today.weekday().to_monday_zero_offset());
    (0..WEEKS)
        .rev()
        .map(|back| {
            let monday = today
                .checked_sub((since_monday + 7 * back).days())
                .map_err(anyhow::Error::from)?;
            let start = monday
                .to_zoned_datetime(zone.clone())
                .map_err(anyhow::Error::from)?
                .timestamp()
                .as_millisecond();
            Ok((monday, start))
        })
        .collect()
}

/// Accepted results since the first week, counted by space and week, each result once.
async fn accepted(
    tx: &DatabaseTransaction,
    (tenant, owner): (Uuid, Option<Uuid>),
    spaces: &HashMap<Uuid, SpaceIdentity>,
    starts: &[i64],
) -> Result<Vec<(Uuid, i64, i64)>, AgentFileError> {
    let changed = result::Column::ReviewChangedAt;
    let mut week = CaseStatement::new();
    for (index, start) in (0_i64..)
        .zip(starts)
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        week = week.case(changed.gte(stored_time(*start)?), index);
    }
    let since = starts.first().copied().unwrap_or_default();
    let mut query = result::Entity::find()
        .select_only()
        .column(space_task::Column::SpaceId)
        .column_as(Into::<Expr>::into(week.finally(0_i64)), "week")
        .column_as(result::Column::Id.count(), "total")
        .join(JoinType::InnerJoin, result::Relation::SpaceTask.def())
        .filter(result::Column::TenantId.eq(tenant))
        .filter(space_task::Column::TenantId.eq(tenant))
        .filter(space_task::Column::SpaceId.is_in(spaces.keys().copied()))
        .filter(result::Column::ReviewState.eq("accepted"))
        .filter(changed.gte(stored_time(since)?))
        .filter(Expr::not_exists(non_removal_tombstones(
            ScopeKind::Record,
            Expr::col((space_task::Entity, space_task::Column::Id)),
        )));
    if let Some(person) = owner {
        let goals = Query::select()
            .column(goal::Column::Id)
            .from(goal::Entity)
            .and_where(goal::Column::TenantId.eq(tenant))
            .and_where(goal::Column::OwnerPersonId.eq(person))
            .and_where(Expr::not_exists(non_removal_tombstones(
                ScopeKind::Record,
                Expr::col((goal::Entity, goal::Column::Id)),
            )))
            .to_owned();
        query = query.filter(
            Condition::any()
                .add(result::Column::PersonId.eq(person))
                .add(space_task::Column::GoalId.in_subquery(goals)),
        );
    }
    Ok(query
        .group_by(space_task::Column::SpaceId)
        .group_by(Expr::col(Alias::new("week")))
        .into_tuple()
        .all(tx)
        .await?)
}
