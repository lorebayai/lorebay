use lorebay_http::ApiTime;
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::key::{KeyKind, is_key_shaped};
use super::space_access::SpaceAccessError;
use crate::{Caller, CallerError, LibraryState, WriteOperation};

pub use purge::comment_purge_functions;
pub use read::list_comments;
pub use record::refuse_request_comments;
pub(super) use record::require_removal_owner;
pub use replay::{check_comment_namespace, prepare_comment_call, replay_comment};
pub use write::{add_comment, delete_comment, edit_comment, remove_comment};

pub(super) mod mentions;
mod purge;
mod read;
mod record;
pub(super) use record::lock_task_pins_and_comments;
mod replay;
mod write;

const COMMENT_BODY_LIMIT: usize = 5000;
const COMMENT_STORED_BODY_LIMIT: usize = 120_000;

#[derive(Clone, Copy, Debug)]
pub enum CommentRecordRef<'a> {
    Entry(&'a str),
    File(&'a str),
    Proposal(&'a str),
    Result(&'a str),
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CommentRecordKind {
    Entry,
    File,
    Proposal,
    Result,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CommentState {
    Deleted,
    Live,
    TextRemoved,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentTarget<'a> {
    pub space: &'a str,
    pub record: CommentRecordRef<'a>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewComment {
    pub body: String,
    #[builder(default = None)]
    pub reply_to: Option<i64>,
    #[builder(default = None)]
    pub version: Option<i64>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentEdit {
    pub number: i64,
    pub body: String,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentCall<'a> {
    pub operation: WriteOperation,
    pub target: CommentTarget<'a>,
    pub number: Option<i64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentCallIds {
    pub space_id: Uuid,
    pub record_id: Uuid,
    pub comment_id: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentReplay<'a> {
    pub target: CommentTarget<'a>,
    pub operation: WriteOperation,
    pub comment_id: Uuid,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentRecordIds {
    pub kind: CommentRecordKind,
    pub id: String,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentVersion {
    #[schema(value_type = Option<String>, format = "uuid", required = true)]
    pub id: Option<Uuid>,
    pub number: i64,
    pub is_latest: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRef {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentMention {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub username: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Comment {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub number: i64,
    #[schema(required = true)]
    pub thread: Option<i64>,
    pub record: CommentRecordIds,
    #[schema(required = true)]
    pub version: Option<CommentVersion>,
    pub author: PersonRef,
    pub state: CommentState,
    #[schema(required = true)]
    pub body: Option<String>,
    pub mentions: Vec<CommentMention>,
    pub created_at: ApiTime,
    #[schema(required = true)]
    pub edited_at: Option<ApiTime>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed_by: Option<PersonRef>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed_at: Option<ApiTime>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentPage {
    pub count: u64,
    pub items: Vec<Comment>,
    #[schema(required = true)]
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentWrite {
    pub comment: Comment,
    pub removed: Vec<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentRemoval {
    pub comment: Comment,
    pub erasure_entry_id: Option<Uuid>,
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum CommentError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error("Write a comment.")]
    Blank,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("Confirm that this comment's text can't be brought back.")]
    ConfirmRequired { number: i64, label: String },
    #[error(transparent)]
    Database(#[from] sea_orm::DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("The comment cursor is invalid.")]
    InvalidCursor,
    #[error("Comment {number} on {label} is {author}'s; only {author} can change it.")]
    NotAuthor {
        author: String,
        label: String,
        number: i64,
    },
    #[error("Not found.")]
    NotFound,
    #[error("Comments go on files, Knowledge entries and proposals, and task results.")]
    NotOffered,
    #[error("A comment cannot contain a NUL character.")]
    Nul,
    #[error("An Owner removed the text of comment {number} on {label}, so it can't be edited.")]
    TextRemoved { number: i64, label: String },
    #[error("A comment holds up to 5,000 characters; yours has {}.", super::format_count(*actual))]
    TooLong { actual: usize },
    #[error("This server does not offer comments.")]
    Unsupported,
    #[error("Viewers in {space} can read comments but not write them.")]
    ViewerWrite { space: String },
}

impl CommentRecordKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Entry => "entry",
            Self::File => "file",
            Self::Proposal => "proposal",
            Self::Result => "result",
        }
    }

    const fn outer_kind(self) -> &'static str {
        match self {
            Self::Entry | Self::Proposal => "knowledge",
            Self::File | Self::Result => "task",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum EntryCommentRoute<'a> {
    Collection,
    Item(&'a str),
    Text(&'a str),
}

/// Matches the comment suffix of a Knowledge entry addressed by its key.
pub fn entry_comment_address(rest: &str) -> Option<(String, EntryCommentRoute<'_>)> {
    let (key, suffix) = rest.split_once('/')?;
    if !is_key_shaped(KeyKind::Knowledge, key) {
        return None;
    }
    let route = match suffix.split_once('/') {
        None if suffix == "comments" => EntryCommentRoute::Collection,
        Some(("comments", item)) => match item.split_once('/') {
            None if !item.is_empty() => EntryCommentRoute::Item(item),
            Some((number, "text")) if !number.is_empty() => EntryCommentRoute::Text(number),
            _ => return None,
        },
        _ => return None,
    };
    Some((key.to_ascii_uppercase(), route))
}

fn check_comment_caller(state: &LibraryState, caller: &Caller) -> Result<(), CommentError> {
    if !state.settings().released.contains(crate::COMMENTS_SURFACE) {
        return Err(CommentError::Unsupported);
    }
    caller.person()?;
    Ok(())
}
