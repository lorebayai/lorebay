use chrono::{DateTime, Utc};
use std::collections::BTreeMap;

use jiff::{Timestamp, tz::TimeZone};
use lorebay_types::{CursorBinding, Reference, SortKey, is_id_shaped, sha256_hex};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{stored_id, valid_wire_time, wire_time};
use crate::entity::space_person_request;
use crate::repository::{
    SpaceRepository, WaitingAfter, WaitingRequestRepository, WaitingSelection, WaitingSpace,
};
use crate::{CallTarget, Caller, LibraryState, OperationHandle};

use super::goals::{GateScope, reopened_gates};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::people_names;
use super::person_request_list::{RequestProjectionMode, project_requests_at};
use super::space_access::{
    READ_ROLES, SpaceAccessError, check_active_person, read_operation_allowed,
    readable_space_roles, tenant_space,
};
use super::{PageOptions, PersonRequestError, PersonRequestListItem};
use crate::repository::WaitingAccess;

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
    /// None where a server approved the request itself.
    pub decided_by: Option<String>,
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
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_today_count: Option<u64>,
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
            check_active_person(handle, caller).await?;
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
    count_waiting_requests_at(
        tx,
        caller,
        super::request_decide::live_database_now(tx).await?,
    )
    .await
}

pub(super) async fn waiting_repository<'a>(
    tx: &'a DatabaseTransaction,
    caller: &'a Caller,
    (token_space, scope_space): (Option<Uuid>, Option<Uuid>),
    access: WaitingAccess,
    now: DateTime<Utc>,
) -> Result<WaitingRequestRepository<'a, DatabaseTransaction>, PersonRequestError> {
    let reopened =
        reopened_gates(tx, GateScope::Tenant(&caller.tenant_id, scope_space), now).await?;
    Ok(WaitingRequestRepository::builder()
        .token_space(token_space)
        .now(now)
        .connection(tx)
        .tenant(caller.tenant_id.as_str())
        .person(caller.person_id())
        .access(access)
        .reopened_gates(reopened)
        .build())
}

async fn count_waiting_requests_at(
    tx: &DatabaseTransaction,
    caller: &Caller,
    now: DateTime<Utc>,
) -> Result<BTreeMap<Uuid, u64>, PersonRequestError> {
    let space = caller.token_space();
    Ok(
        waiting_repository(tx, caller, (space, space), WaitingAccess::Person, now)
            .await?
            .counts()
            .await?,
    )
}

pub async fn list_waiting_requests(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    mut filters: WaitingRequestFilters,
    time_zone: Option<&str>,
) -> Result<WaitingRequestsPage, PersonRequestError> {
    caller.person()?;
    options.validate(state.settings().core.pages.largest)?;
    filters.validate()?;
    state
        .run_read(caller, "list_requests", CallTarget::None, async |handle| {
            check_active_person(handle, caller).await?;
            let space = resolve_request_space((handle, state), caller, &mut filters.space).await?;
            let (binding, after) = waiting_binding(caller, &filters, &options)?;
            waiting_page(
                handle,
                caller,
                WaitingRead {
                    state,
                    options: &options,
                    filters: &filters,
                    space,
                    after: after.as_ref(),
                    binding: &binding,
                    time_zone,
                },
            )
            .await
        })
        .await
}

pub(super) async fn resolve_request_space(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    reference: &mut Option<String>,
) -> Result<Option<Uuid>, PersonRequestError> {
    let Some(value) = reference else {
        return Ok(None);
    };
    let tx = handle.transaction();
    let space = match Reference::parse(value) {
        Reference::Id(_) => SpaceRepository::builder()
            .connection(tx)
            .build()
            .live_by_id(value)
            .await?
            .filter(|space| space.tenant_id.to_string() == caller.tenant_id)
            .ok_or(PersonRequestError::NotFound)?,
        Reference::Name(name) if is_id_shaped(name) => return Err(PersonRequestError::NotFound),
        Reference::Name(name) => match tenant_space(tx, caller, name).await {
            Ok((space, _)) => space,
            Err(SpaceAccessError::NotFound) => return Err(PersonRequestError::NotFound),
            Err(error) => return Err(error.into()),
        },
    };
    let id = space.id;
    if let Some(error) = super::space_access::token_outside_space(tx, caller, Some(id)).await? {
        return Err(error.into());
    }
    let roles = readable_space_roles(tx, caller, &[id]).await?;
    if !roles.get(&id).is_some_and(|role| READ_ROLES.contains(role))
        || !read_operation_allowed(
            tx,
            state,
            caller,
            CallTarget::Space(&id.to_string()),
            "list_requests",
        )
        .await?
    {
        return Err(PersonRequestError::NotFound);
    }
    *value = id.to_string();
    Ok(Some(id))
}

