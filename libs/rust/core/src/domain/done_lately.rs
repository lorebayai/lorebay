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
use super::space_access::{READ_ROLES, check_active_person, check_space};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{space_goal as goal, space_task, space_task_result as result};
use crate::operation::OperationAccess;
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

/// Counts a person's accepted results, those on their goals or made by their agents, or a space's.
///
/// `space` holds each way the caller named one space, and is empty for the reader's own figure.
/// `time_zone` is the reader's IANA zone; an unknown or missing one reads as UTC.
pub async fn read_done_lately(
    state: &LibraryState,
    caller: &Caller,
    space: &[&str],
    time_zone: Option<&str>,
) -> Result<DoneLately, AgentFileError> {
    caller.person()?;
    let zone = time_zone
        .and_then(|name| TimeZone::get(name).ok().map(|zone| (name, zone)))
        .unwrap_or(("UTC", TimeZone::UTC));
    let first = space.first().copied();
    let target = first.map_or(CallTarget::None, CallTarget::Space);
    state
        .run_read(caller, "get_figure", target, async |handle| {
            let (identity, spaces) = match first {
                Some(_) => {
                    check_active_person(handle, caller).await?;
                    let identity = one_space(handle, caller, space).await?;
                    let id = require_stored_id(&identity.id)?;
                    let spaces = HashMap::from([(id, identity.clone())]);
                    (Some(identity), spaces)
                }
                None => (
                    None,
                    open_spaces(state, handle, caller, "get_figure").await?,
                ),
            };
            let now = state.now_millis()?;
            count(handle, caller, (identity, spaces), (now, &zone)).await
        })
        .await
}

/// The one space every reference names, each looked up among those the caller reads.
async fn one_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    references: &[&str],
) -> Result<SpaceIdentity, AgentFileError> {
    let mut found: Option<SpaceIdentity> = None;
    for reference in references {
        let access = OperationAccess::Read(handle);
        let identity = check_space(access, caller, reference, READ_ROLES)
            .await?
            .identity(handle.transaction())
            .await?;
        if found.as_ref().is_some_and(|other| other.id != identity.id) {
            return Err(AgentFileError::InvalidFilter("space_id"));
        }
        found = Some(identity);
    }
    found.ok_or(AgentFileError::NotFound)
}

async fn count(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (space, spaces): (Option<SpaceIdentity>, HashMap<Uuid, SpaceIdentity>),
    (now, (name, zone)): (i64, &(&str, TimeZone)),
) -> Result<DoneLately, AgentFileError> {
    let weeks = week_starts(now, zone)?;
    let starts: Vec<_> = weeks.iter().map(|(_, start)| *start).collect();
    let owner = match space {
        Some(_) => None,
        None => Some(require_stored_id(caller.person_id())?),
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
