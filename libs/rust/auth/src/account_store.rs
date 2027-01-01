use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_core::CallerError;
use lorebay_http::{ApiTime, IdempotencyKey};
use lorebay_messages::{Message, message};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_types::{Secret, Unsupported};
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::problem::{email_unavailable_message, setup_links_not_offered_message};
use crate::{DatabaseAccounts, messages};

pub const SETUP_LINK_NOT_OFFERED: ErrorCode = ErrorCode {
    code: "setup_link.not_offered",
    status: 409,
    title: "Setup links not offered",
    exit_code: 1,
};

/// Holds each account's credential and its lifecycle.
pub trait AccountStore: Send + Sync {
    fn capabilities(&self) -> AccountStoreCapabilities;

    /// The identity provider that keeps these accounts, when named by the store.
    fn provider_display_name(&self) -> Option<&str> {
        None
    }

    /// A hosted store answers a repeat with the same key using its first settled outcome.
    #[expect(
        clippy::too_many_arguments,
        reason = "hosted account stores take credential, account, input, session, key and reason"
    )]
    fn change_email<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        email: &'a str,
        session_id: Option<&'a str>,
        key: IdempotencyKey,
        reason: EmailChangeReason,
    ) -> BoxFuture<'a, Result<EmailChange, AccountChangeError>>;

    /// Returns the account ID when the password matches the username's account.
    /// A Host store that checks passwords orders its sign-ins and password changes itself.
    fn check_password<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        username: &'a str,
        password: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<String>>>;

    /// Returns the new account's ID.
    fn create<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account: NewAccount,
    ) -> BoxFuture<'a, Result<String>>;

    /// Returns the database account store whose adapters the server needs to bind.
    fn database_accounts(self: Arc<Self>) -> Option<Arc<DatabaseAccounts>> {
        None
    }

    /// Deletes the identity at its platform; the job may call it again for one already gone, which must succeed.
    fn delete<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        identity: &'a OutsideIdentity,
    ) -> BoxFuture<'a, Result<()>>;

    /// Which addresses of the account's pending change to `new_address` have opened their link.
    /// May ask the platform; asked only while a change is pending. `credential` is the browser
    /// session's bearer, `None` for CLI sign-ins and personal tokens. The default answers none.
    fn email_change_confirmed<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account_id: &'a str,
        _new_address: &'a str,
    ) -> BoxFuture<'a, Result<Vec<EmailChangeAddress>>> {
        ready(Ok(Vec::new())).boxed()
    }

    /// Ends the account's other sessions at the platform after Core commits its own sign-out.
    fn end_other_sessions<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        session_id: &'a str,
        key: IdempotencyKey,
    ) -> BoxFuture<'a, Result<(), AccountChangeError>>;

    /// Says whether the server runs the flow, hands it to the identity platform, or does not offer it.
    fn flow_mode(&self, flow: AccountFlow) -> Option<FlowMode>;

    /// Asked at least once on every browser request: answer from data the host holds, never over the network.
    fn second_step<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<SecondStep>>;

    /// A hosted store answers a repeat with the same key using its first settled outcome.
    #[expect(
        clippy::too_many_arguments,
        reason = "hosted account stores take credential, account, input, session, key and reason"
    )]
    fn set_password<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        password: Secret<String>,
        session_id: Option<&'a str>,
        key: IdempotencyKey,
        reason: PasswordChangeReason,
    ) -> BoxFuture<'a, Result<EndedCounts, AccountChangeError>>;

    fn start_recovery<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        email: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    /// The ways the account signs in; `PlatformFailure` when the read can't complete.
    fn ways_to_sign_in<'a>(
        &'a self,
        account_id: &'a str,
    ) -> BoxFuture<'a, Result<WaysToSignIn, AccountChangeError>>;
}

