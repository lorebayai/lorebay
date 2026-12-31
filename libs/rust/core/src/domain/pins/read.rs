use std::collections::{HashMap, HashSet};

use chrono::Utc;
use lorebay_http::ApiTime;
use lorebay_storage::{ScopeKind, non_removal_tombstones};
use lorebay_types::{CursorBinding, SortKey};
use sea_orm::sea_query::{
    Alias, Asterisk, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Order, Query,
    SelectStatement, WindowStatement,
};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, FromQueryResult, QueryFilter,
    QuerySelect,
};
use uuid::Uuid;

use super::super::agent_files::file_display_name;
use super::super::key::{KeyKind, format_key};
use super::super::knowledge::resolved_display_name;
use super::super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::super::space_access::{READ_ROLES, check_space, read_operation_allowed};
use super::{PersonRef, Pin, PinError, PinPage, PinTarget, PinTargetKind, PinVersion};
use crate::entity::{
    space_agent_file as file, space_agent_file_version as version, space_knowledge as entry,
    space_pin as pin, space_task as task,
};
use crate::repository::{PinLockRepository, published_attachment_condition};
use crate::{
    CallTarget, Caller, LibraryState, OperationAccess, PINS_SURFACE, PageOptions, encode_task_id,
    people_names,
};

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
    page.validate(state.settings().core.pages.largest)
        .map_err(PinError::InvalidLimit)?;
    state
        .run_read(
            caller,
            "list_pins",
            CallTarget::Space(space),
            async |handle| {
                let tx = handle.transaction();
                let authorized =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                let space_id = authorized.space.id;
                if PinLockRepository(tx)
                    .scope_gone(authorized.space.tenant_id, space_id)
                    .await
                    .map_err(anyhow::Error::from)?
                {
                    return Err(PinError::NotFound);
                }
                let binding = cursor_binding(format!("pins:{space_id}:{kind:?}"), 1, caller);
                let anchors = decode_anchors(&binding, page.cursor.as_deref())?;
                let visible = visible_pins(tx, state, caller, (space, space_id)).await?;
                let (count, mut rows) =
                    page_rows(tx, visible, kind, anchors, page.page_size).await?;
                let next_cursor = next_cursor(&binding, &mut rows, page.page_size);
                Ok(PinPage {
                    count,
                    items: hydrate(tx, state.settings(), caller, &rows).await?,
                    next_cursor,
                })
            },
        )
        .await
}

fn decode_anchors(
    binding: &CursorBinding,
    encoded: Option<&str>,
) -> Result<Option<(Uuid, Option<Uuid>)>, PinError> {
    let Some(cursor) = decode_keyset(binding, encoded, PinError::InvalidCursor)? else {
        return Ok(None);
    };
    let next = match cursor.sort_key {
        SortKey::Integer(place) if place > 0 => None,
        SortKey::Text(key) => {
            let (place, id) = key.split_once(':').ok_or(PinError::InvalidCursor)?;
            if !place.parse::<i64>().is_ok_and(|place| place > 0) {
                return Err(PinError::InvalidCursor);
            }
            Some(Uuid::parse_str(id).map_err(|_| PinError::InvalidCursor)?)
        }
        _ => return Err(PinError::InvalidCursor),
    };
    Ok(Some((cursor.id, next)))
}

const VISIBLE_PLACE: &str = "visible_place";

pub(super) async fn visible_pins(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    caller: &Caller,
    (reference, id): (&str, Uuid),
) -> Result<SelectStatement, PinError> {
    let mut readable = Vec::new();
    for (operation, kinds) in [
        ("get_file", &["file", "link"][..]),
        ("get_knowledge", &["entry"][..]),
        ("get_task", &["live_view"][..]),
    ] {
        if read_operation_allowed(tx, state, caller, CallTarget::Space(reference), operation)
            .await?
        {
            readable.extend_from_slice(kinds);
        }
    }
    Ok(ranked_pins(id, &readable))
}

