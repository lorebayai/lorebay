use std::collections::HashSet;

use lorebay_messages::message;
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, Set, prelude::DateTimeWithTimeZone};
use uuid::Uuid;

use super::read::{WidgetRows, filters_of, pin_rows, widget_rows};
use super::target::Targets;
use super::write::{NewWidget, SavedWidget};
use super::{HomeError, HomeFilters, invalid, kinds};
use crate::domain::id::primary_key;
use crate::entity::{home_pin as pin, home_state as home, home_widget as widget};
use crate::{Write, messages};

/// Edit layout's whole save: kept rows update in place, so a purged row is never written back.
pub(super) async fn save(
    targets: &mut Targets<'_>,
    row: &home::Model,
    (draft, pins): (Vec<SavedWidget>, Vec<Uuid>),
    now: DateTimeWithTimeZone,
) -> Result<(), HomeError> {
    let most = targets.write().state().settings().core.spaces.home_widgets;
    if draft.len() > most {
        return Err(HomeError::TooManyWidgets(most));
    }
    require_unique_widgets(&draft)?;
    let write = targets.write();
    let WidgetRows {
        shown: mut current,
        purging,
        deleted,
    } = widget_rows(write.transaction(), row).await?;
    let mut added = Vec::new();
    for (place, item) in (0..).zip(draft) {
        let Some(id) = item.id else {
            let new = NewWidget {
                kind: item.kind.ok_or_else(|| {
                    invalid(
                        "kind",
                        message!(messages, "core-validation-failed-home-kind"),
                    )
                })?,
                size: item.size,
                from_space: item.from_space,
                filters: item.filters,
            };
            added.push(new_widget(targets, row, new, (place, now)).await?);
            continue;
        };
        let names_deleted = item
            .filters
            .get("spaces")
            .is_some_and(|spaces| spaces.iter().any(|space| deleted.contains(space)));
        if purging.contains(&id) || names_deleted {
            return Err(HomeError::LayoutChanged);
        }
        let index = current
            .iter()
            .position(|widget| widget.id == id)
            .ok_or(HomeError::NotFound)?;
        let old = current.swap_remove(index);
        keep_widget(targets, old, (item.size, item.filters), place).await?;
    }
    if !current.is_empty() {
        widget::Entity::delete_many()
            .filter(widget::Column::TenantId.eq(row.tenant_id))
            .filter(widget::Column::Id.is_in(current.iter().map(|widget| widget.id)))
            .exec(write.transaction())
            .await?;
    }
    if !added.is_empty() {
        widget::Entity::insert_many(added)
            .exec_without_returning(write.transaction())
            .await?;
    }
    reorder_pins(write, row, &pins).await
}

fn require_unique_widgets(draft: &[SavedWidget]) -> Result<(), HomeError> {
    let mut seen = HashSet::new();
    if !draft
        .iter()
        .filter_map(|item| item.id)
        .all(|id| seen.insert(id))
    {
        return Err(invalid(
            "widgets",
            message!(messages, "core-validation-failed-home-widgets-once"),
        ));
    }
    Ok(())
}

pub(super) async fn new_widget(
    targets: &mut Targets<'_>,
    row: &home::Model,
    mut new: NewWidget,
    (place, now): (i64, DateTimeWithTimeZone),
) -> Result<widget::ActiveModel, HomeError> {
    let shape = (
        new.kind.as_str(),
        new.size.as_str(),
        new.from_space.is_some(),
    );
    offered(targets.write(), shape, &new.filters)?;
    let from_space = match &new.from_space {
        Some(space) => Some(targets.space(space).await?),
        None => None,
    };
    resolve_spaces(targets, &mut new.filters, &[]).await?;
    Ok(widget::ActiveModel {
        id: Set(primary_key()),
        tenant_id: Set(row.tenant_id),
        home_id: Set(row.id),
        place: Set(place),
        kind: Set(new.kind),
        size: Set(new.size),
        filters: Set(serde_json::to_value(new.filters).map_err(anyhow::Error::from)?),
        from_space: Set(from_space),
        created_at: Set(now),
    })
}