fn waiting_binding(
    caller: &Caller,
    filters: &WaitingRequestFilters,
    options: &PageOptions,
) -> Result<(CursorBinding, Option<WaitingAfter>), PersonRequestError> {
    let scope =
        serde_json::to_string(&(&caller.tenant_id, filters)).map_err(anyhow::Error::from)?;
    let binding = cursor_binding(
        format!("waiting-requests:{}", sha256_hex(&scope)),
        2,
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
                .filter(|position| valid_wire_time(position.created_at.timestamp_millis()))
                .map(Some)
                .ok_or(PersonRequestError::InvalidCursor)?,
            _ => return Err(PersonRequestError::InvalidCursor),
        },
        None => None,
    };
    Ok((binding, after))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WaitingRead<'a> {
    state: &'a LibraryState,
    options: &'a PageOptions,
    filters: &'a WaitingRequestFilters,
    space: Option<Uuid>,
    after: Option<&'a WaitingAfter>,
    binding: &'a CursorBinding,
    time_zone: Option<&'a str>,
}

async fn waiting_page(
    handle: OperationHandle<'_>,
    caller: &Caller,
    read: WaitingRead<'_>,
) -> Result<WaitingRequestsPage, PersonRequestError> {
    let tx = handle.transaction();
    let db_now = super::request_decide::live_database_now(tx).await?;
    let now = db_now.timestamp_millis();
    let scope = (caller.token_space(), read.space.or(caller.token_space()));
    let repository = waiting_repository(tx, caller, scope, WaitingAccess::Person, db_now).await?;
    let selection = WaitingSelection {
        space: read.space.map(WaitingSpace::Id),
        agent: read.filters.agent.as_deref(),
        kind: read.filters.kind.as_deref(),
        reach: None,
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
    let items = project_requests_at(
        (handle, read.state),
        &caller.tenant_id,
        Some(caller),
        &rows,
        (RequestProjectionMode::Summary, db_now),
    )
    .await?;
    let next_cursor = more
        .then(|| waiting_cursor(read.binding, &rows))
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
            resolved_today_count: None,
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
    rows: &[space_person_request::Model],
) -> Option<Result<String, PersonRequestError>> {
    rows.last().map(|row| {
        let position = serde_json::to_string(&WaitingAfter {
            blocking: None,
            due: None,
            kind: None,
            space: row.space_id,
            created_at: row.created_at.with_timezone(&Utc),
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
    let kinds = repository.kind_counts(selection).await?;
    let also_decide_count = repository.also_count(selection).await?;
    let bands = if read.options.cursor.is_none() {
        waiting_bands(handle, caller, (repository, selection), read, (total, now)).await?
    } else {
        WaitingBands::default()
    };
    let counts = count_waiting_requests_at(handle.transaction(), caller, repository.now)
        .await?
        .into_iter()
        .map(|(id, count)| (id.to_string(), count))
        .collect();
    Ok(WaitingRequestsPage {
        server_time: now,
        head: Some(WaitingRequestsHead::new(
            total,
            &kinds,
            oldest.map(wire_time),
        )),
        items,
        next_cursor,
        also_decide: bands.also_decide,
        also_decide_count: Some(also_decide_count),
        resolved: bands.resolved,
        resolved_today_count: bands.resolved_today_count,
        counts: Some(counts),
    })
}

async fn resolved_items(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    rows: &[space_person_request::Model],
    now: DateTime<Utc>,
) -> Result<Vec<ResolvedWaitingRequest>, PersonRequestError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let decider_ids: Vec<String> = rows
        .iter()
        .filter(|row| row.status == "resolved")
        .filter_map(|row| row.decided_by.map(|id| id.to_string()))
        .collect();
    let names = people_names(handle.transaction(), &caller.tenant_id, &decider_ids).await?;
    project_requests_at(
        (handle, state),
        &caller.tenant_id,
        Some(caller),
        rows,
        (RequestProjectionMode::Summary, now),
    )
    .await?
    .into_iter()
    .zip(rows)
    .map(|(request, row)| {
        if let Some(resolution) = &request.resolution {
            return Ok(ResolvedWaitingRequest {
                decided_by: resolution.by.as_ref().map(|by| by.name.clone()),
                decided_at: resolution.resolved_at.0.timestamp_millis(),
                request,
            });
        }
        let decided_by = if row.status == "withdrawn" {
            None
        } else {
            Some(
                row.decided_by
                    .and_then(|id| names.get(&id.to_string()).cloned())
                    .ok_or_else(|| anyhow::anyhow!("Person name is missing"))?,
            )
        };
        Ok(ResolvedWaitingRequest {
            request,
            decided_by,
            decided_at: wire_time(
                row.decided_at.ok_or_else(|| {
                    DbErr::Type("Resolved request has no decision time".to_owned())
                })?,
            ),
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

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WaitingBands {
    also_decide: Option<Vec<PersonRequestListItem>>,
    resolved: Option<Vec<ResolvedWaitingRequest>>,
    resolved_today_count: Option<u64>,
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
) -> Result<WaitingBands, PersonRequestError> {
    let also_rows = repository
        .page(
            selection,
            (WaitingRequestView::AlsoDecide, read.filters.order),
            None,
            read.options.page_size,
        )
        .await?;
    let also_decide = project_requests_at(
        (handle, read.state),
        &caller.tenant_id,
        Some(caller),
        &also_rows,
        (RequestProjectionMode::Summary, repository.now),
    )
    .await?;
    let settings = &read.state.settings().core.requests;
    let today = local_day_start_millis(now, read.time_zone)?;
    let cutoff = if total > 0 {
        today
    } else {
        (repository.now - settings.answered_shown_for).timestamp_millis()
    };
    let (resolved_rows, count) = repository
        .resolved(
            selection,
            (cutoff, (total == 0).then_some(settings.answered_shown)),
            today,
        )
        .await?;
    let resolved =
        resolved_items((handle, read.state), caller, &resolved_rows, repository.now).await?;
    Ok(WaitingBands::builder()
        .also_decide(also_decide)
        .resolved(resolved)
        .resolved_today_count(count)
        .build())
}

impl WaitingRequestsHead {
    fn new(total: u64, kinds: &[(String, bool, i64)], oldest_asked_at: Option<i64>) -> Self {
        let count = |kind: &str| {
            kinds
                .iter()
                .filter(|(value, _, _)| value == kind)
                .map(|(_, _, n)| *n as u64)
                .sum::<u64>()
        };
        Self {
            total,
            blocking: kinds
                .iter()
                .filter(|(kind, blocking, _)| *blocking || kind == "agent_join")
                .map(|(_, _, n)| *n as u64)
                .sum(),
            oldest_asked_at,
            by_verb: WaitingVerbCounts {
                answer: count("question") + count("blocked_goal"),
                approve: count("approval") + count("agent_join"),
                review: count("knowledge") + count("result"),
                decide: count("ownership")
                    + count("achievement")
                    + count("goal_proposal")
                    + count("goal_change"),
            },
        }
    }
}

impl WaitingRequestFilters {
    pub(super) fn validate(&self) -> Result<(), PersonRequestError> {
        validate_request_filters(
            self.space.as_deref(),
            self.kind.as_deref(),
            self.agent.as_deref(),
        )
    }
}

pub(super) fn validate_request_filters(
    space: Option<&str>,
    kind: Option<&str>,
    agent: Option<&str>,
) -> Result<(), PersonRequestError> {
    for value in [space, agent].into_iter().flatten() {
        super::reject_nul(value, || PersonRequestError::InvalidFilter)?;
    }
    let kinds = [
        "achievement",
        "blocked_goal",
        "ownership",
        "proposal",
        "question",
        "approval",
        "result",
    ];
    if kind.is_some_and(|kind| !kinds.contains(&kind))
        || agent.is_some_and(|agent| stored_id(agent).is_none())
    {
        return Err(PersonRequestError::InvalidFilter);
    }
    Ok(())
}