pub(super) async fn pin_places(
    tx: &DatabaseTransaction,
    visible: SelectStatement,
    pin_id: Uuid,
    destination: Option<i64>,
) -> Result<(i64, Option<i64>, Option<i64>), PinError> {
    use pin::Column::{Id, Place};
    let ranked = Alias::new("pins");
    let place = Expr::col((ranked.clone(), Alias::new(VISIBLE_PLACE)));
    let query = Query::select()
        .expr(Expr::col(Asterisk).count())
        .expr(Expr::case(Expr::col((ranked.clone(), Id)).eq(pin_id), place.clone()).max())
        .expr(Expr::case(place.eq(destination), Expr::col((ranked.clone(), Place))).max())
        .from_subquery(visible, ranked)
        .to_owned();
    let row = tx
        .query_one(&query)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Missing pin ranks"))?;
    Ok((
        row.try_get_by_index(0)?,
        row.try_get_by_index(1)?,
        row.try_get_by_index(2)?,
    ))
}

pub(super) async fn render_pin(
    tx: &DatabaseTransaction,
    settings: &crate::LibrarySettings,
    caller: &Caller,
    place: i64,
    row: pin::Model,
) -> Result<Pin, PinError> {
    hydrate(tx, settings, caller, &[(place, row)])
        .await?
        .pop()
        .ok_or(PinError::NotFound)
}

fn ranked_pins(space: Uuid, readable: &[&str]) -> SelectStatement {
    use pin::{Column as P, Entity as Pins};

    let keeps_scope =
        |kind, column| Expr::not_exists(non_removal_tombstones(kind, Expr::col((Pins, column))));
    Query::select()
        .columns([P::Id, P::TargetKind, P::Place])
        .expr_window_as(
            Func::cust(Alias::new("row_number")),
            WindowStatement::new().order_by(P::Place, Order::Asc).take(),
            Alias::new(VISIBLE_PLACE),
        )
        .from(Pins)
        .and_where(P::SpaceId.eq(space))
        .and_where(P::TargetKind.is_in(readable.iter().copied()))
        .and_where(existing_target())
        .and_where(keeps_scope(ScopeKind::Record, P::OuterId))
        .and_where(
            P::TargetKind
                .is_in(["entry", "live_view"])
                .or(keeps_scope(ScopeKind::File, P::TargetId)),
        )
        .and_where(keeps_scope(ScopeKind::Version, P::VersionId))
        .to_owned()
}

fn existing_target() -> Expr {
    use entry::Column as K;
    use file::Column as F;
    use pin::{Column as P, Entity as Pins};
    use task::Column as T;

    let entry_exists = Query::select()
        .column(K::Id)
        .from(entry::Entity)
        .and_where(Expr::col((entry::Entity, K::Id)).eq(Expr::col((Pins, P::TargetId))))
        .and_where(Expr::col((entry::Entity, K::SpaceId)).eq(Expr::col((Pins, P::SpaceId))))
        .and_where(K::LatestVersion.is_not_null())
        .to_owned();
    let task_exists = Query::select()
        .column(T::Id)
        .from(task::Entity)
        .and_where(Expr::col((task::Entity, T::Id)).eq(Expr::col((Pins, P::TargetId))))
        .and_where(Expr::col((task::Entity, T::SpaceId)).eq(Expr::col((Pins, P::SpaceId))))
        .to_owned();
    let file_exists = Query::select()
        .column(F::Id)
        .from(file::Entity)
        .and_where(Expr::col((file::Entity, F::Id)).eq(Expr::col((Pins, P::TargetId))))
        .and_where(Expr::col((file::Entity, F::SpaceId)).eq(Expr::col((Pins, P::SpaceId))))
        .and_where(
            Expr::col((file::Entity, F::TaskId))
                .eq(Expr::col((Pins, P::OuterId)))
                .or(Expr::col((file::Entity, F::TaskId))
                    .is_null()
                    .and(Expr::col((file::Entity, F::GoalId)).eq(Expr::col((Pins, P::OuterId)))))
                .or(F::KnowledgeId.into_expr().equals((Pins, P::OuterId))),
        )
        .cond_where(published_attachment_condition())
        .and_where(F::LinkAddress.is_null().eq(P::TargetKind.eq("file")))
        .and_where(
            F::LinkAddress
                .is_not_null()
                .and(F::CompletedAt.is_not_null())
                .or(live_pinned_version()),
        )
        .to_owned();
    P::TargetKind
        .eq("entry")
        .and(Expr::exists(entry_exists))
        .or(P::TargetKind.eq("live_view").and(Expr::exists(task_exists)))
        .or(P::TargetKind
            .is_in(["file", "link"])
            .and(Expr::exists(file_exists)))
}

