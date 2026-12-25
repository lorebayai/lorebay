use lorebay_core::CallerError;
use lorebay_http::{
    CALLER_ACCOUNT_DELETED, CALLER_ACCOUNT_STOPPED, NOT_FOUND_GENERIC, SERVER_INTERNAL,
};
use lorebay_messages::Message;
use lorebay_types::Secret;
use sea_orm::{DbErr, TransactionTrait};
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::domain::access::AccessError;
use crate::problem::{
    PROFILE_EMAIL_UNAVAILABLE, SIGN_UP_NOT_ALLOWED, SIGN_UP_PROVIDER_EMAIL_UNVERIFIED,
    email_unavailable_message, sign_up_not_allowed_message,
    sign_up_provider_email_unverified_message,
};
use crate::sign_up_policy::{SignUpError, check_sign_up};

mod email;
pub(crate) mod ensure_account;
mod events;
mod second_step;
pub(crate) mod sessions;
pub(crate) mod usernames;

pub(crate) use events::{AccountEvent, AccountEventKind, append_account_event};
pub use events::{LinkedEvent, SignInEvent};
pub use second_step::{BrowserSession, ChangedSession, SecondStepPass};
pub use sessions::{EndedSessions, SessionsEnd};

/// The account operations an outside identity platform's adapter calls in process, as the server.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AccountInbound {
    state: AuthState,
}

/// An outside identity as its platform reports it.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OutsideAccount {
    pub issuer: String,
    pub subject: String,
    #[builder(default = None)]
    pub email: Option<String>,
    /// Whether the platform verified `email`.
    #[builder(default = false)]
    pub email_verified: bool,
    #[builder(default = None)]
    pub name: Option<String>,
    /// The platform's own username, which the suggestion prefers.
    #[builder(default = None)]
    pub username: Option<String>,
}

/// A refusal or failure of an inbound account operation.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum InboundError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error("{}", self.message().english())]
    EmailUnavailable,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("not found")]
    NotFound,
    #[error("{}", self.message().english())]
    ProviderEmailUnverified,
    #[error("{}", self.message().english())]
    SignUpNotAllowed,
}

impl AccountInbound {
    pub fn new(state: AuthState) -> Self {
        Self { state }
    }

    /// Whether the policy lets the address make an account, given the setup link a sign-up carries.
    pub async fn get_sign_up_policy(
        &self,
        email: &str,
        code: Option<&Secret<String>>,
    ) -> Result<(), InboundError> {
        let transaction = self.state.database.connection().begin().await?;
        check_sign_up(&self.state, &transaction, email, code).await?;
        transaction.commit().await?;
        Ok(())
    }
}

impl InboundError {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::EmailUnavailable => email_unavailable_message(),
            Self::ProviderEmailUnverified => sign_up_provider_email_unverified_message(),
            Self::SignUpNotAllowed => sign_up_not_allowed_message(),
            Self::AccountDeleted | Self::Internal(_) | Self::NotFound => Message::default(),
        }
    }

    /// The stable problem code for the adapter.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::AccountDeleted => CALLER_ACCOUNT_DELETED.code,
            Self::AccountStopped => CALLER_ACCOUNT_STOPPED.code,
            Self::EmailUnavailable => PROFILE_EMAIL_UNAVAILABLE.code,
            Self::Internal(_) => SERVER_INTERNAL.code,
            Self::NotFound => NOT_FOUND_GENERIC.code,
            Self::ProviderEmailUnverified => SIGN_UP_PROVIDER_EMAIL_UNVERIFIED.code,
            Self::SignUpNotAllowed => SIGN_UP_NOT_ALLOWED.code,
        }
    }
}

impl From<AccessError> for InboundError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::AccountStopped => Self::AccountStopped,
            AccessError::Database(error) => error.into(),
            AccessError::Internal(error) => Self::Internal(error),
            error => Self::Internal(error.into()),
        }
    }
}

impl From<DbErr> for InboundError {
    fn from(error: DbErr) -> Self {
        Self::Internal(error.into())
    }
}

impl From<SignUpError> for InboundError {
    fn from(error: SignUpError) -> Self {
        match error {
            SignUpError::Internal(error) => Self::Internal(error),
            SignUpError::NotAllowed => Self::SignUpNotAllowed,
        }
    }
}
