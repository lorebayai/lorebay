use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_types::{KeysetPosition, SortKey};
use sea_orm::sea_query::{Expr, ExprTrait, Value};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Select,
};
use typed_builder::TypedBuilder;

/// A list's fixed order, `(sort, id)` ascending, and how a row names its place.
pub struct Keyset<E: EntityTrait> {
    pub sort: E::Column,
    pub id: E::Column,
    pub position: fn(&E::Model) -> KeysetPosition,
}

/// Rows in keyset order and the last returned position when more rows exist.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KeysetPage<M> {
    pub items: Vec<M>,
    pub next: Option<KeysetPosition>,
}

/// Reads up to `limit` rows after `after`, in keyset order.
///
/// Write time keys as UTC `DateTime` values through SeaORM's typed binding.
pub async fn fetch_page<E, C>(
    connection: &C,
    mut query: Select<E>,
    keyset: &Keyset<E>,
    after: Option<&KeysetPosition>,
    limit: u64,
) -> Result<KeysetPage<E::Model>, DbErr>
where
    E: EntityTrait,
    C: ConnectionTrait,
{
    let fetch_limit = limit
        .checked_add(1)
        .ok_or_else(|| DbErr::Custom("page limit is too large".into()))?;
    QueryOrder::query(&mut query).clear_order_by();
    query = query.order_by_asc(keyset.sort).order_by_asc(keyset.id);
    if let Some(after) = after {
        let columns = Expr::tuple([
            Expr::col(keyset.sort.as_column_ref()),
            Expr::col(keyset.id.as_column_ref()),
        ]);
        let values = Expr::tuple([Expr::val(sort_value(&after.sort_key)?), Expr::val(after.id)]);
        query = query.filter(columns.gt(values)).offset(None);
    }

    let mut items = query.limit(fetch_limit).all(connection).await?;
    let length = usize::try_from(limit).unwrap_or(usize::MAX);
    let mut next = None;
    if items.len() > length {
        items.truncate(length);
        next = items.last().map(keyset.position);
    }
    Ok(KeysetPage { items, next })
}

fn sort_value(key: &SortKey) -> Result<Value, DbErr> {
    Ok(match key {
        SortKey::Integer(value) => (*value).into(),
        SortKey::Text(value) => value.clone().into(),
        SortKey::Time(value) => cursor_timestamp(*value)
            .ok_or_else(|| DbErr::Custom("page timestamp is out of range".into()))?
            .into(),
    })
}

/// Converts a system timestamp into Chrono UTC when representable.
pub fn cursor_timestamp(value: SystemTime) -> Option<DateTime<Utc>> {
    match value.duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            DateTime::UNIX_EPOCH.checked_add_signed(TimeDelta::from_std(duration).ok()?)
        }
        Err(error) => {
            DateTime::UNIX_EPOCH.checked_sub_signed(TimeDelta::from_std(error.duration()).ok()?)
        }
    }
}
