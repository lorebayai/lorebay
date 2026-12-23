use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use sea_orm::sea_query::Query;
use sea_orm::{
    ColumnTrait, Condition, DatabaseTransaction, EntityTrait, JoinType, QueryFilter, QuerySelect,
    RelationTrait, prelude::DateTimeWithTimeZone,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::latest_results::open_spaces;
use super::space_access::{READ_ROLES, check_space};
use crate::domain::stored::{require_stored_id, stored_time, wire_time};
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
/// `time_zone` is the reader's IANA zone; an unknown or missing one reads as UTC.
pub async fn read_done_lately(
    state: &LibraryState,
    caller: &Caller,
    space: Option<&str>,
    time_zone: Option<&str>,
) -> Result<DoneLately, AgentFileError> {
    caller.person()?;
    let zone = time_zone
        .and_then(|name| TimeZone::get(name).ok().map(|zone| (name, zone)))
        .unwrap_or(("UTC", TimeZone::UTC));
    let target = space.map_or(CallTarget::None, CallTarget::Space);
    state
        .run_read(caller, "get_figure", target, async |handle| {
            let (identity, spaces) = match space {
                Some(space) => {
                    let access = OperationAccess::Read(handle);
                    let found = check_space(access, caller, space, READ_ROLES).await?;
                    let identity = found.identity(handle.transaction()).await?;
                    let spaces = HashMap::from([(found.space.id, identity.clone())]);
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
        None => Some((
            require_stored_id(&caller.tenant_id)?,
            require_stored_id(caller.person_id())?,
        )),
    };
    let rows = accepted(handle.transaction(), &spaces, owner, starts[0]).await?;
    let mut counts: BTreeMap<Uuid, Vec<u64>> = BTreeMap::new();
    for (space_id, at) in rows {
        let week = starts.partition_point(|start| *start <= at);
        if let Some(index) = week.checked_sub(1) {
            counts
                .entry(space_id)
                .or_insert_with(|| vec![0; starts.len()])[index] += 1;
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

/// The space and acceptance time of each accepted result since `since`, each result once.
async fn accepted(
    tx: &DatabaseTransaction,
    spaces: &HashMap<Uuid, SpaceIdentity>,
    owner: Option<(Uuid, Uuid)>,
    since: i64,
) -> Result<Vec<(Uuid, i64)>, AgentFileError> {
    let mut query = result::Entity::find()
        .select_only()
        .column(space_task::Column::SpaceId)
        .column(result::Column::ReviewChangedAt)
        .join(JoinType::InnerJoin, result::Relation::SpaceTask.def())
        .filter(space_task::Column::SpaceId.is_in(spaces.keys().copied()))
        .filter(result::Column::ReviewState.eq("accepted"))
        .filter(result::Column::ReviewChangedAt.gte(stored_time(since)?));
    if let Some((tenant, person)) = owner {
        let goals = Query::select()
            .column(goal::Column::Id)
            .from(goal::Entity)
            .and_where(goal::Column::TenantId.eq(tenant))
            .and_where(goal::Column::OwnerPersonId.eq(person))
            .to_owned();
        query = query.filter(
            Condition::any()
                .add(result::Column::PersonId.eq(person))
                .add(space_task::Column::GoalId.in_subquery(goals)),
        );
    }
    let rows: Vec<(Uuid, DateTimeWithTimeZone)> = query.into_tuple().all(tx).await?;
    Ok(rows
        .into_iter()
        .map(|(space, at)| (space, wire_time(at)))
        .collect())
}