/// Every variant except `Unsettled` is final.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum AccountChangeError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error("{}", self.message().english())]
    EmailUnavailable,
    /// `kept` is how long the key's outcome was kept: `IdempotencyKey::kept`.
    #[error("This request key expired. Start the change again.")]
    KeyExpired { kept: Duration },
    #[error("This request key was already used for another change.")]
    KeyReused,
    /// No more email changes until `retry_at`; nothing was sent.
    #[error("Too many changes were asked for.")]
    Limited {
        retry_after: Duration,
        retry_at: ApiTime,
    },
    #[error("This account was not found.")]
    NotFound,
    #[error("{}", .sentence.english())]
    PasswordRule { sentence: Message },
    #[error("{}", self.message().english())]
    PasswordUnchanged,
    /// A definite store or platform failure.
    #[error("The account store could not make the change.")]
    PlatformFailure,
    #[error("{}", self.message().english())]
    ProviderSignInRequired,
    /// The outcome is unknown; repeat the call with the same key.
    #[error("The change outcome is unknown; repeat it with the same key.")]
    Unsettled,
    #[error("This account store does not offer this change.")]
    Unsupported,
}

impl AccountChangeError {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::EmailUnavailable => email_unavailable_message(),
            Self::PasswordRule { sentence } => sentence.clone(),
            Self::PasswordUnchanged => message!(messages, "password-unchanged"),
            Self::ProviderSignInRequired => message!(messages, "session-provider-sign-in-required"),
            Self::AccountDeleted
            | Self::KeyExpired { .. }
            | Self::KeyReused
            | Self::Limited { .. }
            | Self::NotFound
            | Self::PlatformFailure
            | Self::Unsettled
            | Self::Unsupported => Message::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountFeature {
    EmailChange,
    EmailVerified,
    Password,
    Recovery,
    SecondStep,
    SetupLinks,
    SignUp,
    UsernameChange,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountFlow {
    EmailChange,
    Recovery,
    SessionToken,
    SignUp,
    SocialSignIn,
}

#[derive(Clone, Debug, Error)]
pub enum AccountStoreError {
    #[error("{}", self.message().english())]
    SetupLinksNotOffered { org: String },
}

impl AccountStoreError {
    /// The refusal's words for a person reading it.
    pub fn message(&self) -> Message {
        match self {
            Self::SetupLinksNotOffered { org } => setup_links_not_offered_message(org),
        }
    }
}

/// One address of a pending email change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmailChangeAddress {
    Current,
    New,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmailChangeReason {
    Profile,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlowMode {
    Hosted,
    Run,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PasswordChangeReason {
    Recovery,
    Settings,
    SetupLink,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SecondStep {
    Off,
    Passed,
    Required,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AccountStoreCapabilities {
    pub features: Vec<AccountFeature>,
    /// Whether a `run` sign-up sends a confirmation link.
    #[builder(default = true)]
    pub confirmation_link: bool,
}

/// Addresses sent email-change links: new only, current then new, or none when nothing is due.
#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EmailChange {
    pub addresses: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EndedCounts {
    pub browsers: u64,
    pub cli_sign_ins: u64,
    pub tokens: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LinkedIdentity {
    pub id: String,
    pub provider: String,
    pub address: String,
    pub linked_at: DateTime<Utc>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewAccount {
    pub username: String,
    pub email: Option<String>,
    pub password: Option<Secret<String>>,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OutsideIdentity {
    pub issuer: String,
    pub subject: String,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PasswordWay {
    /// None when the store keeps no password change time.
    pub set_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WaysToSignIn {
    pub password: Option<PasswordWay>,
    pub identities: Vec<LinkedIdentity>,
}

impl From<AccountStoreError> for Problem {
    fn from(error: AccountStoreError) -> Self {
        match error {
            error @ AccountStoreError::SetupLinksNotOffered { .. } => Self::builder()
                .code(SETUP_LINK_NOT_OFFERED)
                .detail(error.message())
                .build(),
        }
    }
}

pub fn default_account_store() -> Arc<dyn AccountStore> {
    Arc::new(DatabaseAccounts::default())
}

pub(crate) fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    ready(Err(Unsupported("account store").into())).boxed()
}

pub(crate) fn refuse_change<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T, AccountChangeError>> {
    ready(Err(AccountChangeError::Unsupported)).boxed()
}
