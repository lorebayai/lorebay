use lorebay_http::ApiTime;
use lorebay_messages::{Message, Value, message};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::comments::PersonRef;
use crate::entity::space_knowledge;
use crate::repository::PinRepository;
use crate::{CallerError, PageSizeError, SpaceAccessError, messages};

pub use purge::pin_purge_functions;
pub(super) use purge::purge_file_version_pins;
pub use read::list_pins;
pub(super) use replay::authorize_pin_write;
pub use replay::{
    check_pin_call, check_pin_namespace, prepare_pin_add, prepare_pin_record, replay_pin,
    replay_pin_remove,
};
pub use write::{add_pin, move_pin, remove_pin};

mod purge;
mod read;
mod replay;
pub(in crate::domain) mod target;
mod write;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PinTargetKind {
    Entry,
    File,
    Goal,
    Link,
    LiveView,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PinTarget {
    pub kind: PinTargetKind,
    pub id: String,
    pub key: String,
    #[schema(required = true)]
    pub path: Option<String>,
    #[schema(required = true)]
    pub short_link: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PinVersion {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub number: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Pin {
    pub place: i64,
    pub target: PinTarget,
    #[schema(required = true)]
    pub version: Option<PinVersion>,
    #[schema(required = true)]
    pub newer: Option<i64>,
    pub pinned_by: PersonRef,
    pub pinned_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PinPage {
    pub count: u64,
    pub items: Vec<Pin>,
    #[schema(required = true)]
    pub next_cursor: Option<String>,
}

/// Resolved identities bound to a keyed pin write.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PinCallIds {
    pub space_id: Uuid,
    pub target_id: Uuid,
}

#[derive(Debug, Error)]
pub enum PinError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{}", self.message().english())]
    EntryRemoved,
    #[error("{}", self.message().english())]
    InOpenProposal { name: String },
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    InvalidCursor,
    #[error("{}", self.message().english())]
    InvalidLimit(PageSizeError),
    #[error("{}", self.message().english())]
    InvalidTarget(Message),
    #[error("{}", self.message().english())]
    InvalidVersion,
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    NotOffered,
    #[error("{}", self.message().english())]
    NotPinned { target: String, space: String },
    #[error("{}", self.message().english())]
    PlaceOutOfRange { space: String, count: i64 },
    #[error("{}", self.message().english())]
    Unsupported,
}

impl PinError {
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::EntryRemoved => message!(messages, "knowledge-entry-removed"),
            Self::InOpenProposal { name } => message!(
                messages,
                "pin-in-open-proposal",
                name = Value::Text(name.clone())
            ),
            Self::InvalidCursor => message!(messages, "core-validation-failed-cursor"),
            Self::InvalidLimit(error) => {
                let largest = Value::Count(error.largest.into());
                message!(
                    messages,
                    "core-validation-failed-pin-limit",
                    largest = largest
                )
            }
            Self::InvalidTarget(detail) => detail.clone(),
            Self::InvalidVersion => message!(messages, "core-validation-failed-pin-version"),
            Self::NotFound => message!(messages, "core-not-found-generic-record"),
            Self::NotOffered => message!(messages, "pin-not-offered"),
            Self::NotPinned { target, space } => message!(
                messages,
                "pin-not-pinned",
                target = Value::Text(target.clone()),
                space = Value::Text(space.clone()),
            ),
            Self::PlaceOutOfRange { space, count } => message!(
                messages,
                "pin-place-out-of-range",
                space = Value::Text(space.clone()),
                count = Value::Count(*count),
            ),
            Self::Unsupported => message!(messages, "core-server-feature-unsupported-pins"),
        }
    }
}

pub(super) async fn remove_entry_pins(
    tx: &DatabaseTransaction,
    entry: &space_knowledge::Model,
) -> Result<(), DbErr> {
    PinRepository(tx)
        .delete_for_entry((entry.tenant_id, entry.space_id), entry.id)
        .await
}
