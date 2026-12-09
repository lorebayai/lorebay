use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_types::{Secret, Unsupported};
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::Config;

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

    /// Deletes the identity at its platform; the job may call it again for one already gone, which must succeed.
    fn delete<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        identity: &'a OutsideIdentity,
    ) -> BoxFuture<'a, Result<()>>;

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

// TODO(#434): replace with the database account store.
pub struct NoAccounts;

impl AccountStore for NoAccounts {
    fn capabilities(&self) -> AccountStoreCapabilities {
        AccountStoreCapabilities {
            features: Vec::new(),
        }
    }

    fn change_email<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account_id: &'a str,
        _email: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        refuse()
    }

    fn check_password<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _username: &'a str,
        _password: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        ready(Ok(None)).boxed()
    }

    fn create<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account: NewAccount,
    ) -> BoxFuture<'a, Result<String>> {
        refuse()
    }

    fn delete<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _identity: &'a OutsideIdentity,
    ) -> BoxFuture<'a, Result<()>> {
        refuse()
    }

    fn flow_mode(&self, _flow: AccountFlow) -> Option<FlowMode> {
        None
    }

    fn second_step<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account_id: &'a str,
        _session_id: &'a str,
    ) -> BoxFuture<'a, Result<SecondStep>> {
        ready(Ok(SecondStep::Off)).boxed()
    }

    fn set_password<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account_id: &'a str,
        _password: Secret<String>,
    ) -> BoxFuture<'a, Result<()>> {
        refuse()
    }

    fn start_recovery<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _email: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        refuse()
    }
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
    Arc::new(NoAccounts)
}

pub(crate) fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    ready(Err(Unsupported("account store").into())).boxed()
}
