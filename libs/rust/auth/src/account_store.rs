use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_http::IdempotencyKey;
use lorebay_problem::{ErrorCode, Problem};
use lorebay_types::{Secret, Unsupported};
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::{Config, DatabaseAccounts};

pub const SETUP_LINK_NOT_OFFERED: ErrorCode = ErrorCode {
    code: "setup_link.not_offered",
    status: 409,
    title: "Setup links not offered",
    exit_code: 1,
};

/// Holds each account's credential and its lifecycle.
pub trait AccountStore: Send + Sync {
    fn capabilities(&self) -> AccountStoreCapabilities;

    fn change_email<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        email: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    /// Returns the account ID when the password matches the username's account.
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

    /// Ends the account's other sessions at the platform after Core commits its own sign-out.
    fn end_other_sessions<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        session_id: &'a str,
        key: IdempotencyKey,
    ) -> BoxFuture<'a, Result<(), AccountChangeError>>;

    /// Says whether the server runs the flow, hands it to the identity platform, or does not offer it.
    fn flow_mode(&self, flow: AccountFlow) -> Option<FlowMode>;

    fn second_step<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<SecondStep>>;

    fn set_password<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        password: Secret<String>,
    ) -> BoxFuture<'a, Result<()>>;

    fn start_recovery<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        email: &'a str,
    ) -> BoxFuture<'a, Result<()>>;
}

#[derive(Debug, Error)]
pub enum AccountChangeError {
    #[error("the account store could not make the change")]
    PlatformFailure,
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
    #[error("{org}'s people come from its Users file, so Lorebay gives no setup links here.")]
    SetupLinksNotOffered { org: String },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlowMode {
    Hosted,
    Run,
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

impl From<AccountStoreError> for Problem {
    fn from(error: AccountStoreError) -> Self {
        match error {
            AccountStoreError::SetupLinksNotOffered { .. } => Self::builder()
                .code(SETUP_LINK_NOT_OFFERED)
                .detail(error.to_string())
                .build(),
        }
    }
}

pub fn default_account_store(_config: &Config) -> Arc<dyn AccountStore> {
    Arc::new(DatabaseAccounts::default())
}

pub(crate) fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    ready(Err(Unsupported("account store").into())).boxed()
}
