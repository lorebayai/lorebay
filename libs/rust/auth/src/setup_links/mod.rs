use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_core::{
    ActorChannel, CallerError, PersonError, SetupLinkSpaceOffer, SpaceRole, TenantError,
};
use lorebay_http::{
    CALLER_ACCOUNT_DELETED, CALLER_ACCOUNT_STOPPED, IDEMPOTENCY_IN_PROGRESS,
    IDEMPOTENCY_KEY_EXPIRED, IDEMPOTENCY_KEY_REUSED, IDEMPOTENCY_NOT_RECORDED, IdempotencyError,
    NOT_FOUND_GENERIC, SERVER_INTERNAL, VALIDATION_FAILED,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::Secret;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::problem::{
    PERSON_SETUP_LINK_CHANGED, SETUP_LINK_ENDED, setup_links_not_offered_message,
};
use crate::{OrgRole, SETUP_LINK_NOT_OFFERED, messages};

mod accept;
mod confirm;
mod host;
mod issue;
mod read;
mod reset;
mod spaces;
mod used;

pub(crate) use accept::{Acceptance, SetupLinkJoined as Joined, accept_setup_link};
pub use accept::{SetupLinkAccepted, SetupLinkJoined, preview_add_person};
pub(crate) use confirm::{CONFIRM_LINK_ROUTE, ConfirmLinkError, create_confirm_link};
pub use confirm::{ConfirmLinkSend, confirm_link_email_in, confirm_link_send_in};
pub use host::{accept_setup_link_in_transaction, end_setup_links_in};
pub(crate) use issue::give_account_link;
pub use issue::{
    create_setup_link, create_setup_link_in_transaction, give_setup_link, setup_link_address,
};
pub(crate) use read::{SetupLinkAcceptanceMode, read_by_code};
pub use read::{
    SetupLinkAccount, SetupLinkView, live_setup_link_ids_in, read_setup_link_by_confirm_code_in,
    read_setup_link_in,
};
pub(crate) use reset::{AccountLinkError, ResetAccount, reset_account_by_link};
pub use spaces::{accepted_spaces_in, setup_link_offers_in};
pub use used::{SetupLinkUsed, SetupLinkUsedCallback};

/// A signed-in account's offer and actual channel, supplied by a trusted Host.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkAcceptance {
    pub account_id: Uuid,
    pub tenant_id: Uuid,
    pub link: Uuid,
    pub revision: i32,
    #[builder(default = None)]
    pub code: Option<Secret<String>>,
    pub channel: ActorChannel,
    /// Further Open spaces for a new or returning member, in the Host's order.
    #[builder(default = Vec::new())]
    pub spaces: Vec<Uuid>,
    /// Caps each newly granted space role in this acceptance.
    #[builder(default = None)]
    pub space_role_ceiling: Option<SpaceRole>,
}

/// A setup link as a Host gives it; it names no account and resets nothing.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewSetupLink {
    pub tenant_id: Uuid,
    pub role: OrgRole,
    #[builder(default = None)]
    pub email: Option<String>,
    /// How long it works, at most `sign_in.advanced.links.longest_setup`; `sign_in.setup_link`
    /// when none.
    #[builder(default = None)]
    pub lifetime: Option<Duration>,
    /// The spaces it adds its person to, at most
    /// `sign_in.advanced.links.setup_spaces`.
    /// None keeps a renewed link's list.
    #[builder(default = None)]
    pub spaces: Option<Vec<SetupLinkSpaceOffer>>,
    /// Signals additional Host offer changes; a changed role or space list also raises the revision once.
    #[builder(default = false)]
    pub offer_changed: bool,
    /// The person who gave it, or none for the server.
    #[builder(default = None)]
    pub issued_by: Option<Uuid>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkGiven {
    pub id: Uuid,
    /// The code, on a new link only.
    pub code: Option<Secret<String>>,
    pub revision: i32,
    pub expires_at: DateTime<Utc>,
    /// Whether this live renewal changed its effective offer; false for a new link.
    #[builder(default = false)]
    pub offer_changed: bool,
}

#[derive(Debug, Error)]
pub enum SetupLinkError {
    #[error("{}", self.message().english())]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("{}", self.message().english())]
    Changed,
    #[error("{}", self.message().english())]
    Ended,
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    InvalidEmail,
    #[error("{}", self.message().english())]
    InvalidLifetime { max: Duration },
    #[error("{}", self.message().english())]
    InvalidSpaces,
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    NotOffered { org: String },
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error("{}", self.message().english())]
    PersonalNamespace { name: String },
    #[error("{}", self.message().english())]
    TooManySpaces { limit: usize },
}

impl SetupLinkError {
    /// The refusal's words; empty for failures answered as server errors.
    pub fn message(&self) -> Message {
        match self {
            Self::AccountDeleted => CallerError::AccountDeleted.message(),
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::Caller(error) => error.message(),
            Self::Changed => message!(messages, "person-setup-link-changed"),
            Self::Ended => message!(messages, "setup-link-ended-link"),
            Self::Idempotency(error) => error.message(),
            Self::Internal(_) => Message::default(),
            Self::InvalidEmail => message!(messages, "auth-validation-failed-setup-link-email"),
            Self::InvalidLifetime { max } => message!(
                messages,
                "auth-validation-failed-setup-link-lifetime",
                max = MessageValue::Duration(*max)
            ),
            Self::InvalidSpaces => message!(messages, "auth-validation-failed-setup-link-spaces"),
            Self::NotFound => message!(messages, "auth-not-found-generic-short"),
            Self::NotOffered { org } => setup_links_not_offered_message(org),
            Self::Person(error) => error.message(),
            Self::PersonalNamespace { name } => {
                TenantError::PersonalNamespace { name: name.clone() }.message()
            }
            Self::TooManySpaces { limit } => message!(
                messages,
                "auth-validation-failed-setup-link-too-many-spaces",
                limit = MessageValue::Count(i64::try_from(*limit).unwrap_or(i64::MAX))
            ),
        }
    }

    pub const fn code(&self) -> &'static str {
        match self {
            Self::AccountDeleted => CALLER_ACCOUNT_DELETED.code,
            Self::AccountStopped => CALLER_ACCOUNT_STOPPED.code,
            Self::Caller(error) => error.code(),
            Self::Changed => PERSON_SETUP_LINK_CHANGED.code,
            Self::Ended => SETUP_LINK_ENDED.code,
            Self::Idempotency(IdempotencyError::InProgress) => IDEMPOTENCY_IN_PROGRESS.code,
            Self::Idempotency(IdempotencyError::KeyExpired(_)) => IDEMPOTENCY_KEY_EXPIRED.code,
            Self::Idempotency(IdempotencyError::KeyReused) => IDEMPOTENCY_KEY_REUSED.code,
            Self::Idempotency(IdempotencyError::NotRecorded) => IDEMPOTENCY_NOT_RECORDED.code,
            Self::Idempotency(IdempotencyError::Database(_)) | Self::Internal(_) => {
                SERVER_INTERNAL.code
            }
            Self::Idempotency(IdempotencyError::TooManyItems)
            | Self::InvalidEmail
            | Self::InvalidLifetime { .. }
            | Self::InvalidSpaces
            | Self::TooManySpaces { .. } => VALIDATION_FAILED.code,
            Self::NotFound => NOT_FOUND_GENERIC.code,
            Self::NotOffered { .. } => SETUP_LINK_NOT_OFFERED.code,
            Self::Person(error) => error.code(),
            Self::PersonalNamespace { .. } => "tenant.personal_namespace",
        }
    }
}