fn live_pinned_version() -> Expr {
    use version::{Column as V, Entity as Versions};

    Expr::exists(
        Query::select()
            .column(V::Id)
            .from(Versions)
            .and_where(
                Expr::col((Versions, V::Id)).eq(Expr::col((pin::Entity, pin::Column::VersionId))),
            )
            .and_where(
                Expr::col((Versions, V::FileId)).eq(Expr::col((file::Entity, file::Column::Id))),
            )
            .and_where(V::CompletedAt.is_not_null())
            .and_where(V::ErasedAt.is_null())
            .to_owned(),
    )
}

type PagePin = (i64, pin::Model);

fn next_cursor(binding: &CursorBinding, rows: &mut Vec<PagePin>, limit: u64) -> Option<String> {
    if rows.len() <= limit as usize {
        return None;
    }
    let (_, next) = rows.pop()?;
    let (place, pin) = rows.last()?;
    Some(encode_keyset(
        binding,
        SortKey::Text(format!("{place}:{}", next.id)),
        pin.id,
    ))
}

async fn page_rows(
    tx: &DatabaseTransaction,
    visible: SelectStatement,
    kind: Option<PinTargetKind>,
    anchors: Option<(Uuid, Option<Uuid>)>,
    limit: u64,
) -> Result<(u64, Vec<PagePin>), PinError> {
    let query = pin_page_query(visible, kind, anchors, limit);
    let mut count = 0;
    let mut rows = Vec::new();
    for row in tx.query_all(&query).await? {
        count = row.try_get::<i64>("", "total")? as u64;
        if let Some(place) = row.try_get_by_index::<Option<i64>>(0)? {
            rows.push((place, pin::Model::from_query_result(&row, "")?));
        }
    }
    Ok((count, rows))
}

fn pin_page_query(
    visible: SelectStatement,
    kind: Option<PinTargetKind>,
    anchors: Option<(Uuid, Option<Uuid>)>,
    limit: u64,
) -> SelectStatement {
    use pin::{Column as P, Entity as Pins};

    let ranked = Alias::new("ranked_pins");
    let page = Alias::new("pin_page");
    let place = Alias::new(VISIBLE_PLACE);
    let totals = Alias::new("totals");
    let total = Query::select()
        .expr_as(Expr::col(Asterisk).count(), Alias::new("total"))
        .from(ranked.clone())
        .to_owned();
    let mut slice = Query::select();
    slice
        .column(P::Id)
        .column(place.clone())
        .from(ranked.clone())
        .order_by(place.clone(), Order::Asc)
        .limit(limit + 1);
    if let Some((after, next)) = anchors {
        slice.and_where(Expr::col(place.clone()).gte(resume_place(&ranked, after, next)));
    }
    if let Some(kind) = kind {
        slice.and_where(Expr::col(P::TargetKind).eq(kind_key(kind)));
    }
    // Keep the total even when the kind or cursor leaves the page empty.
    Query::select()
        .column((page.clone(), place.clone()))
        .column((Pins, Asterisk))
        .column((totals.clone(), Alias::new("total")))
        .from_subquery(total, totals)
        .join_subquery(JoinType::LeftJoin, slice, page.clone(), Expr::val(true))
        .left_join(
            Pins,
            Expr::col((Pins, P::Id)).eq(Expr::col((page.clone(), P::Id))),
        )
        .order_by((page, place), Order::Asc)
        .with_cte(
            CommonTableExpression::new()
                .table_name(ranked)
                .query(visible)
                .to_owned(),
        )
        .to_owned()
}

