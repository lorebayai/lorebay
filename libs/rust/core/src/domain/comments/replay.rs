use super::read::render_one;
use super::record::open_record;
use super::write::require_author;
use super::{
    Comment, CommentCall, CommentCallIds, CommentError, CommentReplay, check_comment_caller,
};
use crate::domain::space_access::{SpaceAccessError, check_caller_namespace};
use crate::operation::OperationAccess;
use crate::repository::CommentRepository;
use crate::{Caller, LibraryState, WriteOperation};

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
    state
        .run_server_read(async |handle| {
            let open =
                open_record(OperationAccess::Read(handle), state, caller, call.target).await?;
            let comment_id = match (call.operation, call.number) {
                (WriteOperation::AddComment, None) => None,
                (WriteOperation::DeleteComment | WriteOperation::EditComment, Some(number))
                    if number > 0 =>
                {
                    let row = CommentRepository::builder()
                        .connection(handle.transaction())
                        .build()
                        .by_number(open.key, number)
                        .await?
                        .filter(|row| open.version_visible(row.version_id))
                        .filter(|row| {
                            row.state == "live" || call.operation == WriteOperation::DeleteComment
                        })
                        .ok_or(CommentError::NotFound)?;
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
            let open =
                open_record(OperationAccess::Read(handle), state, caller, replay.target).await?;
            open.writable()?;
            let tx = handle.transaction();
            let row = CommentRepository::builder()
                .connection(tx)
                .build()
                .by_id(open.key, replay.comment_id)
                .await?
                .filter(|row| open.version_visible(row.version_id))
                .filter(|row| match replay.operation {
                    WriteOperation::AddComment | WriteOperation::EditComment => row.state == "live",
                    WriteOperation::DeleteComment => row.state == "deleted",
                    _ => false,
                })
                .ok_or(CommentError::NotFound)?;
            require_author(tx, caller, &open, &row).await?;
            render_one(tx, caller, &open, row).await
        })
        .await
}
