use std::collections::{HashMap, HashSet};

use chrono::Utc;
use lorebay_http::ApiTime;
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use lorebay_types::{CursorBinding, SortKey};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect};
use uuid::Uuid;

use super::super::agent_files::file_display_name;
use super::super::key::{KeyKind, format_key};
use super::super::knowledge::resolved_display_name;
use super::super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::super::space_access::{READ_ROLES, check_space, read_operation_allowed};
use super::{PersonRef, Pin, PinError, PinPage, PinTarget, PinTargetKind, PinVersion};
use crate::entity::{
    space_agent_file as file, space_knowledge as entry, space_pin as pin, space_task as task,
};
use crate::repository::{PinLockRepository, PinRepository};
use crate::{
    CallTarget, Caller, LibraryState, OperationAccess, PINS_SURFACE, PageOptions, people_names,
};

const TARGET_BATCH_SIZE: usize = 500;

/// Lists readable pins in visible order, with the total before the kind filter.
pub async fn list_pins(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    kind: Option<PinTargetKind>,
    page: PageOptions,
) -> Result<PinPage, PinError> {
    if !state.settings().released.contains(PINS_SURFACE) {
        return Err(PinError::Unsupported);
    }
    caller.person()?;
    page.validate().map_err(|_| PinError::InvalidLimit)?;
    state
        .run_read(
            caller,
            "list_pins",
            CallTarget::Space(space),
            async |handle| {
                let tx = handle.transaction();
                let authorized =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                if PinLockRepository(tx)
                    .scope_gone(authorized.space.tenant_id, authorized.space.id)
                    .await
                    .map_err(anyhow::Error::from)?
                {
                    return Err(PinError::NotFound);
                }
                let target = CallTarget::Space(space);
                let mut readable = Vec::new();
                for (operation, kinds) in [
                    ("get_file", &["file", "link"][..]),
                    ("get_knowledge", &["entry"][..]),
                ] {
                    if read_operation_allowed(tx, state, caller, target, operation).await? {
                        readable.extend_from_slice(kinds);
                    }
                }
                let rows = PinRepository(tx)
                    .list_for_space(authorized.space.id)
                    .await?;
                let mut visible = Vec::new();
                for batch in rows.chunks(TARGET_BATCH_SIZE) {
                    visible.extend(visible_batch(tx, batch, &readable).await?);
                }
                let binding =
                    cursor_binding(format!("pins:{}:{kind:?}", authorized.space.id), 1, caller);
                let (page, next_cursor) = page_rows(&visible, kind, page, &binding)?;
                Ok(PinPage {
                    count: visible.len() as u64,
                    items: hydrate(tx, caller, &page).await?,
                    next_cursor,
                })
            },
        )
        .await
}

type VisiblePin<'a> = (PinTargetKind, &'a pin::Model);
type PagePin<'a> = (i64, VisiblePin<'a>);

async fn visible_batch<'a>(
    tx: &DatabaseTransaction,
    rows: &'a [pin::Model],
    readable: &[&str],
) -> Result<Vec<VisiblePin<'a>>, PinError> {
    let candidates: Vec<_> = rows
        .iter()
        .filter(|row| readable.contains(&row.target_kind.as_str()))
        .filter_map(|row| {
            let kind = match row.target_kind.as_str() {
                "entry" => PinTargetKind::Entry,
                "file" => PinTargetKind::File,
                "link" => PinTargetKind::Link,
                _ => return None,
            };
            Some((kind, row))
        })
        .collect();
    if candidates.is_empty() {
        return Ok(candidates);
    }
    let existing = existing_targets(tx, candidates.iter().map(|(_, row)| row.id)).await?;
    let mut candidates = candidates;
    candidates.retain(|(_, row)| existing.contains(&row.id));
    let scopes: Vec<_> = candidates
        .iter()
        .flat_map(|(kind, row)| pin_scopes(row, *kind))
        .collect();
    let hidden: HashSet<_> = covering_tombstones(tx, &scopes)
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .filter(|tombstone| tombstone.cause != ErasureCause::Removal)
        .map(|tombstone| (tombstone.scope.kind, tombstone.scope.id))
        .collect();
    candidates.retain(|(kind, row)| {
        pin_scopes(row, *kind).all(|scope| !hidden.contains(&(scope.kind, scope.id)))
    });
    Ok(candidates)
}

async fn existing_targets(
    tx: &DatabaseTransaction,
    ids: impl IntoIterator<Item = Uuid>,
) -> Result<HashSet<Uuid>, PinError> {
    use entry::Column as K;
    use file::Column as F;
    use pin::{Column as P, Entity as Pins};

    let entry_exists = Query::select()
        .column(K::Id)
        .from(entry::Entity)
        .and_where(Expr::col((entry::Entity, K::Id)).eq(Expr::col((Pins, P::TargetId))))
        .and_where(Expr::col((entry::Entity, K::SpaceId)).eq(Expr::col((Pins, P::SpaceId))))
        .and_where(K::LatestVersion.is_not_null())
        .to_owned();
    let file_exists = Query::select()
        .column(F::Id)
        .from(file::Entity)
        .and_where(Expr::col((file::Entity, F::Id)).eq(Expr::col((Pins, P::TargetId))))
        .and_where(Expr::col((file::Entity, F::SpaceId)).eq(Expr::col((Pins, P::SpaceId))))
        .and_where(Expr::col((file::Entity, F::TaskId)).eq(Expr::col((Pins, P::OuterId))))
        .and_where(F::CompletedAt.is_not_null())
        .and_where(F::RefusedAt.is_null())
        .and_where(F::LinkAddress.is_null().eq(P::TargetKind.eq("file")))
        .and_where(
            F::LinkAddress
                .is_not_null()
                .or(Expr::col((file::Entity, F::Id)).eq(Expr::col((Pins, P::VersionId)))),
        )
        .to_owned();
    Ok(Pins::find()
        .filter(P::Id.is_in(ids))
        .filter(
            P::TargetKind
                .eq("entry")
                .and(Expr::exists(entry_exists))
                .or(P::TargetKind
                    .is_in(["file", "link"])
                    .and(Expr::exists(file_exists))),
        )
        .select_only()
        .column(P::Id)
        .into_tuple()
        .all(tx)
        .await?
        .into_iter()
        .collect())
}