fn resume_place(ranked: &Alias, after: Uuid, next: Option<Uuid>) -> Expr {
    let place = Expr::col(Alias::new(VISIBLE_PLACE));
    let find_place = |id, expression| {
        Expr::from(
            Query::select()
                .expr(expression)
                .from(ranked.clone())
                .and_where(Expr::col(pin::Column::Id).eq(id))
                .to_owned(),
        )
    };
    let mut choices = vec![find_place(after, place.clone().add(1))];
    if let Some(next) = next {
        choices.push(find_place(next, place));
    }
    // Restart if both anchors vanished, since an old rank can skip surviving pins.
    choices.push(Expr::val(1));
    Func::coalesce(choices).into()
}

pub(super) fn kind_key(kind: PinTargetKind) -> &'static str {
    match kind {
        PinTargetKind::Entry => "entry",
        PinTargetKind::File => "file",
        PinTargetKind::Goal => "goal",
        PinTargetKind::Link => "link",
        PinTargetKind::LiveView => "live_view",
    }
}

async fn hydrate(
    tx: &DatabaseTransaction,
    settings: &crate::LibrarySettings,
    caller: &Caller,
    rows: &[PagePin],
) -> Result<Vec<Pin>, PinError> {
    let targets = |kind| {
        rows.iter()
            .filter(move |(_, row)| row.target_kind == kind_key(kind))
            .map(|(_, row)| row.target_id)
    };
    let (entries, files, tasks) = load_targets(tx, targets).await?;
    let versions = pinned_version_numbers(tx, rows).await?;
    let ids: HashSet<_> = rows
        .iter()
        .map(|(_, row)| row.pinned_by.to_string())
        .collect();
    let names = people_names(tx, &caller.tenant_id, &ids.into_iter().collect::<Vec<_>>()).await?;
    rows.iter()
        .map(|(place, row)| {
            let kind = match row.target_kind.as_str() {
                "entry" => PinTargetKind::Entry,
                "file" => PinTargetKind::File,
                "link" => PinTargetKind::Link,
                "live_view" => PinTargetKind::LiveView,
                _ => return Err(anyhow::anyhow!("Unknown pin target kind").into()),
            };
            let (version, newer) = row
                .version_id
                .and_then(|id| {
                    versions
                        .get(&id)
                        .map(|&(number, newer)| (Some(PinVersion { id, number }), newer))
                })
                .unwrap_or_default();
            Ok(Pin {
                place: *place,
                target: render_target(kind, row.target_id, settings, (&entries, &files, &tasks))?,
                version,
                newer,
                pinned_by: PersonRef {
                    id: row.pinned_by,
                    name: names
                        .get(&row.pinned_by.to_string())
                        .cloned()
                        .ok_or_else(|| anyhow::anyhow!("Missing pin author"))?,
                    former: false,
                },
                pinned_at: ApiTime(row.pinned_at.with_timezone(&Utc)),
            })
        })
        .collect()
}

type LoadedTargets = (
    HashMap<Uuid, entry::Model>,
    HashMap<Uuid, FileTarget>,
    HashMap<Uuid, task::Model>,
);

async fn load_targets<I>(
    tx: &DatabaseTransaction,
    targets: impl Fn(PinTargetKind) -> I,
) -> Result<LoadedTargets, PinError>
where
    I: Iterator<Item = Uuid>,
{
    let entries = entry::Entity::find()
        .filter(entry::Column::Id.is_in(targets(PinTargetKind::Entry)))
        .all(tx)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let files = file_targets(
        tx,
        targets(PinTargetKind::File).chain(targets(PinTargetKind::Link)),
    )
    .await?;
    let tasks = task::Entity::find()
        .filter(task::Column::Id.is_in(targets(PinTargetKind::LiveView)))
        .all(tx)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    Ok((entries, files, tasks))
}

