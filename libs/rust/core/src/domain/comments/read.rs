use std::collections::HashMap;
use std::slice::from_ref;

use chrono::Utc;
use lorebay_http::ApiTime;
use lorebay_types::SortKey;
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::mentions::decode_mentions;
use super::record::{OpenRecord, open_record};
use super::{
    Comment, CommentError, CommentMention, CommentPage, CommentState, CommentTarget, PersonRef,
    check_comment_caller,
};
use crate::entity::space_comment::Model;
use crate::operation::OperationAccess;
use crate::repository::{CommentRepository, CommentThreadSize, PersonRepository};
use crate::{CallTarget, Caller, LibraryState, PageOptions};

/// Lists complete threads in ascending order of their first comment's number.
pub async fn list_comments(
    state: &LibraryState,
    caller: &Caller,
    target: CommentTarget<'_>,
    page: PageOptions,
) -> Result<CommentPage, CommentError> {
    check_comment_caller(state, caller)?;
    page.validate(state.settings().core.pages.largest)
        .map_err(|_| CommentError::InvalidCursor)?;
    state
        .run_read(
            caller,
            "list_comments",
            CallTarget::Space(target.space),
            async |handle| {
                let mut open =
                    open_record(OperationAccess::Read(handle), state, caller, target).await?;
                read_page(handle.transaction(), caller, &mut open, page).await
            },
        )
        .await
}

pub(super) async fn render_one(
    tx: &DatabaseTransaction,
    caller: &Caller,
    open: &OpenRecord,
    row: Model,
) -> Result<Comment, CommentError> {
    let thread = match row.thread_id {
        Some(id) => Some(
            CommentRepository::builder()
                .connection(tx)
                .build()
                .by_id(open.key, id)
                .await?
                .ok_or(CommentError::NotFound)?
                .number,
        ),
        None => None,
    };
    let people = comment_people(tx, caller, open, from_ref(&row)).await?;
    render(open, row, thread, &people)
}

pub(super) fn present_visible(open: &OpenRecord, row: &Model) -> bool {
    row.state != "deleted" && open.version_visible(row)
}

fn render(
    open: &OpenRecord,
    row: Model,
    thread: Option<i64>,
    people: &HashMap<Uuid, (CommentMention, bool)>,
) -> Result<Comment, CommentError> {
    let state = match (present_visible(open, &row), row.state.as_str()) {
        (true, "live") => CommentState::Live,
        (true, "text_removed") => CommentState::TextRemoved,
        _ => CommentState::Deleted,
    };
    let live = state == CommentState::Live;
    let (author, former) = people
        .get(&row.author_id)
        .ok_or_else(|| anyhow::anyhow!("Missing comment author"))?;
    Ok(Comment {
        id: row.id,
        number: row.number,
        thread,
        record: open.record.clone(),
        version: if state == CommentState::Deleted {
            None
        } else {
            open.version(&row)
        },
        author: PersonRef {
            id: row.author_id,
            name: author.name.clone(),
            former: *former,
        },
        state,
        body: if live { row.body } else { None },
        mentions: if live {
            decode_mentions(row.mentions.as_ref())?
                .into_iter()
                .filter_map(|id| people.get(&id))
                .map(|(person, _)| person.clone())
                .collect()
        } else {
            Vec::new()
        },
        created_at: ApiTime(row.created_at.with_timezone(&Utc)),
        edited_at: row.edited_at.map(|time| ApiTime(time.with_timezone(&Utc))),
        removed_by: row
            .removed_by
            .filter(|_| state == CommentState::TextRemoved)
            .map(|id| PersonRef {
                id,
                // A restored backup may predate the remover's membership in the tenant.
                name: people
                    .get(&id)
                    .map_or_else(|| "an Owner".to_owned(), |(person, _)| person.name.clone()),
                former: people.get(&id).is_some_and(|(_, former)| *former),
            }),
        removed_at: row
            .removed_at
            .filter(|_| state == CommentState::TextRemoved)
            .map(|time| ApiTime(time.with_timezone(&Utc))),
    })
}

async fn read_page(
    tx: &DatabaseTransaction,
    caller: &Caller,
    open: &mut OpenRecord,
    page: PageOptions,
) -> Result<CommentPage, CommentError> {
    let binding = cursor_binding(format!("comments:{}", open.key.record_id), 1, caller);
    let after = match decode_keyset(
        &binding,
        page.cursor.as_deref(),
        CommentError::InvalidCursor,
    )? {
        None => 0,
        Some(position) => match position.sort_key {
            SortKey::Integer(number) if number > 0 => number,
            _ => return Err(CommentError::InvalidCursor),
        },
    };
    let repo = CommentRepository::builder().connection(tx).build();
    let versions = open.version_ids();
    let filter = open.version_filter(&versions);
    let sizes = repo.thread_sizes(open.key, filter).await?;
    let count = sizes.iter().map(|thread| thread.size.unsigned_abs()).sum();
    let (selected, has_more) = choose_threads(sizes, after, page.page_size);
    let next_cursor = selected
        .last()
        .filter(|_| has_more)
        .map(|thread| encode_keyset(&binding, SortKey::Integer(thread.number), thread.id));
    let ids: Vec<_> = selected.iter().map(|thread| thread.id).collect();
    let rows = repo.thread_rows(open.key, &ids, filter).await?;
    open.resolve_comment_versions(tx, &rows, None).await?;
    let items = render_page(tx, caller, open, rows, selected).await?;
    Ok(CommentPage {
        count,
        items,
        next_cursor,
    })
}

fn choose_threads(
    sizes: Vec<CommentThreadSize>,
    after: i64,
    limit: u64,
) -> (Vec<CommentThreadSize>, bool) {
    let mut selected = Vec::new();
    let mut used = 0;
    for thread in sizes.into_iter().filter(|thread| thread.number > after) {
        used += thread.size.unsigned_abs();
        if !selected.is_empty() && used > limit {
            return (selected, true);
        }
        selected.push(thread);
    }
    (selected, false)
}

async fn render_page(
    tx: &DatabaseTransaction,
    caller: &Caller,
    open: &OpenRecord,
    mut rows: Vec<Model>,
    threads: Vec<CommentThreadSize>,
) -> Result<Vec<Comment>, CommentError> {
    let numbers: HashMap<Uuid, i64> = threads
        .into_iter()
        .map(|thread| (thread.id, thread.number))
        .collect();
    rows.sort_unstable_by_key(|row| (numbers.get(&row.thread_id.unwrap_or(row.id)), row.number));
    let people = comment_people(tx, caller, open, &rows).await?;
    rows.into_iter()
        .map(|row| {
            let thread = row.thread_id.and_then(|id| numbers.get(&id).copied());
            render(open, row, thread, &people)
        })
        .collect()
}

async fn comment_people(
    tx: &DatabaseTransaction,
    caller: &Caller,
    open: &OpenRecord,
    rows: &[Model],
) -> Result<HashMap<Uuid, (CommentMention, bool)>, CommentError> {
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row.author_id.to_string());
        if !present_visible(open, row) {
            continue;
        }
        ids.extend(row.removed_by.map(|id| id.to_string()));
        if row.state == "live" {
            ids.extend(
                decode_mentions(row.mentions.as_ref())?
                    .iter()
                    .map(Uuid::to_string),
            );
        }
    }
    Ok(PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&caller.tenant_id, &ids)
        .await?
        .into_iter()
        .map(|person| {
            let mention = CommentMention {
                id: person.id,
                username: person.username,
                name: person.name,
            };
            (person.id, (mention, person.removed_at.is_some()))
        })
        .collect())
}