/// Revalidates a saved widget only when it changes, so one whose kind is gone never blocks a save.
async fn keep_widget(
    targets: &mut Targets<'_>,
    old: widget::Model,
    (size, mut filters): (String, HomeFilters),
    place: i64,
) -> Result<(), HomeError> {
    let old_filters = filters_of(&old)?;
    let changed = size != old.size || filters != old_filters;
    if changed {
        let shape = (old.kind.as_str(), size.as_str(), old.from_space.is_some());
        offered(targets.write(), shape, &filters)?;
        // A space already filtered on stays, though the person has left it since.
        let kept = old_filters.get("spaces").map_or(&[][..], Vec::as_slice);
        resolve_spaces(targets, &mut filters, kept).await?;
    }
    if !changed && place == old.place {
        return Ok(());
    }
    let filters = serde_json::to_value(filters).map_err(anyhow::Error::from)?;
    // One write per moved or changed widget; a Home holds at most 50.
    widget::Entity::update_many()
        .col_expr(widget::Column::Place, Expr::value(place))
        .col_expr(widget::Column::Size, Expr::value(size))
        .col_expr(widget::Column::Filters, Expr::value(filters))
        .filter(widget::Column::TenantId.eq(old.tenant_id))
        .filter(widget::Column::Id.eq(old.id))
        .exec(targets.write().transaction())
        .await?;
    Ok(())
}

fn offered(
    write: &Write<'_>,
    shape: (&str, &str, bool),
    filters: &HomeFilters,
) -> Result<(), HomeError> {
    let settings = write.state().settings();
    let most = settings.core.spaces.home_filter_values;
    let (kind, size, from_space) = shape;
    let location = if from_space {
        kinds::WidgetLocation::HomeFromSpace
    } else {
        kinds::WidgetLocation::Home
    };
    kinds::offers(
        &settings.widget_kinds,
        (kind, size, location),
        (filters, most),
    )
    .map_err(|field| {
        let message = match field {
            "kind" => message!(messages, "core-validation-failed-home-widget-offered"),
            "size" => message!(messages, "core-validation-failed-home-size"),
            _ => message!(messages, "core-validation-failed-home-filters"),
        };
        invalid(field, message)
    })
}

async fn resolve_spaces(
    targets: &mut Targets<'_>,
    filters: &mut HomeFilters,
    kept: &[String],
) -> Result<(), HomeError> {
    // Access is checked one space at a time, once per write.
    for space in filters.get_mut("spaces").into_iter().flatten() {
        if !kept.contains(space) {
            *space = targets.space(space).await?.to_string();
        }
    }
    Ok(())
}

async fn reorder_pins(
    write: &Write<'_>,
    row: &home::Model,
    order: &[Uuid],
) -> Result<(), HomeError> {
    let rows = pin_rows(write.transaction(), row).await?;
    if names_purging_pin(write, row, order, &rows).await? {
        return Err(HomeError::LayoutChanged);
    }
    let distinct: HashSet<_> = order.iter().collect();
    if rows.len() != order.len()
        || distinct.len() != order.len()
        || !rows.iter().all(|pin| distinct.contains(&pin.id))
    {
        return Err(invalid(
            "pins",
            message!(messages, "core-validation-failed-home-pins-once"),
        ));
    }
    for (place, id) in (0..).zip(order) {
        if rows.iter().any(|pin| pin.id == *id && pin.place == place) {
            continue;
        }
        // One write per moved pin; a Home holds at most 100.
        pin::Entity::update_many()
            .col_expr(pin::Column::Place, Expr::value(place))
            .filter(pin::Column::TenantId.eq(row.tenant_id))
            .filter(pin::Column::Id.eq(*id))
            .exec(write.transaction())
            .await?;
    }
    Ok(())
}

/// Whether the order holds a pin of this Home that only its purge has left to remove.
async fn names_purging_pin(
    write: &Write<'_>,
    row: &home::Model,
    order: &[Uuid],
    shown: &[pin::Model],
) -> Result<bool, HomeError> {
    let hidden: Vec<_> = order
        .iter()
        .filter(|id| !shown.iter().any(|pin| pin.id == **id))
        .copied()
        .collect();
    if hidden.is_empty() {
        return Ok(false);
    }
    let found = pin::Entity::find()
        .filter(pin::Column::TenantId.eq(row.tenant_id))
        .filter(pin::Column::HomeId.eq(row.id))
        .filter(pin::Column::Id.is_in(hidden))
        .one(write.transaction())
        .await?;
    Ok(found.is_some())
}