fn pin_scopes(row: &pin::Model, kind: PinTargetKind) -> impl Iterator<Item = Scope> {
    let scope = |kind, id| Scope { kind, id };
    [
        Some(scope(ScopeKind::Record, row.outer_id)),
        (kind != PinTargetKind::Entry).then(|| scope(ScopeKind::File, row.target_id)),
        row.version_id.map(|id| scope(ScopeKind::Version, id)),
    ]
    .into_iter()
    .flatten()
}

fn page_rows<'a>(
    visible: &[VisiblePin<'a>],
    kind: Option<PinTargetKind>,
    page: PageOptions,
    binding: &CursorBinding,
) -> Result<(Vec<PagePin<'a>>, Option<String>), PinError> {
    let after = match decode_keyset(binding, page.cursor.as_deref(), PinError::InvalidCursor)? {
        None => 0,
        Some(cursor) => {
            let SortKey::Integer(place) = cursor.sort_key else {
                return Err(PinError::InvalidCursor);
            };
            let place = usize::try_from(place)
                .ok()
                .filter(|place| *place != 0)
                .ok_or(PinError::InvalidCursor)?;
            visible
                .iter()
                .position(|(_, row)| row.id == cursor.id)
                .map_or(place, |index| index + 1)
        }
    };
    let limit = page.page_size as usize;
    let mut rows: Vec<_> = visible
        .iter()
        .copied()
        .enumerate()
        .skip(after)
        .filter(|(_, (target, _))| kind.is_none_or(|kind| kind == *target))
        .take(limit + 1)
        .map(|(index, row)| (index as i64 + 1, row))
        .collect();
    let next = if rows.len() > limit {
        rows.pop();
        rows.last()
            .map(|(place, (_, pin))| encode_keyset(binding, SortKey::Integer(*place), pin.id))
    } else {
        None
    };
    Ok((rows, next))
}

async fn hydrate(
    tx: &DatabaseTransaction,
    caller: &Caller,
    rows: &[PagePin<'_>],
) -> Result<Vec<Pin>, PinError> {
    let targets = |kind| {
        rows.iter()
            .filter(move |(_, (target, _))| *target == kind)
            .map(|(_, (_, row))| row.target_id)
    };
    let entries: HashMap<_, _> = entry::Entity::find()
        .filter(entry::Column::Id.is_in(targets(PinTargetKind::Entry)))
        .all(tx)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let files: HashMap<_, _> = file::Entity::find()
        .filter(
            file::Column::Id
                .is_in(targets(PinTargetKind::File).chain(targets(PinTargetKind::Link))),
        )
        .find_also_related(task::Entity)
        .all(tx)
        .await?
        .into_iter()
        .map(|(file, task)| (file.id, (file, task)))
        .collect();
    let ids: HashSet<_> = rows
        .iter()
        .map(|(_, (_, row))| row.pinned_by.to_string())
        .collect();
    let names = people_names(tx, &caller.tenant_id, &ids.into_iter().collect::<Vec<_>>()).await?;
    rows.iter()
        .map(|&(place, (kind, row))| {
            Ok(Pin {
                place,
                target: render_target(kind, row.target_id, &entries, &files)?,
                version: row.version_id.map(|id| PinVersion { id, number: 1 }),
                // TODO(#757): Include the newer version when one exists.
                newer: None,
                pinned_by: PersonRef {
                    id: row.pinned_by,
                    name: names
                        .get(&row.pinned_by.to_string())
                        .cloned()
                        .ok_or_else(|| anyhow::anyhow!("Missing pin author"))?,
                },
                pinned_at: ApiTime(row.pinned_at.with_timezone(&Utc)),
            })
        })
        .collect()
}

type FileTarget = (file::Model, Option<task::Model>);

fn render_target(
    kind: PinTargetKind,
    id: Uuid,
    entries: &HashMap<Uuid, entry::Model>,
    files: &HashMap<Uuid, FileTarget>,
) -> Result<PinTarget, PinError> {
    let missing = || anyhow::anyhow!("Missing pin target");
    let (key, path, name) = if kind == PinTargetKind::Entry {
        let entry = entries.get(&id).ok_or_else(missing)?;
        (
            format_key(KeyKind::Knowledge, entry.number),
            Some(entry.path.clone()),
            resolved_display_name(entry),
        )
    } else {
        let (file, task) = files.get(&id).ok_or_else(missing)?;
        let path = task
            .as_ref()
            .zip(file.file_name.as_ref())
            .map(|(task, name)| format!("{}/{name}", format_key(KeyKind::Task, task.number)));
        (
            format_key(KeyKind::File, file.number),
            path,
            file_display_name(file),
        )
    };
    Ok(PinTarget {
        kind,
        id: id.to_string(),
        key,
        path,
        // TODO(#1181): Read the target's short link.
        short_link: None,
        name,
    })
}
