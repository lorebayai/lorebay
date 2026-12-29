use lorebay_http::ApiTime;
use lorebay_messages::{Message, Value, message};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::key::{KeyKind, is_key_shaped};
use super::space_access::SpaceAccessError;
use crate::{Caller, CallerError, LibraryState, WriteOperation, messages};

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

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRef {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    /// Set by comment, goal and file reads when the person has left or was removed from the tenant.
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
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
    #[schema(required = true)]
    pub removed_by: Option<PersonRef>,
    #[builder(default = None)]
    #[schema(required = true)]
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
    #[error("{}", self.message().english())]
    Blank,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("{}", self.message().english())]
    ConfirmRequired { number: i64, label: Message },
    #[error(transparent)]
    Database(#[from] sea_orm::DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    InvalidCursor,
    #[error("{}", self.message().english())]
    NotAuthor {
        author: String,
        label: Message,
        number: i64,
    },
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    NotOffered,
    #[error("{}", self.message().english())]
    Nul,
    #[error("{}", self.message().english())]
    TextRemoved { number: i64, label: Message },
    #[error("{}", self.message().english())]
    TooLong { actual: usize, limit: usize },
    #[error("{}", self.message().english())]
    Unsupported,
    #[error("{}", self.message().english())]
    ViewerWrite { space: String },
}

impl CommentError {
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::Blank => message!(messages, "core-validation-failed-comment-blank"),
            Self::Caller(error) => error.message(),
            Self::ConfirmRequired { .. } => {
                message!(messages, "core-validation-failed-comment-confirm")
            }
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::InvalidCursor => message!(messages, "core-validation-failed-comment-cursor"),
            Self::NotAuthor {
                author,
                label,
                number,
            } => message!(
                messages,
                "comment-not-author",
                author = Value::Text(author.clone()),
                label = Value::Message(label.clone()),
                number = Value::Count(*number),
            ),
            Self::NotFound => message!(messages, "core-not-found-generic-comment"),
            Self::NotOffered => message!(messages, "comment-not-offered"),
            Self::Nul => message!(messages, "core-validation-failed-comment-nul"),
            Self::TextRemoved { number, label } => message!(
                messages,
                "core-comment-text-removed",
                number = Value::Count(*number),
                label = Value::Message(label.clone()),
            ),
            Self::TooLong { actual, limit } => message!(
                messages,
                "comment-too-long",
                actual = Value::Number(i64::try_from(*actual).unwrap_or(i64::MAX)),
                limit = Value::Number(i64::try_from(*limit).unwrap_or(i64::MAX)),
            ),
            Self::Unsupported => message!(messages, "core-server-feature-unsupported-comments"),
            Self::ViewerWrite { space } => message!(
                messages,
                "core-access-role-not-allowed-comment-viewer",
                space = Value::Text(space.clone()),
            ),
        }
    }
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
