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
pub use read::list_pins;

mod purge;
mod read;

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
    #[error("Space not found.")]
    NotFound,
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