async fn pinned_version_numbers(
    tx: &DatabaseTransaction,
    rows: &[PagePin],
) -> Result<HashMap<Uuid, (i64, Option<i64>)>, PinError> {
    use version::{Column as V, Entity as Versions};

    let newer = Alias::new("newer_version");
    let newer_number = Expr::col((newer.clone(), V::VersionNumber));
    let newest_visible = Query::select()
        .expr(newer_number.clone())
        .from_as(Versions, newer.clone())
        .and_where(Expr::col((newer.clone(), V::FileId)).eq(Expr::col((Versions, V::FileId))))
        .and_where(
            newer_number
                .clone()
                .gt(Expr::col((Versions, V::VersionNumber))),
        )
        .and_where(Expr::col((newer.clone(), V::CompletedAt)).is_not_null())
        .and_where(Expr::col((newer.clone(), V::ErasedAt)).is_null())
        .and_where(Expr::not_exists(non_removal_tombstones(
            ScopeKind::Version,
            Expr::col((newer.clone(), V::Id)),
        )))
        .order_by((newer, V::VersionNumber), Order::Desc)
        .limit(1)
        .to_owned();
    Ok(Versions::find()
        .select_only()
        .columns([V::Id, V::VersionNumber])
        .expr_as(Expr::from(newest_visible), "newer")
        .filter(V::Id.is_in(rows.iter().filter_map(|(_, row)| row.version_id)))
        .into_tuple::<(Uuid, i64, Option<i64>)>()
        .all(tx)
        .await?
        .into_iter()
        .map(|(id, number, newer)| (id, (number, newer)))
        .collect())
}

type FileTarget = (file::Model, Option<task::Model>);

async fn file_targets(
    tx: &DatabaseTransaction,
    ids: impl Iterator<Item = Uuid>,
) -> Result<HashMap<Uuid, FileTarget>, PinError> {
    Ok(file::Entity::find()
        .filter(file::Column::Id.is_in(ids))
        .find_also_related(task::Entity)
        .all(tx)
        .await?
        .into_iter()
        .map(|(file, task)| (file.id, (file, task)))
        .collect())
}

type PinTargetMaps<'a> = (
    &'a HashMap<Uuid, entry::Model>,
    &'a HashMap<Uuid, FileTarget>,
    &'a HashMap<Uuid, task::Model>,
);

fn render_target(
    kind: PinTargetKind,
    id: Uuid,
    settings: &crate::LibrarySettings,
    (entries, files, tasks): PinTargetMaps<'_>,
) -> Result<PinTarget, PinError> {
    use crate::domain::short_links::{LinkKind, short_link};
    let missing = || anyhow::anyhow!("Missing pin target");
    if kind == PinTargetKind::LiveView {
        let task = tasks.get(&id).ok_or_else(missing)?;
        return Ok(PinTarget {
            kind,
            id: encode_task_id(task.random_id),
            key: format_key(KeyKind::Task, task.number),
            path: None,
            short_link: short_link(settings, LinkKind::Task, &task.link_token),
            name: task.title.clone(),
        });
    }
    let (key, path, link, name) = if kind == PinTargetKind::Entry {
        let entry = entries.get(&id).ok_or_else(missing)?;
        (
            format_key(KeyKind::Knowledge, entry.number),
            Some(entry.path.clone()),
            short_link(settings, LinkKind::Knowledge, &entry.link_token),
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
            short_link(settings, LinkKind::File, &file.link_token),
            file_display_name(file),
        )
    };
    Ok(PinTarget {
        kind,
        id: id.to_string(),
        key,
        path,
        short_link: link,
        name,
    })
}
