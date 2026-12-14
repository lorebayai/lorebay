use std::cmp::Ord;
use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, NaiveDate, TimeDelta, Utc};
use lorebay_core::{ActorChannel, ActorKind};
use sea_orm::sea_query::{Asterisk, Expr, ExprTrait, Func, SelectStatement};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, Select,
};
use serde_json::{Value, from_value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::audit_event::{Column, Entity, Model};

/// Attribution and record references retained for one event.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditEntry {
    pub event_id: Uuid,
    pub tenant_id: Uuid,
    pub kind: String,
    pub actor_kind: Option<ActorKind>,
    /// The person who acted or the agent's sponsor, as recorded by the event producer.
    pub actor_person_id: Option<Uuid>,
    pub actor_agent_id: Option<Uuid>,
    pub actor_sign_in_id: Option<Uuid>,
    pub actor_token_id: Option<Uuid>,
    pub actor_channel: Option<ActorChannel>,
    pub target_kind: Option<String>,
    pub target_id: Option<Uuid>,
    pub target_key: Option<String>,
    pub target_token: Option<String>,
    pub space_id: Option<Uuid>,
    /// Event producers keep text and secrets out of all event fields, so metadata strings are codes.
    pub codes: BTreeMap<String, String>,
    pub is_deletion: bool,
    pub occurred_at: DateTime<Utc>,
}

/// Keyset position for descending `(occurred_at, event_id)` pagination.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditCursor {
    pub occurred_at: DateTime<Utc>,
    pub event_id: Uuid,
}

/// Upper time boundary for an audit query.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuditUpperBound {
    /// Strict upper bound (`occurred_at < bound`).
    Exclusive(DateTime<Utc>),
    /// Inclusive upper bound (`occurred_at <= bound`).
    Inclusive(DateTime<Utc>),
}

impl AuditUpperBound {
    /// Covers the whole millisecond when a caller gives a millisecond-precision `to` filter.
    #[must_use]
    pub fn inclusive_millisecond(time: DateTime<Utc>) -> Self {
        match time.checked_add_signed(TimeDelta::milliseconds(1)) {
            Some(next) if next.year() <= 9999 => Self::Exclusive(next),
            _ => Self::Inclusive(max_four_digit_year_micro()),
        }
    }
}

fn max_four_digit_year_micro() -> DateTime<Utc> {
    NaiveDate::from_ymd_opt(9999, 12, 31)
        .and_then(|date| date.and_hms_micro_opt(23, 59, 59, 999_999))
        .map_or(DateTime::<Utc>::MAX_UTC, |dt| dt.and_utc())
}

/// Filters and keyset window for reading one tenant's audit entries.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditQuery<'a> {
    pub tenant_id: Uuid,
    #[builder(default = None)]
    pub actor_kind: Option<ActorKind>,
    /// `Some(None)` denotes an unresolved username filter that matches zero entries.
    #[builder(default = None)]
    pub actor_person_id: Option<Option<Uuid>>,
    /// `None` matches any kind; `Some(&[])` matches zero entries.
    #[builder(default = None)]
    pub kinds: Option<&'a [String]>,
    #[builder(default = None)]
    pub from: Option<DateTime<Utc>>,
    #[builder(default = None)]
    pub to: Option<AuditUpperBound>,
    /// `None` reads all tenant entries; `Some(subquery)` keeps `space_id IS NULL OR space_id IN (subquery)`.
    #[builder(default = None)]
    pub visible_spaces: Option<&'a SelectStatement>,
    #[builder(default = None)]
    pub after: Option<AuditCursor>,
    pub limit: u64,
}

/// One page of audit entries and the keyset position of its last item when more exist.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditPage {
    pub items: Vec<AuditEntry>,
    pub next: Option<AuditCursor>,
}

/// Counts of matching entries hidden in spaces the caller is not an active member of.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HiddenAuditCounts {
    pub events: u64,
    pub private_spaces: u64,
}

impl TryFrom<Model> for AuditEntry {
    type Error = DbErr;

    fn try_from(model: Model) -> Result<Self, DbErr> {
        Ok(Self {
            event_id: model.event_id,
            tenant_id: model.tenant_id,
            kind: model.kind,
            actor_kind: model
                .actor_kind
                .map(Value::String)
                .map(from_value)
                .transpose()
                .map_err(json_error)?,
            actor_person_id: model.actor_person_id,
            actor_agent_id: model.actor_agent_id,
            actor_sign_in_id: model.actor_sign_in_id,
            actor_token_id: model.actor_token_id,
            actor_channel: model
                .actor_channel
                .map(Value::String)
                .map(from_value)
                .transpose()
                .map_err(json_error)?,
            target_kind: model.target_kind,
            target_id: model.target_id,
            target_key: model.target_key,
            target_token: model.target_token,
            space_id: model.space_id,
            codes: from_value(model.codes).map_err(json_error)?,
            is_deletion: model.is_deletion,
            occurred_at: model.occurred_at.with_timezone(&Utc),
        })
    }
}

