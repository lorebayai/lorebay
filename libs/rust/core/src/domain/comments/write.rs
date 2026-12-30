use std::collections::BTreeMap;
use std::slice::from_ref;

use lorebay_storage::{
    Erasure, ErasureCause, ErasureRecord, PurgeClass, Scope, ScopeKind, erase,
    unjournaled_entry_for_scope,
};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, Set};
use serde_json::json;
use uuid::Uuid;

use super::super::id::primary_key;
use super::super::people::people_names;
use super::super::request_decide::database_now;
use super::super::stored::{require_stored_id, stored_time};
use super::mentions::{
    ResolvedMentions, decode_mentions, encode_mentions, recipient_ids, resolve_mentions,
};
use super::purge::{COMMENT_TEXT_REMOVAL, CommentTextRemovalPart};
use super::read::{present_visible, render_one};
use super::record::{OpenRecord, open_record, open_removal_record};
use super::{
    CommentCallIds, CommentEdit, CommentError, CommentRemoval, CommentTarget, CommentWrite,
    NewComment, SpaceAccessError, check_comment_caller,
};
use crate::entity::{space_comment, space_comment_target};
use crate::operation::{object_ref, object_refs};
use crate::repository::{CommentRepository, CommentTargetRepository};
use crate::{CallTarget, Caller, TextSanitizer, Write, WriteOperation, lock_tenant_for_write};

pub async fn add_comment(
    write: &mut Write<'_>,
    caller: &Caller,
    target: CommentTarget<'_>,
    input: NewComment,
    expected: &CommentCallIds,
) -> Result<CommentWrite, CommentError> {
    let operation = WriteOperation::AddComment;
    let mut open = open_for_write(write, caller, target, operation, expected).await?;
    if expected.comment_id.is_some() {
        return Err(CommentError::NotFound);
    }
    let tx = write.transaction();
    let now = stored_time(write.now_millis()?)?;
    let counter = lock_new_target(tx, &open, now).await?;
    open.writable()?;
    open.resolve_comment_versions(tx, &[], input.version)
        .await?;
    let version = open.version_for_add(input.version)?;
    let thread = reply_thread(tx, &mut open, input.reply_to).await?;
    let (body, removed) = clean_body(input.body)?;
    let limit = write.state().settings().core.texts.comment;
    let resolved = resolve_mentions(tx, &open, body, &[], limit).await?;
    let recipients = recipient_ids(
        write,
        caller,
        &open,
        &resolved,
        (&[], version.and_then(|v| v.id)),
    )
    .await?;
    let number = advance_target(tx, &open, counter, now).await?;
    let row = insert_comment(
        tx,
        &open,
        require_stored_id(caller.person_id())?,
        now,
        CommentInsert {
            version,
            number,
            thread,
            resolved,
        },
    )
    .await?;
    record_event(write, caller, &open, &row, (operation, &recipients));
    let comment = render_one(write.transaction(), caller, &open, row).await?;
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
    let mut open = open_for_write(write, caller, target, operation, expected).await?;
    let tx = write.transaction();
    let repo = CommentRepository::builder().connection(tx).build();
    let row = held_comment(tx, &mut open, expected).await?;
    if row.number != edit.number {
        return Err(CommentError::NotFound);
    }
    require_author(tx, caller, &open, &row).await?;
    open.require_editable(&row)?;
    let (body, removed) = clean_body(edit.body)?;
    let prior = decode_mentions(row.mentions.as_ref())?;
    let limit = write.state().settings().core.texts.comment;
    let Some(resolved) = resolve_edit(tx, &open, (&row, &prior), (body, limit)).await? else {
        let comment = render_one(tx, caller, &open, row).await?;
        write.finish_without_record();
        return Ok(CommentWrite { comment, removed });
    };
    let recipients =
        recipient_ids(write, caller, &open, &resolved, (&prior, row.version_id)).await?;
    let now = stored_time(write.now_millis()?)?;
    let row = repo
        .update(
            open.key,
            row.id,
            space_comment::ActiveModel {
                body: Set(Some(resolved.body)),
                mentions: Set(encode_mentions(&resolved.ids)),
                edited_at: Set(Some(now)),
                updated_at: Set(now),
                ..row.into()
            },
        )
        .await?;
    record_event(write, caller, &open, &row, (operation, &recipients));
    let comment = render_one(write.transaction(), caller, &open, row).await?;
    Ok(CommentWrite { comment, removed })
}

