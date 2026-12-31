use chrono::{DateTime, Utc};
use lorebay_messages::message;
use lorebay_types::{CursorBinding, SortKey};
use sea_orm::sea_query::{Alias, Expr, Func, Query};
use sea_orm::{ConnectionTrait, DbBackend, DbErr};
use serde::Serialize;
use serde_json::json;
use typed_builder::TypedBuilder;

use super::goals::{GateScope, reopened_gates};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::person_request_list::{RequestProjectionMode, project_requests_at};
use super::request_decide::live_database_now;
use super::space_access::check_active_person;
use super::stored::wire_time;
use super::waiting_requests::{resolve_request_space, validate_request_filters};
use crate::repository::{InboxAfter, WaitingRequestRepository, WaitingSelection, WaitingSpace};
use crate::{
    ActorChannel, CallTarget, Caller, LibraryState, OperationHandle, PageOptions,
    PersonRequestError, PersonRequestListItem, messages,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InboxOrder {
    #[default]
    Newest,
    Oldest,
}

#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxRequestFilters {
    pub order: InboxOrder,
    pub space: Option<String>,
    pub kind: Option<String>,
    pub agent: Option<String>,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxPlace {
    pub after: Option<String>,
    pub as_of: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxRequestItem {
    #[serde(flatten)]
    pub request: PersonRequestListItem,
    pub position: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxRequestsPage {
    pub as_of: i64,
    pub items: Vec<InboxRequestItem>,
    pub next_cursor: Option<String>,
}

impl InboxRequestFilters {
    fn validate(&self) -> Result<(), PersonRequestError> {
        validate_request_filters(
            self.space.as_deref(),
            self.kind.as_deref(),
            self.agent.as_deref(),
        )
    }
}

pub(super) async fn inbox_now(
    handle: OperationHandle<'_>,
) -> Result<DateTime<Utc>, PersonRequestError> {
    if handle.transaction().get_database_backend() != DbBackend::Sqlite {
        return Ok(live_database_now(handle.transaction()).await?);
    }
    let query = Query::select()
        .expr_as(
            Func::cust(Alias::new("strftime"))
                .args([Expr::val("%Y-%m-%dT%H:%M:%fZ"), Expr::val("now")]),
            Alias::new("now"),
        )
        .to_owned();
    let value: String = handle
        .transaction()
        .query_one(&query)
        .await?
        .ok_or(DbErr::RecordNotFound("Database time is missing".into()))?
        .try_get("", "now")?;
    DateTime::parse_from_rfc3339(&value)
        .map(|time| time.with_timezone(&Utc))
        .map_err(|error| PersonRequestError::Database(DbErr::Type(error.to_string())))
}

#[expect(
    clippy::too_many_lines,
    reason = "one read validates its place, binds its cursor and projects its page"
)]
pub async fn list_inbox_requests(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    mut filters: InboxRequestFilters,
    place: InboxPlace,
) -> Result<InboxRequestsPage, PersonRequestError> {
    caller.person()?;
    if caller.channel != Some(ActorChannel::Web) {
        return Err(PersonRequestError::BrowserOnly);
    }
    options.validate(state.settings().core.pages.largest)?;
    filters.validate()?;
    if options.cursor.is_some() && place.after.is_some() {
        return Err(super::request_ask::invalid(
            "after",
            message!(messages, "core-validation-failed-after-and-cursor"),
        ));
    }
    state
        .run_read(caller, "list_requests", CallTarget::None, async |handle| {
            check_active_person(handle, caller).await?;
            let space = resolve_request_space((handle, state), caller, &mut filters.space).await?;
            let (binding, after) = inbox_binding(caller, &filters, &options, &place)?;
            let db_now = inbox_now(handle).await?;
            let db_ms = db_now.timestamp_millis();
            let as_of = match after
                .as_ref()
                .map(|position| position.as_of)
                .or(place.as_of)
            {
                Some(as_of) => {
                    if as_of > db_ms {
                        return Err(super::request_ask::invalid(
                            "as_of",
                            message!(messages, "core-validation-failed-as-of-future"),
                        ));
                    }
                    as_of
                }
                None => db_ms,
            };
            let as_of_time = DateTime::from_timestamp_millis(as_of).ok_or_else(|| {
                super::request_ask::invalid(
                    "as_of",
                    message!(messages, "core-validation-failed-as-of-time"),
                )
            })?;
            let reopened_gates = reopened_gates(
                handle.transaction(),
                GateScope::Tenant(&caller.tenant_id, space.or(caller.token_space())),
                db_now,
            )
            .await?;
            let repository = WaitingRequestRepository::builder()
                .token_space(caller.token_space())
                .now(db_now)
                .connection(handle.transaction())
                .tenant(caller.tenant_id.as_str())
                .person(caller.person_id())
                .reopened_gates(reopened_gates)
                .build();
            let selection = WaitingSelection {
                space: space.map(WaitingSpace::Id),
                agent: filters.agent.as_deref(),
                kind: filters.kind.as_deref(),
                reach: None,
            };
            let mut rows = repository
                .inbox_page(
                    &selection,
                    filters.order,
                    (
                        as_of_time,
                        state.settings().core.requests.answered_shown_for,
                    ),
                    after.as_ref(),
                    options.page_size + 1,
                )
                .await?;
            let more = rows.len() > options.page_size as usize;
            rows.truncate(options.page_size as usize);
            let models: Vec<_> = rows.iter().map(|(row, _)| row.clone()).collect();
            let requests = project_requests_at(
                (handle, state),
                &caller.tenant_id,
                Some(caller),
                &models,
                (RequestProjectionMode::Inbox, db_now),
            )
            .await?;
            let items: Vec<InboxRequestItem> = requests
                .into_iter()
                .zip(rows)
                .map(|(request, (row, shown_at))| {
                    let shown_at = shown_at.with_timezone(&Utc);
                    let position = encode_keyset(
                        &binding,
                        SortKey::Text(
                            json!({"as_of": as_of, "at": shown_at, "id": row.id}).to_string(),
                        ),
                        row.id,
                    );
                    let shown_at_ms =
                        (row.status == "withdrawn").then_some(shown_at.timestamp_millis());
                    let decided_at = (row.status == "withdrawn")
                        .then_some(row.decided_at)
                        .flatten()
                        .map(wire_time);
                    InboxRequestItem {
                        request,
                        position,
                        shown_at: shown_at_ms,
                        decided_at,
                    }
                })
                .collect();
            let next_cursor = more
                .then(|| items.last().map(|item| item.position.clone()))
                .flatten();
            Ok(InboxRequestsPage {
                as_of,
                items,
                next_cursor,
            })
        })
        .await
}

fn inbox_binding(
    caller: &Caller,
    filters: &InboxRequestFilters,
    options: &PageOptions,
    place: &InboxPlace,
) -> Result<(CursorBinding, Option<InboxAfter>), PersonRequestError> {
    let scope =
        serde_json::to_string(&(&caller.tenant_id, filters)).map_err(anyhow::Error::from)?;
    let binding = cursor_binding(
        format!("inbox-requests:{}", lorebay_types::sha256_hex(&scope)),
        1,
        caller,
    );
    let decoded = decode_keyset(
        &binding,
        place.after.as_deref().or(options.cursor.as_deref()),
        PersonRequestError::InvalidCursor,
    )?;
    let after = decoded
        .map(|position| match position.sort_key {
            SortKey::Text(value) => serde_json::from_str::<InboxAfter>(&value)
                .map_err(|_| PersonRequestError::InvalidCursor),
            _ => Err(PersonRequestError::InvalidCursor),
        })
        .transpose()?;
    if let (Some(after), Some(as_of)) = (&after, place.as_of)
        && after.as_of != as_of
    {
        return Err(super::request_ask::invalid(
            "as_of",
            message!(messages, "core-validation-failed-as-of-position"),
        ));
    }
    Ok((binding, after))
}
