use std::slice::from_ref;

use super::read::render_one;
use super::record::{open_record, open_removal_record};
use super::write::require_author;
use super::{
    Comment, CommentCall, CommentCallIds, CommentError, CommentReplay, check_comment_caller,
};
use crate::domain::space_access::{SpaceAccessError, check_caller_namespace};
use crate::operation::{OperationAccess, OperationHandle};
use crate::repository::CommentRepository;
use crate::{CallTarget, Caller, LibraryState, WriteOperation};

/// Checks the namespace before applying the person-only restriction.
pub async fn check_comment_namespace(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
) -> Result<(), CommentError> {
    state
        .run_server_read(async |handle| {
            check_caller_namespace(handle.transaction(), caller, namespace)
                .await
                .map_err(SpaceAccessError::from)?;
            check_comment_caller(state, caller)
        })
        .await
}

/// Resolves the record and optional comment to the IDs bound to an idempotency key.
pub async fn prepare_comment_call(
    state: &LibraryState,
    caller: &Caller,
    call: CommentCall<'_>,
) -> Result<CommentCallIds, CommentError> {
    check_comment_caller(state, caller)?;
    let target = CallTarget::Space(call.target.space);
    state
        .run_read(caller, call.operation, target, async |handle| {
            let mut open = open_for_call(handle, state, caller, call).await?;
            let comment_id = match (call.operation, call.number) {
                (WriteOperation::AddComment, None) => None,
                (
                    WriteOperation::DeleteComment
                    | WriteOperation::EditComment
                    | WriteOperation::RemoveComment,
                    Some(number),
                ) if number > 0 => {
                    let tx = handle.transaction();
                    let row = CommentRepository::builder()
                        .connection(tx)
                        .build()
                        .by_number(open.key, number)
                        .await?
                        .filter(|row| match call.operation {
                            WriteOperation::DeleteComment => row.state != "text_removed",
                            _ => row.state != "deleted",
                        })
                        .ok_or(CommentError::NotFound)?;
                    open.resolve_comment_versions(tx, from_ref(&row), None)
                        .await?;
                    if !open.version_visible(&row) {
                        return Err(CommentError::NotFound);
                    }
                    Some(row.id)
                }
                _ => return Err(CommentError::NotFound),
            };
            Ok(CommentCallIds {
                space_id: open.space.space.id,
                record_id: open.key.record_id,
                comment_id,
            })
        })
        .await
}

/// Answers a recorded write from the comment's current row, under current access rules.
pub async fn replay_comment(
    state: &LibraryState,
    caller: &Caller,
    replay: CommentReplay<'_>,
) -> Result<Comment, CommentError> {
    check_comment_caller(state, caller)?;
    state
        .run_server_read(async |handle| {
            let mut open = open_for_call(
                handle,
                state,
                caller,
                CommentCall {
                    target: replay.target,
                    operation: replay.operation,
                    number: None,
                },
            )
            .await?;
            open.writable()?;
            let tx = handle.transaction();
            let row = CommentRepository::builder()
                .connection(tx)
                .build()
                .by_id(open.key, replay.comment_id)
                .await?
                .filter(|row| match replay.operation {
                    WriteOperation::AddComment => row.state != "deleted",
                    WriteOperation::EditComment => row.state != "deleted",
                    WriteOperation::DeleteComment => row.state == "deleted",
                    WriteOperation::RemoveComment => row.state == "text_removed",
                    _ => false,
                })
                .ok_or(CommentError::NotFound)?;
            open.resolve_comment_versions(tx, from_ref(&row), None)
                .await?;
            if !open.version_visible(&row) {
                return Err(CommentError::NotFound);
            }
            if replay.operation != WriteOperation::RemoveComment {
                require_author(tx, caller, &open, &row).await?;
            }
            if replay.operation == WriteOperation::EditComment {
                open.require_editable(&row)?;
            }
            render_one(tx, caller, &open, row).await
        })
        .await
}

async fn open_for_call(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    caller: &Caller,
    call: CommentCall<'_>,
) -> Result<super::record::OpenRecord, CommentError> {
    let access = OperationAccess::Read(handle);
    if call.operation == WriteOperation::RemoveComment {
        open_removal_record(access, state, caller, call.target).await
    } else {
        open_record(access, state, caller, call.target).await
    }
}
