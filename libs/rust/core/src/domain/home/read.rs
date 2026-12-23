use std::collections::HashSet;

use lorebay_storage::{
    ErasureCause, Scope, ScopeKind, covering_tombstones, non_removal_tombstones,
};
use sea_orm::sea_query::{Expr, SimpleExpr};
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder};
use uuid::Uuid;

use super::templates::TEMPLATES;
use super::{
    Home, HomeError, HomeFilters, HomeLayout, HomePin, HomePinKind, HomeWidget, PinObject,
    require_home,
};
use crate::domain::space_access::{check_active_person, check_caller_namespace};
use crate::domain::stored::require_stored_id;
use crate::entity::{home_pin as pin, home_state as home, home_widget as widget};
use crate::{CallTarget, Caller, LibraryState};

/// Reads the web session's Home in the namespace; `layout` is null before the first visit.
pub async fn get_home_layout(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
) -> Result<Home, HomeError> {
    require_home(state, caller)?;
    state
        .run_read(
            caller,
            "get_home_layout",
            CallTarget::None,
            async |handle| {
                check_active_person(handle, caller)
                    .await
                    .map_err(HomeError::from)?;
                let tx = handle.transaction();
                check_caller_namespace(tx, caller, namespace).await?;
                let row = home_row(caller)?.one(tx).await?;
                home_answer(tx, row.as_ref()).await
            },
        )
        .await
}

fn home_row(caller: &Caller) -> Result<sea_orm::Select<home::Entity>, HomeError> {
    Ok(home::Entity::find()
        .filter(home::Column::TenantId.eq(require_stored_id(&caller.tenant_id)?))
        .filter(home::Column::PersonId.eq(require_stored_id(caller.person_id())?)))
}

/// A Home's widgets with deleted spaces already taken out, ahead of their purge.
pub(super) struct WidgetRows {
    pub(super) shown: Vec<widget::Model>,
    /// Widgets that have only a deleted space, and go with its purge.
    pub(super) purging: HashSet<Uuid>,
    pub(super) deleted: HashSet<String>,
}

pub(super) async fn widget_rows(
    tx: &DatabaseTransaction,
    home: &home::Model,
) -> Result<WidgetRows, HomeError> {
    let rows = widget::Entity::find()
        .filter(widget::Column::TenantId.eq(home.tenant_id))
        .filter(widget::Column::HomeId.eq(home.id))
        .order_by_asc(widget::Column::Place)
        .all(tx)
        .await?;
    let deleted = deleted_spaces(tx, &rows).await?;
    let (mut shown, mut purging) = (Vec::new(), HashSet::new());
    for mut row in rows {
        let gone = row
            .from_space
            .is_some_and(|space| deleted.contains(&space.to_string()));
        let mut filters = filters_of(&row)?;
        let emptied = filters.get_mut("spaces").is_some_and(|spaces| {
            let before = spaces.len();
            spaces.retain(|space| !deleted.contains(space));
            before > 0 && spaces.is_empty()
        });
        if gone || emptied {
            purging.insert(row.id);
            continue;
        }
        row.filters = serde_json::to_value(filters).map_err(anyhow::Error::from)?;
        shown.push(row);
    }
    Ok(WidgetRows {
        shown,
        purging,
        deleted,
    })
}

async fn deleted_spaces(
    tx: &DatabaseTransaction,
    rows: &[widget::Model],
) -> Result<HashSet<String>, HomeError> {
    let mut scopes = Vec::new();
    for row in rows {
        let filtered = filters_of(row)?.remove("spaces").unwrap_or_default();
        let ids = filtered.iter().filter_map(|id| Uuid::parse_str(id).ok());
        scopes.extend(ids.chain(row.from_space).map(|id| Scope {
            kind: ScopeKind::Space,
            id,
        }));
    }
    if scopes.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(covering_tombstones(tx, &scopes)
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .filter(|row| row.cause != ErasureCause::Removal)
        .map(|row| row.scope.id.to_string())
        .collect())
}

pub(super) async fn pin_rows(
    tx: &DatabaseTransaction,
    home: &home::Model,
) -> Result<Vec<pin::Model>, HomeError> {
    Ok(pin::Entity::find()
        .filter(pin::Column::TenantId.eq(home.tenant_id))
        .filter(pin::Column::HomeId.eq(home.id))
        .filter(kept(ScopeKind::Space, (pin::Entity, pin::Column::SpaceId)))
        .filter(kept(ScopeKind::Record, (pin::Entity, pin::Column::OuterId)))
        .order_by_asc(pin::Column::Place)
        .all(tx)
        .await?)
}

// Rows of a deleted space or erased record are gone from the commit on, ahead of their purge.
fn kept(kind: ScopeKind, column: (impl EntityTrait, impl ColumnTrait)) -> SimpleExpr {
    Expr::not_exists(non_removal_tombstones(kind, Expr::col(column)))
}

pub(super) fn filters_of(row: &widget::Model) -> Result<HomeFilters, HomeError> {
    Ok(serde_json::from_value(row.filters.clone()).map_err(anyhow::Error::from)?)
}

pub(super) async fn home_answer(
    tx: &DatabaseTransaction,
    row: Option<&home::Model>,
) -> Result<Home, HomeError> {
    let layout = match row {
        Some(row) => Some(layout(tx, row).await?),
        None => None,
    };
    Ok(Home {
        layout,
        setup_line: row.is_none_or(|row| !row.setup_line_hidden),
        suggestion: None,
        gallery_suggestions: Vec::new(),
        templates: TEMPLATES,
    })
}

async fn layout(tx: &DatabaseTransaction, row: &home::Model) -> Result<HomeLayout, HomeError> {
    let widgets = widget_rows(tx, row)
        .await?
        .shown
        .into_iter()
        .map(|widget| {
            Ok(HomeWidget {
                filters: filters_of(&widget)?,
                id: widget.id,
                kind: widget.kind,
                size: widget.size,
                from_space: widget.from_space,
            })
        })
        .collect::<Result<_, HomeError>>()?;
    let pins = pin_rows(tx, row)
        .await?
        .into_iter()
        .map(|pin| {
            let kind = if pin.object_kind == HomePinKind::Goal.as_str() {
                HomePinKind::Goal
            } else {
                HomePinKind::Entry
            };
            HomePin {
                id: pin.id,
                object: PinObject {
                    kind,
                    id: pin.object_id,
                },
            }
        })
        .collect();
    Ok(HomeLayout {
        revision: row.revision,
        template: row.template.clone(),
        widgets,
        pins,
    })
}
