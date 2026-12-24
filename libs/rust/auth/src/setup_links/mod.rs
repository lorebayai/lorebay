use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_core::{ActorChannel, CallerError, PersonError, SetupLinkSpaceOffer};
use lorebay_http::{
    CALLER_ACCOUNT_DELETED, CALLER_ACCOUNT_STOPPED, IDEMPOTENCY_IN_PROGRESS,
    IDEMPOTENCY_KEY_EXPIRED, IDEMPOTENCY_KEY_REUSED, IdempotencyError, NOT_FOUND_GENERIC,
    SERVER_INTERNAL, VALIDATION_FAILED,
};
use lorebay_types::Secret;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::problem::{PERSON_SETUP_LINK_CHANGED, SETUP_LINK_ENDED};
use crate::{OrgRole, SETUP_LINK_NOT_OFFERED};

mod accept;
mod confirm;
mod host;
mod issue;
mod read;
mod spaces;
mod used;

pub(crate) use accept::{Acceptance, SetupLinkJoined as Joined, accept_setup_link};
pub use accept::{SetupLinkAccepted, SetupLinkJoined, preview_add_person};
pub(crate) use confirm::{CONFIRM_LINK_ROUTE, ConfirmLinkError, create_confirm_link};
pub use confirm::{ConfirmLinkSend, confirm_link_email_in, confirm_link_send_in};
pub use host::accept_setup_link_in_transaction;
pub(crate) use issue::give_account_link;
pub use issue::{
    create_setup_link, create_setup_link_in_transaction, give_setup_link, setup_link_address,
};
pub(crate) use read::{SetupLinkAcceptanceMode, read_by_code};
pub use read::{
    SetupLinkAccount, SetupLinkView, read_setup_link_by_confirm_code_in, read_setup_link_in,
};
pub use spaces::accepted_spaces_in;
pub use used::{SetupLinkUsed, SetupLinkUsedCallback};

pub const SETUP_LINK_LIFETIME: Duration = Duration::from_secs(72 * 3600);
/// A setup link given a longer lifetime is refused as `InvalidLifetime`.
pub const SETUP_LINK_MAX_LIFETIME: Duration = Duration::from_secs(30 * 24 * 3600);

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
}

/// A setup link as a Host gives it; it names no account and resets nothing.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewSetupLink {
    pub tenant_id: Uuid,
    pub role: OrgRole,
    #[builder(default = None)]
    pub email: Option<String>,
    #[builder(default = SETUP_LINK_LIFETIME)]
    pub lifetime: Duration,
    /// The spaces it adds its person to, at most `identity.setup_link_space_limit`.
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
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", CallerError::AccountStopped)]
    AccountStopped,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("This link changed since you opened it. Check it again.")]
    Changed,
    #[error("This setup link was used or has expired. Ask for a new one.")]
    Ended,
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Give a valid email address.")]
    InvalidEmail,
    #[error("The lifetime must be greater than zero and at most 30 days.")]
    InvalidLifetime,
    #[error("A setup link names each of its organization's spaces once.")]
    InvalidSpaces,
    #[error("Not found")]
    NotFound,
    #[error("{org}'s people come from its Users file, so Lorebay gives no setup links here.")]
    NotOffered { org: String },
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error("{name}'s org is only for {name}, so no one else can join it.")]
    PersonalNamespace { name: String },
    #[error("A setup link can name at most {limit} spaces.")]
    TooManySpaces { limit: usize },
}

impl SetupLinkError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::AccountDeleted => CALLER_ACCOUNT_DELETED.code,
            Self::AccountStopped => CALLER_ACCOUNT_STOPPED.code,
            Self::Caller(error) => error.code(),
            Self::Changed => PERSON_SETUP_LINK_CHANGED.code,
            Self::Ended => SETUP_LINK_ENDED.code,
            Self::Idempotency(IdempotencyError::InProgress) => IDEMPOTENCY_IN_PROGRESS.code,
            Self::Idempotency(IdempotencyError::KeyExpired) => IDEMPOTENCY_KEY_EXPIRED.code,
            Self::Idempotency(IdempotencyError::KeyReused) => IDEMPOTENCY_KEY_REUSED.code,
            Self::Idempotency(IdempotencyError::Database(_)) | Self::Internal(_) => {
                SERVER_INTERNAL.code
            }
            Self::Idempotency(IdempotencyError::TooManyItems)
            | Self::InvalidEmail
            | Self::InvalidLifetime
            | Self::InvalidSpaces
            | Self::TooManySpaces { .. } => VALIDATION_FAILED.code,
            Self::NotFound => NOT_FOUND_GENERIC.code,
            Self::NotOffered { .. } => SETUP_LINK_NOT_OFFERED.code,
            Self::Person(error) => error.code(),
            Self::PersonalNamespace { .. } => "tenant.personal_namespace",
        }
    }
}