pub async fn delete_comment(
    write: &mut Write<'_>,
    caller: &Caller,
    target: CommentTarget<'_>,
    expected: &CommentCallIds,
) -> Result<(), CommentError> {
    let operation = WriteOperation::DeleteComment;
    let mut open = open_for_write(write, caller, target, operation, expected).await?;
    let tx = write.transaction();
    let row = held_comment(tx, &mut open, expected).await?;
    if row.state != "live" {
        return Err(CommentError::NotFound);
    }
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
                mentions: Set(None),
                state: Set("deleted".to_owned()),
                deleted_at: Set(Some(now)),
                updated_at: Set(now),
                ..row.into()
            },
        )
        .await?;
    record_event(write, caller, &open, &row, (operation, &[]));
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
    resolved: ResolvedMentions,
}

async fn advance_target(
    tx: &DatabaseTransaction,
    open: &OpenRecord,
    counter: space_comment_target::Model,
    now: DateTimeWithTimeZone,
) -> Result<i64, CommentError> {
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
    Ok(number)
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
            body: Set(Some(input.resolved.body)),
            mentions: Set(encode_mentions(&input.resolved.ids)),
            state: Set("live".to_owned()),
            created_at: Set(now),
            updated_at: Set(now),
            edited_at: Set(None),
            deleted_at: Set(None),
            removed_by: Set(None),
            removed_at: Set(None),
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
    // TODO(#720): Refuse personal tokens for the RemoveComment control operation.
    write
        .begin_operation(caller, operation, CallTarget::Space(target.space))
        .await??;
    let tx = write.transaction();
    // Archive and restore lock the tenant before any child lock.
    lock_tenant_for_write(tx, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let open = if operation == WriteOperation::RemoveComment {
        open_removal_record(write.access(), write.state(), caller, target).await?
    } else {
        open_record(write.access(), write.state(), caller, target).await?
    };
    if open.key.record_id != expected.record_id || open.space.space.id != expected.space_id {
        return Err(CommentError::NotFound);
    }
    Ok(open)
}

async fn held_comment(
    tx: &DatabaseTransaction,
    open: &mut OpenRecord,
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
    let row = CommentRepository::builder()
        .connection(tx)
        .build()
        .by_id(open.key, id)
        .await?
        .ok_or(CommentError::NotFound)?;
    open.resolve_comment_versions(tx, from_ref(&row), None)
        .await?;
    present_visible(open, &row)
        .then_some(row)
        .ok_or(CommentError::NotFound)
}

async fn reply_thread(
    tx: &DatabaseTransaction,
    open: &mut OpenRecord,
    number: Option<i64>,
) -> Result<Option<Uuid>, CommentError> {
    let Some(number) = number else {
        return Ok(None);
    };
    let repo = CommentRepository::builder().connection(tx).build();
    let row = repo
        .by_number(open.key, number)
        .await?
        .ok_or(CommentError::NotFound)?;
    open.resolve_comment_versions(tx, from_ref(&row), None)
        .await?;
    if !present_visible(open, &row) {
        return Err(CommentError::NotFound);
    }
    if let Some(id) = row.thread_id
        && !repo
            .by_id(open.key, id)
            .await?
            .is_some_and(|root| root.thread_id.is_none())
    {
        return Err(CommentError::NotFound);
    }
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
    Ok((body, sanitizer.into_removals()))
}

async fn resolve_edit(
    tx: &DatabaseTransaction,
    open: &OpenRecord,
    (row, prior): (&space_comment::Model, &[Uuid]),
    (body, limit): (String, usize),
) -> Result<Option<ResolvedMentions>, CommentError> {
    if row.body.as_deref() == Some(body.as_str()) {
        return Ok(None);
    }
    let resolved = resolve_mentions(tx, open, body, prior, limit).await?;
    Ok(
        (row.body.as_deref() != Some(resolved.body.as_str()) || prior != resolved.ids)
            .then_some(resolved),
    )
}

fn record_event(
    write: &mut Write<'_>,
    caller: &Caller,
    open: &OpenRecord,
    row: &space_comment::Model,
    (operation, recipients): (WriteOperation, &[Uuid]),
) {
    let mut refs = object_refs("comment", row.id, Some(row.space_id));
    refs.outermost = Some(object_ref(open.record.kind.outer_kind(), open.outer_id));
    refs.version = open.version(row).map(|version| version.number);
    let mut metadata = BTreeMap::from([
        ("record_kind".into(), json!(open.key.kind)),
        ("record_id".into(), json!(open.key.record_id)),
        ("record_key".into(), json!(open.record_key)),
        ("comment_number".into(), json!(row.number)),
    ]);
    if let Some(key) = &open.request_key {
        metadata.insert("proposal_request_key".into(), json!(key));
    }
    if !recipients.is_empty() {
        metadata.insert("recipients".into(), json!(recipients));
    }
    if let Some(id) = row.version_id {
        metadata.insert("version_id".into(), json!(id));
    }
    write.record_metadata(operation, &caller.tenant_id, vec![refs], metadata);
}

/// Clears a comment's text and registers the erasure to journal after commit.
pub async fn remove_comment(
    write: &mut Write<'_>,
    caller: &Caller,
    target: CommentTarget<'_>,
    confirm: bool,
    expected: &CommentCallIds,
) -> Result<CommentRemoval, CommentError> {
    let operation = WriteOperation::RemoveComment;
    let mut open = open_for_write(write, caller, target, operation, expected).await?;
    let tx = write.transaction();
    let row = held_comment(tx, &mut open, expected).await?;
    if !confirm {
        return Err(CommentError::ConfirmRequired {
            number: row.number,
            label: open.label,
        });
    }
    let (row, erasure) = if row.state == "text_removed" {
        let pending = unjournaled_entry_for_scope(
            tx,
            row.tenant_id,
            Scope {
                kind: ScopeKind::Record,
                id: row.id,
            },
            ErasureCause::Removal,
        )
        .await
        .map_err(anyhow::Error::from)?;
        write.finish_without_record();
        (row, pending)
    } else {
        let (row, erasure) = remove_text(write, &open, caller, row).await?;
        record_event(write, caller, &open, &row, (operation, &[]));
        (row, Some(erasure))
    };
    let erasure_entry_id = erasure.as_ref().map(|record| record.entry_id);
    if let Some(record) = erasure {
        write.record_erasure(record);
    }
    let comment = render_one(write.transaction(), caller, &open, row).await?;
    Ok(CommentRemoval {
        comment,
        erasure_entry_id,
    })
}

async fn remove_text(
    write: &Write<'_>,
    open: &OpenRecord,
    caller: &Caller,
    row: space_comment::Model,
) -> Result<(space_comment::Model, ErasureRecord), CommentError> {
    let tx = write.transaction();
    let removed_at_millis = database_now(tx).await?.timestamp_millis();
    let now = stored_time(removed_at_millis)?;
    let part = CommentTextRemovalPart {
        tenant_id: row.tenant_id,
        comment_id: row.id,
        removed_by: require_stored_id(caller.person_id())?,
        removed_at_millis,
    };
    let erasure = Erasure {
        covers_record: None,
        scope: Scope {
            kind: ScopeKind::Record,
            id: row.id,
        },
        tenant_id: Some(row.tenant_id),
        space_id: Some(row.space_id),
        cause: ErasureCause::Removal,
        class: PurgeClass::Hour,
    };
    let row = CommentRepository::builder()
        .connection(tx)
        .build()
        .update(
            open.key,
            row.id,
            space_comment::ActiveModel {
                body: Set(None),
                mentions: Set(None),
                state: Set("text_removed".to_owned()),
                removed_by: Set(Some(part.removed_by)),
                removed_at: Set(Some(now)),
                updated_at: Set(now),
                ..row.into()
            },
        )
        .await?;
    let journal = write.personal_context_erasure()?;
    let parts = BTreeMap::from([(COMMENT_TEXT_REMOVAL.into(), json!(part))]);
    let record = erase(tx, journal.registry(), &[erasure], &parts)
        .await
        .map_err(anyhow::Error::from)?;
    Ok((row, record))
}
