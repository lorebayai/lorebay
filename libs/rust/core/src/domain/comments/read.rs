use std::collections::{HashMap, HashSet};

use chrono::Utc;
use lorebay_http::ApiTime;
use lorebay_types::SortKey;
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::super::people::people_names;
use super::record::{OpenRecord, open_record};
use super::{
    Comment, CommentError, CommentPage, CommentState, CommentTarget, PersonRef,
    check_comment_caller,
};
use crate::entity::space_comment::Model;
use crate::operation::OperationAccess;
use crate::repository::{CommentRepository, CommentThreadSize};
use crate::{CallTarget, Caller, LibraryState, PageOptions};

/// Lists complete threads in ascending order of their first comment's number.
pub async fn list_comments(
    state: &LibraryState,
    caller: &Caller,
    target: CommentTarget<'_>,
    page: PageOptions,
) -> Result<CommentPage, CommentError> {
    check_comment_caller(state, caller)?;
    page.validate().map_err(|_| CommentError::InvalidCursor)?;
    state
        .run_read(
            caller,
            "list_comments",
            CallTarget::Space(target.space),
            async |handle| {
                let open =
                    open_record(OperationAccess::Read(handle), state, caller, target).await?;
                read_page(handle.transaction(), caller, &open, page).await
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
    let names = people_names(tx, &caller.tenant_id, &[row.author_id.to_string()]).await?;
    render(open, row, thread, &names)
}

pub(super) fn live_visible(open: &OpenRecord, row: &Model) -> bool {
    row.state == "live" && open.version_visible(row.version_id)
}

fn render(
    open: &OpenRecord,
    row: Model,
    thread: Option<i64>,
    names: &HashMap<String, String>,
) -> Result<Comment, CommentError> {
    let live = live_visible(open, &row);
    let name = names
        .get(&row.author_id.to_string())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing comment author"))?;
    Ok(Comment {
        id: row.id,
        number: row.number,
        thread,
        record: open.record.clone(),
        version: if live {
            open.version(row.version_id)
        } else {
            None
        },
        author: PersonRef {
            id: row.author_id,
            name,
        },
        state: if live {
            CommentState::Live
        } else {
            CommentState::Deleted
        },
        body: if live { row.body } else { None },
        mentions: Vec::new(),
        created_at: ApiTime(row.created_at.with_timezone(&Utc)),
        edited_at: row.edited_at.map(|time| ApiTime(time.with_timezone(&Utc))),
    })
}

async fn read_page(
    tx: &DatabaseTransaction,
    caller: &Caller,
    open: &OpenRecord,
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
    let sizes = repo
        .thread_sizes(open.key, &versions, open.unversioned())
        .await?;
    let count = sizes.iter().map(|thread| thread.size.unsigned_abs()).sum();
    let (selected, has_more) = choose_threads(sizes, after, page.page_size);
    let next_cursor = selected
        .last()
        .filter(|_| has_more)
        .map(|thread| encode_keyset(&binding, SortKey::Integer(thread.number), thread.id));
    let ids: Vec<_> = selected.iter().map(|thread| thread.id).collect();
    let rows = repo
        .thread_rows(open.key, &ids, &versions, open.unversioned())
        .await?;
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
    let authors: HashSet<_> = rows.iter().map(|row| row.author_id.to_string()).collect();
    let names = people_names(
        tx,
        &caller.tenant_id,
        &authors.into_iter().collect::<Vec<_>>(),
    )
    .await?;
    rows.into_iter()
        .map(|row| {
            let thread = row.thread_id.and_then(|id| numbers.get(&id).copied());
            render(open, row, thread, &names)
        })
        .collect()
}
