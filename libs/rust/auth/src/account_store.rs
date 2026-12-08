use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_types::{Secret, Unsupported};
use typed_builder::TypedBuilder;

use crate::Config;

/// Holds each account's credential and its lifecycle.
pub trait AccountStore: Send + Sync {
    fn capabilities(&self) -> AccountStoreCapabilities;

    fn change_email<'a>(&'a self, account_id: &'a str, email: &'a str)
    -> BoxFuture<'a, Result<()>>;

    /// Returns the account ID when the password matches the username's account.
    fn check_password<'a>(
        &'a self,
        username: &'a str,
        password: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<String>>>;

    /// Returns the new account's ID.
    fn create(&self, account: NewAccount) -> BoxFuture<'_, Result<String>>;

    fn delete<'a>(&'a self, account_id: &'a str) -> BoxFuture<'a, Result<()>>;

    /// Says whether the server runs the flow or hands it to the identity platform.
    fn flow_mode(&self, flow: AccountFlow) -> FlowMode;

    fn set_password<'a>(
        &'a self,
        account_id: &'a str,
        password: Secret<String>,
    ) -> BoxFuture<'a, Result<()>>;

    fn start_recovery<'a>(&'a self, email: &'a str) -> BoxFuture<'a, Result<()>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountFeature {
    EmailChange,
    EmailVerified,
    Password,
    Recovery,
    SecondStep,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlowMode {
    Hosted,
    Run,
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

// TODO(#348): replace with the database account store.
pub struct RefusingAccounts;

impl AccountStore for RefusingAccounts {
    fn capabilities(&self) -> AccountStoreCapabilities {
        AccountStoreCapabilities {
            features: Vec::new(),
        }
    }

    fn change_email<'a>(
        &'a self,
        _account_id: &'a str,
        _email: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        refuse()
    }

    fn check_password<'a>(
        &'a self,
        _username: &'a str,
        _password: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        refuse()
    }

    fn create(&self, _account: NewAccount) -> BoxFuture<'_, Result<String>> {
        refuse()
    }

    fn delete<'a>(&'a self, _account_id: &'a str) -> BoxFuture<'a, Result<()>> {
        refuse()
    }

    fn flow_mode(&self, _flow: AccountFlow) -> FlowMode {
        FlowMode::Run
    }

    fn set_password<'a>(
        &'a self,
        _account_id: &'a str,
        _password: Secret<String>,
    ) -> BoxFuture<'a, Result<()>> {
        refuse()
    }

    fn start_recovery<'a>(&'a self, _email: &'a str) -> BoxFuture<'a, Result<()>> {
        refuse()
    }
}

pub fn default_account_store(_config: &Config) -> Arc<dyn AccountStore> {
    Arc::new(RefusingAccounts)
}

fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    ready(Err(Unsupported("account store").into())).boxed()
}
