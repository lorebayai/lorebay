use lorebay_http::ApiTime;
use lorebay_storage::{Scope as ErasureScope, ScopeKind};
use sea_orm::DbErr;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::comments::PersonRef;
use super::previews::browser_only_refusal;
use crate::entity::space;
use crate::{
    ActorChannel, Caller, CallerError, HomeFilters, LibraryState, OVERVIEW_SURFACE,
    SpaceAccessError,
};

pub use purge::space_layout_purge_functions;
pub use read::get_space_layout;
pub use write::{LayoutSave, change_space_layout, change_space_template, restore_space_layout};

mod purge;
mod read;
mod templates;
mod write;

const OVERVIEW_PAGE: &str = "overview";

/// A space's shared layout for one page; a space that saved none reads its default template.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceLayout {
    pub page: String,
    #[schema(required = true)]
    pub template: Option<String>,
    pub widgets: Vec<LayoutWidget>,
    /// 0 for a layout never saved.
    pub revision: i64,
    #[schema(required = true)]
    pub saved_by: Option<PersonRef>,
    #[schema(value_type = Option<String>, format = "date-time", required = true)]
    pub saved_at: Option<ApiTime>,
    /// The reader's Get started card; null where they have none.
    #[schema(value_type = Option<Object>, required = true)]
    pub setup_card: Option<()>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct LayoutWidget {
    /// Null on a layout never saved and on a widget a save adds.
    #[schema(value_type = Option<String>, format = "uuid")]
    pub instance_id: Option<Uuid>,
    pub kind: String,
    pub size: String,
    #[serde(default)]
    pub filters: HomeFilters,
}

#[derive(Debug, Error)]
pub enum SpaceLayoutError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error("{0}")]
    BrowserOnly(String),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{message}")]
    Invalid {
        field: &'static str,
        message: &'static str,
    },
    #[error("{} changed the layout {ago}.", saved_by.name)]
    LayoutChanged {
        saved_by: PersonRef,
        saved_at: ApiTime,
        ago: String,
        revision: i64,
    },
    #[error("Space layouts are unavailable.")]
    Unsupported,
}

fn invalid(field: &'static str, message: &'static str) -> SpaceLayoutError {
    SpaceLayoutError::Invalid { field, message }
}

/// A shared layout is Display state, so only a person's web session reads or writes it.
pub fn require_space_layouts(
    state: &LibraryState,
    caller: &Caller,
) -> Result<(), SpaceLayoutError> {
    if !state.settings().released.contains(OVERVIEW_SURFACE) {
        return Err(SpaceLayoutError::Unsupported);
    }
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Err(SpaceLayoutError::BrowserOnly(browser_only_refusal(state)));
    }
    Ok(())
}

// Erasures of these hide the layout before their purge removes it.
fn scopes(space: &space::Model) -> [ErasureScope; 2] {
    [
        ErasureScope {
            kind: ScopeKind::Tenant,
            id: space.tenant_id,
        },
        ErasureScope {
            kind: ScopeKind::Space,
            id: space.id,
        },
    ]
}
