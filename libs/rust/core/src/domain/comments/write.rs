use std::collections::BTreeMap;
use std::slice::from_ref;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, Set};
use serde_json::json;
use uuid::Uuid;

use super::super::id::primary_key;
use super::super::people::people_names;
use super::super::stored::{require_stored_id, stored_time};
use super::read::{live_visible, render_one};
use super::record::{OpenRecord, open_record, outer_id};
use super::{
    COMMENT_BODY_LIMIT, Comment, CommentCallIds, CommentEdit, CommentError, CommentTarget,
    CommentWrite, NewComment, SpaceAccessError, check_comment_caller,
};
use crate::entity::{space_comment, space_comment_target};
use crate::operation::{object_ref, object_refs};
use crate::repository::{CommentRepository, CommentTargetRepository, lock_comments};
use crate::{CallTarget, Caller, TextSanitizer, Write, WriteOperation, lock_tenant_for_write};

pub async fn add_comment(
    write: &mut Write<'_>,
    caller: &Caller,
    target: CommentTarget<'_>,
    input: NewComment,
    expected: &CommentCallIds,
) -> Result<CommentWrite, CommentError> {
    let operation = WriteOperation::AddComment;
    let open = open_for_write(write, caller, target, operation, expected).await?;
    if expected.comment_id.is_some() {
        return Err(CommentError::NotFound);
    }
    let tx = write.transaction();
    let now = stored_time(write.now_millis()?)?;
    let counter = lock_new_target(tx, &open, now).await?;
    open.writable()?;
    let version = open.version_for_add(input.version)?;
    let thread = reply_thread(tx, &open, input.reply_to).await?;
    let (body, removed) = clean_body(input.body)?;
    let number = counter.next_number;
    let next = number
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Comment number overflow"))?;
    CommentTargetRepository::builder()
        .connection(tx)
        .build()
        .update(
            open.key,
            space_comment_target::ActiveModel {
                next_number: Set(next),
                updated_at: Set(now),
                ..counter.into()
            },
        )
        .await?;
    let row = insert_comment(
        tx,
        &open,
        require_stored_id(caller.person_id())?,
        now,
        CommentInsert {
            version,
            number,
            thread,
            body,
        },
    )
    .await?;
    let comment = render_and_record(write, caller, &open, row, operation).await?;
    Ok(CommentWrite { comment, removed })
}

pub async fn edit_comment(
    write: &mut Write<'_>,
    caller: &Caller,
    target: CommentTarget<'_>,
    edit: CommentEdit,
    expected: &CommentCallIds,
) -> Result<CommentWrite, CommentError> {
    let operation = WriteOperation::EditComment;
    let open = open_for_write(write, caller, target, operation, expected).await?;
    let tx = write.transaction();
    let repo = CommentRepository::builder().connection(tx).build();
    let row = held_comment(tx, &open, expected).await?;
    if row.number != edit.number {
        return Err(CommentError::NotFound);
    }
    require_author(tx, caller, &open, &row).await?;
    let (body, removed) = clean_body(edit.body)?;
    if row.body.as_deref() == Some(body.as_str()) {
        let comment = render_one(tx, caller, &open, row).await?;
        write.finish_without_record();
        return Ok(CommentWrite { comment, removed });
    }
    let now = stored_time(write.now_millis()?)?;
    let row = repo
        .update(
            open.key,
            row.id,
            space_comment::ActiveModel {
                body: Set(Some(body)),
                edited_at: Set(Some(now)),
                updated_at: Set(now),
                ..row.into()
            },
        )
        .await?;
    let comment = render_and_record(write, caller, &open, row, operation).await?;
    Ok(CommentWrite { comment, removed })
}

pub async fn delete_comment(
    write: &mut Write<'_>,
    caller: &Caller,
    target: CommentTarget<'_>,
    expected: &CommentCallIds,
) -> Result<(), CommentError> {
    let operation = WriteOperation::DeleteComment;
    let open = open_for_write(write, caller, target, operation, expected).await?;
    let tx = write.transaction();
    let row = held_comment(tx, &open, expected).await?;
    require_author(tx, caller, &open, &row).await?;
    let now = stored_time(write.now_millis()?)?;
    let row = CommentRepository::builder()
        .connection(tx)
        .build()
        .update(
            open.key,
            row.id,
            space_comment::ActiveModel {
                body: Set(None),
                state: Set("deleted".to_owned()),
                deleted_at: Set(Some(now)),
                updated_at: Set(now),
                ..row.into()
            },
        )
        .await?;
    record_event(write, caller, &open, &row, operation);
    Ok(())
}

pub(super) async fn require_author(
    tx: &DatabaseTransaction,
    caller: &Caller,
    open: &OpenRecord,
    row: &space_comment::Model,
) -> Result<(), CommentError> {
    let author_id = row.author_id.to_string();
    if caller.person_id() == author_id {
        return Ok(());
    }
    let mut names = people_names(tx, &caller.tenant_id, from_ref(&author_id)).await?;
    let author = names
        .remove(&author_id)
        .ok_or_else(|| anyhow::anyhow!("Missing comment author"))?;
    Err(CommentError::NotAuthor {
        author,
        label: open.label.clone(),
        number: row.number,
    })
}

struct CommentInsert {
    version: Option<super::CommentVersion>,
    number: i64,
    thread: Option<Uuid>,
    body: String,
}

