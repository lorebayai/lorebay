use std::collections::BTreeMap;

use jiff::{Timestamp, tz::TimeZone};
use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{valid_wire_time, wire_time};
use crate::entity::space_person_request;
use crate::repository::{
    PersonRepository, WaitingAfter, WaitingRequestRepository, WaitingSelection,
};
use crate::{CallTarget, Caller, LibraryState, OperationHandle};

use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::people_names;
use super::person_request_list::{RequestProjectionMode, project_requests};
use super::space_access::SpaceAccessError;
use super::time::now_millis;
use super::{PageOptions, PersonRequestError, PersonRequestListItem};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitingRequestView {
    AlsoDecide,
    #[default]
    Waiting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitingRequestOrder {
    #[default]
    Due,
    Kind,
    Oldest,
    Space,
}

#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WaitingRequestFilters {
    pub view: WaitingRequestView,
    pub order: WaitingRequestOrder,
    pub space: Option<String>,
    pub kind: Option<String>,
    pub agent: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WaitingVerbCounts {
    pub answer: u64,
    pub approve: u64,
    pub review: u64,
    pub decide: u64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WaitingRequestsHead {
    pub total: u64,
    pub blocking: u64,
    pub oldest_asked_at: Option<i64>,
    pub by_verb: WaitingVerbCounts,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ResolvedWaitingRequest {
    #[serde(flatten)]
    pub request: PersonRequestListItem,
    pub decided_by: String,
    pub decided_at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WaitingRequestsPage {
    pub server_time: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<WaitingRequestsHead>,
    pub items: Vec<PersonRequestListItem>,
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also_decide: Option<Vec<PersonRequestListItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also_decide_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved: Option<Vec<ResolvedWaitingRequest>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<BTreeMap<String, u64>>,
}

pub async fn count_waiting_requests(
    state: &LibraryState,
    caller: &Caller,
) -> Result<BTreeMap<String, u64>, PersonRequestError> {
    caller.person()?;
    state
        .run_read(caller, "list_requests", CallTarget::None, async |handle| {
            check_waiting_person(handle, caller).await?;
            Ok(
                count_waiting_requests_in_spaces(handle.transaction(), caller)
                    .await?
                    .into_iter()
                    .map(|(id, count)| (id.to_string(), count))
                    .collect(),
            )
        })
        .await
}

pub(crate) async fn count_waiting_requests_in_spaces(
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<BTreeMap<Uuid, u64>, PersonRequestError> {
    Ok(WaitingRequestRepository::builder()
        .connection(tx)
        .tenant(caller.tenant_id.as_str())
        .person(caller.person_id())
        .build()
        .counts()
        .await?)
}

pub(super) async fn check_waiting_person(
    handle: OperationHandle<'_>,
    caller: &Caller,
) -> Result<(), PersonRequestError> {
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    PersonRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .filter(|person| person.removed_at.is_none())
        .ok_or(PersonRequestError::NotFound)?;
    Ok(())
}

pub async fn list_waiting_requests(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    filters: WaitingRequestFilters,
    time_zone: Option<&str>,
) -> Result<WaitingRequestsPage, PersonRequestError> {
    caller.person()?;
    options.validate()?;
    for value in [&filters.space, &filters.agent].into_iter().flatten() {
        super::reject_nul(value, || PersonRequestError::InvalidFilter)?;
    }
    if filters
        .kind
        .as_deref()
        .is_some_and(|kind| !matches!(kind, "proposal" | "agent_join"))
        || filters
            .agent
            .as_ref()
            .is_some_and(|agent| agent.trim().is_empty() || agent.chars().count() > 100)
    {
        return Err(PersonRequestError::InvalidFilter);
    }
    let scope =
        serde_json::to_string(&(&caller.tenant_id, &filters)).map_err(anyhow::Error::from)?;
    let binding = cursor_binding(
        format!("waiting-requests:{}", sha256_hex(&scope)),
        1,
        caller,
    );
    let after = match decode_keyset(
        &binding,
        options.cursor.as_deref(),
        PersonRequestError::InvalidCursor,
    )? {
        Some(position) => match position.sort_key {
            SortKey::Text(value) => serde_json::from_str::<WaitingAfter>(&value)
                .ok()
                .filter(|position| {
                    valid_wire_time(position.created_at) && !position.space.is_empty()
                })
                .map(Some)
                .ok_or(PersonRequestError::InvalidCursor)?,
            _ => return Err(PersonRequestError::InvalidCursor),
        },
        None => None,
    };
    state
        .run_read(caller, "list_requests", CallTarget::None, async |handle| {
            check_waiting_person(handle, caller).await?;
            waiting_page(
                handle,
                caller,
                WaitingRead {
                    options: &options,
                    filters: &filters,
                    after: after.as_ref(),
                    binding: &binding,
                    time_zone,
                },
            )
            .await
        })
        .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WaitingRead<'a> {
    options: &'a PageOptions,
    filters: &'a WaitingRequestFilters,
    after: Option<&'a WaitingAfter>,
    binding: &'a CursorBinding,
    time_zone: Option<&'a str>,
}

async fn waiting_page(
    handle: OperationHandle<'_>,
    caller: &Caller,
    read: WaitingRead<'_>,
) -> Result<WaitingRequestsPage, PersonRequestError> {
    let now = now_millis()?;
    let repository = WaitingRequestRepository::builder()
        .connection(handle.transaction())
        .tenant(caller.tenant_id.as_str())
        .person(caller.person_id())
        .build();
    let selection = WaitingSelection {
        space: read.filters.space.as_deref(),
        agent: read.filters.agent.as_deref(),
        kind: read.filters.kind.as_deref(),
    };
    let mut rows = repository
        .page(
            &selection,
            (read.filters.view, read.filters.order),
            read.after,
            read.options.page_size + 1,
        )
        .await?;
    let more = rows.len() > read.options.page_size as usize;
    rows.truncate(read.options.page_size as usize);
    let items = project_requests(handle, caller, &rows, RequestProjectionMode::Summary).await?;
    let next_cursor = more
        .then(|| waiting_cursor(read.binding, &items, &rows))
        .flatten()
        .transpose()?;
    if read.filters.view == WaitingRequestView::AlsoDecide {
        return Ok(WaitingRequestsPage {
            server_time: now,
            head: None,
            items,
            next_cursor,
            also_decide: None,
            also_decide_count: None,
            resolved: None,
            counts: None,
        });
    }
    waiting_summary(
        handle,
        caller,
        (&repository, &selection),
        (&read, now),
        (items, next_cursor),
    )
    .await
}

fn waiting_cursor(
    binding: &CursorBinding,
    items: &[PersonRequestListItem],
    rows: &[space_person_request::Model],
) -> Option<Result<String, PersonRequestError>> {
    items.last().zip(rows.last()).map(|(item, row)| {
        let position = serde_json::to_string(&WaitingAfter {
            space: item.space.slug.clone(),
            created_at: wire_time(row.created_at),
            id: row.id,
        })
        .map_err(anyhow::Error::from)?;
        Ok(encode_keyset(binding, SortKey::Text(position), row.id))
    })
}

async fn waiting_summary(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (repository, selection): (
        &WaitingRequestRepository<'_, DatabaseTransaction>,
        &WaitingSelection<'_>,
    ),
    (read, now): (&WaitingRead<'_>, i64),
    (items, next_cursor): (Vec<PersonRequestListItem>, Option<String>),
) -> Result<WaitingRequestsPage, PersonRequestError> {
    let (total, oldest) = repository.head(selection).await?;
    let joins = repository.join_count(selection).await?;
    let also_decide_count = repository.also_count(selection).await?;
    let (also_decide, resolved) = if read.options.cursor.is_none() {
        waiting_bands(handle, caller, (repository, selection), read, (total, now)).await?
    } else {
        (None, None)
    };
    let counts = count_waiting_requests_in_spaces(handle.transaction(), caller)
        .await?
        .into_iter()
        .map(|(id, count)| (id.to_string(), count))
        .collect();
    Ok(WaitingRequestsPage {
        server_time: now,
        head: Some(WaitingRequestsHead::new(
            total,
            joins,
            oldest.map(wire_time),
        )),
        items,
        next_cursor,
        also_decide,
        also_decide_count: Some(also_decide_count),
        resolved,
        counts: Some(counts),
    })
}

async fn resolved_items(
    handle: OperationHandle<'_>,
    caller: &Caller,
    rows: &[space_person_request::Model],
) -> Result<Vec<ResolvedWaitingRequest>, PersonRequestError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let decider_ids: Vec<String> = rows
        .iter()
        .map(|row| {
            row.decided_by
                .ok_or_else(|| DbErr::Type("Resolved request has no decider".to_owned()))
                .map(|id| id.to_string())
        })
        .collect::<Result<_, _>>()?;
    let names = people_names(handle.transaction(), &caller.tenant_id, &decider_ids).await?;
    project_requests(handle, caller, rows, RequestProjectionMode::Summary)
        .await?
        .into_iter()
        .zip(rows)
        .map(|(request, row)| {
            let decided_by = row
                .decided_by
                .and_then(|id| names.get(&id.to_string()).cloned())
                .ok_or_else(|| anyhow::anyhow!("Person name is missing"))?;
            Ok(ResolvedWaitingRequest {
                request,
                decided_by,
                decided_at: wire_time(row.decided_at.ok_or_else(|| {
                    DbErr::Type("Resolved request has no decision time".to_owned())
                })?),
            })
        })
        .collect()
}

fn local_day_start_millis(now: i64, time_zone: Option<&str>) -> Result<i64, PersonRequestError> {
    let zone = time_zone
        .and_then(|zone| TimeZone::get(zone).ok())
        .unwrap_or(TimeZone::UTC);
    Ok(Timestamp::from_millisecond(now)
        .map_err(anyhow::Error::from)?
        .to_zoned_datetime(zone)
        .start_of_day()
        .map_err(anyhow::Error::from)?
        .timestamp()
        .as_millisecond())
}

async fn waiting_bands(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (repository, selection): (
        &WaitingRequestRepository<'_, DatabaseTransaction>,
        &WaitingSelection<'_>,
    ),
    read: &WaitingRead<'_>,
    (total, now): (u64, i64),
) -> Result<
    (
        Option<Vec<PersonRequestListItem>>,
        Option<Vec<ResolvedWaitingRequest>>,
    ),
    PersonRequestError,
> {
    let also_rows = repository
        .page(
            selection,
            (WaitingRequestView::AlsoDecide, read.filters.order),
            None,
            read.options.page_size,
        )
        .await?;
    let also_decide =
        project_requests(handle, caller, &also_rows, RequestProjectionMode::Summary).await?;
    let cutoff = if total > 0 {
        local_day_start_millis(now, read.time_zone)?
    } else {
        now - 90 * 86_400_000
    };
    let resolved_rows = repository
        .resolved(selection, cutoff, (total == 0).then_some(5))
        .await?;
    let resolved = resolved_items(handle, caller, &resolved_rows).await?;
    Ok((Some(also_decide), Some(resolved)))
}

impl WaitingRequestsHead {
    fn new(total: u64, joins: u64, oldest_asked_at: Option<i64>) -> Self {
        Self {
            total,
            blocking: joins,
            oldest_asked_at,
            by_verb: WaitingVerbCounts {
                answer: 0,
                approve: joins,
                review: total - joins,
                decide: 0,
            },
        }
    }
}