/// Reads a tenant's filtered audit entries newest first with descending `(occurred_at, event_id)` keyset paging.
pub async fn list_audit_entries(
    connection: &impl ConnectionTrait,
    query: &AuditQuery<'_>,
) -> Result<AuditPage, DbErr> {
    if query.limit == 0 || empty_filter_match(query) {
        return Ok(AuditPage {
            items: Vec::new(),
            next: None,
        });
    }
    let mut select = filtered_select(query);
    if let Some(visible) = query.visible_spaces {
        select = select.filter(
            Condition::any()
                .add(Column::SpaceId.is_null())
                .add(Column::SpaceId.in_subquery(visible.clone())),
        );
    }
    if let Some(after) = &query.after {
        let columns = Expr::tuple([Expr::col(Column::OccurredAt), Expr::col(Column::EventId)]);
        let values = Expr::tuple([
            Expr::val(after.occurred_at.fixed_offset()),
            Expr::val(after.event_id),
        ]);
        select = select.filter(columns.lt(values));
    }
    let fetch_limit = Ord::min(query.limit, MAX_SQL_LIMIT - 1).saturating_add(1);
    let mut rows = select
        .order_by_desc(Column::OccurredAt)
        .order_by_desc(Column::EventId)
        .limit(fetch_limit)
        .all(connection)
        .await?;
    let page_limit = usize::try_from(query.limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > page_limit;
    rows.truncate(page_limit);
    let items: Vec<AuditEntry> = rows
        .into_iter()
        .map(AuditEntry::try_from)
        .collect::<Result<_, _>>()?;
    let next = has_more
        .then(|| {
            items.last().map(|entry| AuditCursor {
                occurred_at: entry.occurred_at,
                event_id: entry.event_id,
            })
        })
        .flatten();
    Ok(AuditPage { items, next })
}

/// Counts matching entries in spaces outside `query.visible_spaces`.
pub async fn count_hidden_audit_entries(
    connection: &impl ConnectionTrait,
    query: &AuditQuery<'_>,
) -> Result<HiddenAuditCounts, DbErr> {
    let Some(visible) = query.visible_spaces else {
        return Ok(HiddenAuditCounts::default());
    };
    if empty_filter_match(query) {
        return Ok(HiddenAuditCounts::default());
    }
    let select = filtered_select(query)
        .filter(Column::SpaceId.is_not_null())
        .filter(Column::SpaceId.not_in_subquery(visible.clone()));
    let (events, private_spaces): (i64, i64) = select
        .select_only()
        .expr(Func::count(Expr::col(Asterisk)))
        .expr(Func::count_distinct(Expr::col(Column::SpaceId)))
        .into_tuple()
        .one(connection)
        .await?
        .unwrap_or((0, 0));
    Ok(HiddenAuditCounts {
        events: u64::try_from(Ord::max(events, 0)).unwrap_or(0),
        private_spaces: u64::try_from(Ord::max(private_spaces, 0)).unwrap_or(0),
    })
}

const MAX_SQL_LIMIT: u64 = i64::MAX as u64;

fn filtered_select(query: &AuditQuery<'_>) -> Select<Entity> {
    let mut select = Entity::find().filter(Column::TenantId.eq(query.tenant_id));
    if let Some(kind) = &query.actor_kind {
        let value = match kind {
            ActorKind::Agent => "agent",
            ActorKind::Person => "person",
        };
        select = select.filter(Column::ActorKind.eq(value));
    }
    if let Some(Some(person_id)) = query.actor_person_id {
        select = select.filter(Column::ActorPersonId.eq(person_id));
    }
    if let Some(kinds) = possible_kinds(query.kinds) {
        select = select.filter(Column::Kind.is_in(kinds));
    }
    if let Some(from) = query.from {
        select = select.filter(Column::OccurredAt.gte(from.fixed_offset()));
    }
    match query.to {
        Some(AuditUpperBound::Exclusive(to)) => {
            select = select.filter(Column::OccurredAt.lt(to.fixed_offset()));
        }
        Some(AuditUpperBound::Inclusive(to)) => {
            select = select.filter(Column::OccurredAt.lte(to.fixed_offset()));
        }
        None => {}
    }
    select
}

fn empty_filter_match(query: &AuditQuery<'_>) -> bool {
    matches!(query.actor_person_id, Some(None))
        || possible_kinds(query.kinds).is_some_and(|kinds| kinds.is_empty())
}

fn possible_kinds(kinds: Option<&[String]>) -> Option<Vec<String>> {
    kinds.map(|values| {
        values
            .iter()
            .filter(|kind| is_possible_kind(kind))
            .cloned()
            .collect()
    })
}

pub(crate) fn is_possible_kind(kind: &str) -> bool {
    !kind.is_empty() && kind.trim() == kind && !kind.contains('\0')
}

fn json_error(error: serde_json::Error) -> DbErr {
    DbErr::Json(error.to_string())
}

#[cfg(test)]
mod tests {
    use sea_orm::{DatabaseBackend, QueryTrait, sea_query};

    use super::*;

    #[test]
    fn visibility_and_hidden_subquery_binds_remain_constant() {
        let tenant = Uuid::now_v7();
        let mut subquery = sea_query::Query::select();
        subquery
            .column(Column::SpaceId)
            .from(Entity)
            .and_where(Column::TenantId.eq(tenant));
        let query = AuditQuery {
            tenant_id: tenant,
            visible_spaces: Some(&subquery),
            limit: 50,
            ..AuditQuery::default()
        };
        let visible_sql = filtered_select(&query)
            .filter(
                Condition::any()
                    .add(Column::SpaceId.is_null())
                    .add(Column::SpaceId.in_subquery(subquery.clone())),
            )
            .build(DatabaseBackend::Postgres);
        let hidden_sql = filtered_select(&query)
            .filter(Column::SpaceId.is_not_null())
            .filter(Column::SpaceId.not_in_subquery(subquery))
            .build(DatabaseBackend::Postgres);
        assert_eq!(visible_sql.values.unwrap().0.len(), 2);
        assert_eq!(hidden_sql.values.unwrap().0.len(), 2);
    }
}
