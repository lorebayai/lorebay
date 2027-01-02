use lorebay_messages::{Message, Value, message};
use sea_orm::DbErr;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::previews::browser_only_refusal;
use crate::{
    ActorChannel, Caller, CallerError, HOME_SURFACE, LibraryState, SpaceAccessError, TenantError,
    messages,
};

pub use kinds::{HomeFilters, WidgetKindEntry, WidgetKinds};
pub(super) use kinds::{WidgetLocation, offers};
pub use purge::home_purge_functions;
pub use read::get_home_layout;
pub use templates::{HomeTemplate, TemplateWidget};
pub use write::{
    HomePinTarget, LayoutChange, NewWidget, PinChange, SavedWidget, add_home_open,
    change_home_layout, change_home_pins, change_home_template, create_home_layout,
    hide_home_suggestion, restore_home_layout,
};

mod kinds;
mod purge;
mod read;
mod save;
mod target;
mod templates;
mod write;

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HomeWidget {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub kind: String,
    pub size: String,
    #[schema(value_type = Option<String>, format = "uuid", required = true)]
    pub from_space: Option<Uuid>,
    pub filters: HomeFilters,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HomePinKind {
    Entry,
    Goal,
}

impl HomePinKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Entry => "entry",
            Self::Goal => "goal",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PinObject {
    pub kind: HomePinKind,
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HomePin {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub object: PinObject,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HomeLayout {
    pub revision: i64,
    pub template: String,
    pub widgets: Vec<HomeWidget>,
    pub pins: Vec<HomePin>,
}

/// The Home answer every read and write gives; `layout` is null before the first visit.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Home {
    #[schema(required = true)]
    pub layout: Option<HomeLayout>,
    pub setup_line: bool,
    #[schema(required = true)]
    pub suggestion: Option<String>,
    pub gallery_suggestions: Vec<String>,
    #[schema(value_type = Vec<HomeTemplate>)]
    pub templates: &'static [HomeTemplate],
}

#[derive(Debug, Error)]
pub enum HomeError {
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
    #[error("{}", self.message().english())]
    Invalid {
        field: &'static str,
        message: Message,
    },
    #[error("{}", self.message().english())]
    LayoutChanged,
    #[error("{}", self.message().english())]
    NotFound,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("{}", self.message().english())]
    TooManyPins(usize),
    #[error("{}", self.message().english())]
    TooManyWidgets(usize),
    #[error("{}", self.message().english())]
    Unsupported,
}

impl HomeError {
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::BrowserOnly(detail) => detail.clone(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::Invalid { message, .. } => message.clone(),
            Self::LayoutChanged => message!(messages, "home-layout-changed"),
            Self::NotFound => message!(messages, "core-not-found-generic"),
            Self::Tenant(error) => error.message(),
            Self::TooManyPins(most) => {
                message!(messages, "home-too-many-pins", count = count(*most))
            }
            Self::TooManyWidgets(most) => {
                message!(messages, "home-too-many-widgets", count = count(*most))
            }
            Self::Unsupported => message!(messages, "core-server-feature-unsupported-home"),
        }
    }
}

fn count(most: usize) -> Value {
    Value::Count(i64::try_from(most).unwrap_or(i64::MAX))
}

fn invalid(field: &'static str, message: Message) -> HomeError {
    HomeError::Invalid { field, message }
}

/// Home is Display state, so only the web session of a person reads or writes it.
pub fn require_home(state: &LibraryState, caller: &Caller) -> Result<(), HomeError> {
    if !state.settings().released.contains(HOME_SURFACE) {
        return Err(HomeError::Unsupported);
    }
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Err(HomeError::BrowserOnly(browser_only_refusal(state)));
    }
    Ok(())
}
