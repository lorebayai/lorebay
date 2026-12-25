use lorebay_http::ApiTime;
use lorebay_messages::Message;
use sea_orm::DbErr;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::comments::PersonRef;
use super::previews::browser_only_refusal;
use super::space_access::AuthorizedSpace;
use crate::{
    ActorChannel, Caller, CallerError, HomeFilters, LibraryState, OVERVIEW_SURFACE,
    SUGGESTIONS_SURFACE, SpaceAccessError, SpaceRole,
};

pub use purge::space_layout_purge_functions;
pub use read::get_space_layout;
pub use setup_card::{
    SetupAgent, SetupCard, SetupCardAnswer, SetupCardChange, SetupCardDismissal, hide_setup_card,
};
pub(crate) use write::ago;
pub use write::{LayoutSave, change_space_layout, change_space_template, restore_space_layout};

mod purge;
mod read;
mod setup_card;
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
    /// The reader's Get started card; null for a Viewer and in an archived or held space.
    #[schema(required = true)]
    pub setup_card: Option<SetupCard>,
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
    #[error("{}", .0.english())]
    BrowserOnly(Message),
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
    #[error("Suggestions are unavailable.")]
    SuggestionsUnsupported,
    #[error("Space layouts are unavailable.")]
    Unsupported,
}

/// Only a space's Owners and Admins change its layout.
pub(super) fn require_lead(space: &AuthorizedSpace) -> Result<(), SpaceAccessError> {
    if matches!(space.role, SpaceRole::Owner | SpaceRole::Admin) {
        return Ok(());
    }
    Err(SpaceAccessError::LayoutRoleRequired {
        space: space.space.name.clone(),
    })
}

/// Dismiss for everyone is offered only where `suggestions` is released.
pub fn require_suggestions(state: &LibraryState) -> Result<(), SpaceLayoutError> {
    if !state.settings().released.contains(SUGGESTIONS_SURFACE) {
        return Err(SpaceLayoutError::SuggestionsUnsupported);
    }
    Ok(())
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