async fn lock_new_target(
    tx: &DatabaseTransaction,
    open: &OpenRecord,
    now: DateTimeWithTimeZone,
) -> Result<space_comment_target::Model, CommentError> {
    let targets = CommentTargetRepository::builder().connection(tx).build();
    targets
        .ensure(space_comment_target::ActiveModel {
            record_kind: Set(open.key.kind.to_owned()),
            record_id: Set(open.key.record_id),
            tenant_id: Set(open.key.tenant_id),
            space_id: Set(open.space.space.id),
            outer_id: Set(open.outer_id),
            next_number: Set(1),
            created_at: Set(now),
            updated_at: Set(now),
        })
        .await?;
    targets.lock(open.key).await?.ok_or(CommentError::NotFound)
}

async fn insert_comment(
    tx: &DatabaseTransaction,
    open: &OpenRecord,
    author_id: Uuid,
    now: DateTimeWithTimeZone,
    input: CommentInsert,
) -> Result<space_comment::Model, CommentError> {
    Ok(CommentRepository::builder()
        .connection(tx)
        .build()
        .insert(space_comment::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(open.key.tenant_id),
            space_id: Set(open.space.space.id),
            record_kind: Set(open.key.kind.to_owned()),
            record_id: Set(open.key.record_id),
            outer_id: Set(open.outer_id),
            version_id: Set(input.version.and_then(|version| version.id)),
            version_number: Set(input.version.map(|version| version.number)),
            number: Set(input.number),
            thread_id: Set(input.thread),
            author_id: Set(author_id),
            body: Set(Some(input.body)),
            state: Set("live".to_owned()),
            created_at: Set(now),
            updated_at: Set(now),
            edited_at: Set(None),
            deleted_at: Set(None),
        })
        .await?)
}

async fn open_for_write(
    write: &mut Write<'_>,
    caller: &Caller,
    target: CommentTarget<'_>,
    operation: WriteOperation,
    expected: &CommentCallIds,
) -> Result<OpenRecord, CommentError> {
    check_comment_caller(write.state(), caller)?;
    write
        .begin_operation(caller, operation, CallTarget::Space(target.space))
        .await??;
    let tx = write.transaction();
    // Archive and restore lock the tenant before any child lock.
    lock_tenant_for_write(tx, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let outer = outer_id(tx, caller, target).await?;
    lock_comments(tx, tenant, outer).await?;
    let open = open_record(write.access(), write.state(), caller, target).await?;
    if open.outer_id != outer
        || open.key.record_id != expected.record_id
        || open.space.space.id != expected.space_id
    {
        return Err(CommentError::NotFound);
    }
    Ok(open)
}

async fn held_comment(
    tx: &DatabaseTransaction,
    open: &OpenRecord,
    expected: &CommentCallIds,
) -> Result<space_comment::Model, CommentError> {
    let target = CommentTargetRepository::builder()
        .connection(tx)
        .build()
        .lock(open.key)
        .await?;
    open.writable()?;
    let id = expected
        .comment_id
        .filter(|_| target.is_some())
        .ok_or(CommentError::NotFound)?;
    CommentRepository::builder()
        .connection(tx)
        .build()
        .by_id(open.key, id)
        .await?
        .filter(|row| live_visible(open, row))
        .ok_or(CommentError::NotFound)
}

async fn reply_thread(
    tx: &DatabaseTransaction,
    open: &OpenRecord,
    number: Option<i64>,
) -> Result<Option<Uuid>, CommentError> {
    let Some(number) = number else {
        return Ok(None);
    };
    let row = CommentRepository::builder()
        .connection(tx)
        .build()
        .by_number(open.key, number)
        .await?
        .filter(|row| live_visible(open, row))
        .ok_or(CommentError::NotFound)?;
    Ok(Some(row.thread_id.unwrap_or(row.id)))
}

fn clean_body(mut body: String) -> Result<(String, Vec<String>), CommentError> {
    if body.contains('\0') {
        return Err(CommentError::Nul);
    }
    let mut sanitizer = TextSanitizer::new();
    sanitizer.clean(&mut body, "the comment");
    if body.trim().is_empty() {
        return Err(CommentError::Blank);
    }
    let actual = body.chars().count();
    if actual > COMMENT_BODY_LIMIT {
        return Err(CommentError::TooLong { actual });
    }
    Ok((body, sanitizer.into_removals()))
}

async fn render_and_record(
    write: &mut Write<'_>,
    caller: &Caller,
    open: &OpenRecord,
    row: space_comment::Model,
    operation: WriteOperation,
) -> Result<Comment, CommentError> {
    record_event(write, caller, open, &row, operation);
    render_one(write.transaction(), caller, open, row).await
}

fn record_event(
    write: &mut Write<'_>,
    caller: &Caller,
    open: &OpenRecord,
    row: &space_comment::Model,
    operation: WriteOperation,
) {
    let mut refs = object_refs("comment", row.id, Some(row.space_id));
    refs.outermost = Some(object_ref(open.record.kind.outer_kind(), open.outer_id));
    refs.version = open.version(row).map(|version| version.number);
    let mut metadata = BTreeMap::from([
        ("record_kind".into(), json!(open.key.kind)),
        ("record_id".into(), json!(open.key.record_id)),
        ("comment_number".into(), json!(row.number)),
    ]);
    if let Some(id) = row.version_id {
        metadata.insert("version_id".into(), json!(id));
    }
    write.record_metadata(operation, &caller.tenant_id, vec![refs], metadata);
}
