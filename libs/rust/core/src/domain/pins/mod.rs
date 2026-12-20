use lorebay_http::ApiTime;
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::comments::PersonRef;
use crate::entity::space_knowledge;
use crate::repository::PinRepository;
use crate::{CallerError, SpaceAccessError};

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
mod target;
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
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Send a cursor this list returned.")]
    InvalidCursor,
    #[error("Choose a limit from 1 to 100.")]
    InvalidLimit,
    #[error("{0}")]
    InvalidTarget(&'static str),
    #[error("Choose one positive file version.")]
    InvalidVersion,
    #[error("Record not found.")]
    NotFound,
    #[error("Pins hold goals, Knowledge entries, live views, files and links.")]
    NotOffered,
    #[error("{target} isn't pinned in {space}.")]
    NotPinned { target: String, space: String },
    #[error("{space} has {count} {}; choose a place from 1 to {count}.", if *count == 1 { "pin" } else { "pins" })]
    PlaceOutOfRange { space: String, count: i64 },
    #[error("Pins are unavailable.")]
    Unsupported,
}

pub(super) async fn remove_entry_pins(
    tx: &DatabaseTransaction,
    entry: &space_knowledge::Model,
) -> Result<(), DbErr> {
    PinRepository(tx)
        .delete_for_entry(entry.space_id, entry.id)
        .await
}
