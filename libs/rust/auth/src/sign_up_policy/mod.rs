use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_types::Secret;
use sea_orm::DatabaseTransaction;
use serde::Deserialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

pub(crate) use self::address::address_key;
use crate::repository::setup_link::{CODE_LABEL, SetupLinkRepository};
use crate::{AuthState, Config};
pub use address::{keyed_hash, normalized_address};

pub(crate) mod address;
mod allowlist;

pub use allowlist::{AllowlistChange, AllowlistError, change_allowlist_in};

/// Decides who may make an account.
pub trait SignUpPolicy: Send + Sync {
    fn capabilities(&self) -> SignUpCapabilities;

    /// Asked inside the account's write; answers from rows only and calls nothing outside.
    fn may_sign_up<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a SignUpAsk,
    ) -> BoxFuture<'a, Result<bool>>;
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SignUpMode {
    Allowlist,
    Closed,
    InviteOnly,
    Open,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SignUpCapabilities {
    pub mode: SignUpMode,
}

/// A sign-up as the server resolved it.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SignUpAsk {
    /// Trimmed and lowercased.
    pub address: String,
    /// The keyed hash the sign-up allowlist holds.
    pub address_key: String,
    /// An active org admin authorized this invitation under the org's write locks.
    #[builder(default = false)]
    pub invited_by_admin: bool,
    /// The live setup link the sign-up carries, or one naming its address.
    #[builder(default = None)]
    pub setup_link: Option<LiveSetupLink>,
}

/// A live setup link resolved for a sign-up.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LiveSetupLink {
    pub id: Uuid,
    pub tenant_id: Uuid,
}

/// The OSS policy applies the configured mode to the allowlist and setup links.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ConfiguredSignUp {
    mode: SignUpMode,
}

impl SignUpPolicy for ConfiguredSignUp {
    fn capabilities(&self) -> SignUpCapabilities {
        SignUpCapabilities::builder().mode(self.mode).build()
    }

    fn may_sign_up<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a SignUpAsk,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let invited = ask.setup_link.is_some() || ask.invited_by_admin;
            Ok(match self.mode {
                SignUpMode::Allowlist => {
                    invited || allowlist::contains(transaction, &ask.address_key).await?
                }
                SignUpMode::Closed => false,
                SignUpMode::InviteOnly => invited,
                SignUpMode::Open => true,
            })
        })
    }
}

/// Builds the sign-up policy from the server's identity configuration.
pub fn default_sign_up_policy(config: &Config) -> Arc<dyn SignUpPolicy> {
    Arc::new(ConfiguredSignUp::builder().mode(config.sign_up).build())
}

#[derive(Debug, Error)]
pub(crate) enum SignUpError {
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Sign-up is not allowed")]
    NotAllowed,
}

/// Resolves the setup link a sign-up carries, then asks the policy; fails closed.
pub(crate) async fn check_sign_up(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    address: &str,
    code: Option<&Secret<String>>,
) -> Result<(), SignUpError> {
    let address = normalized_address(address).ok_or(SignUpError::NotAllowed)?;
    let hash_key = &state.identity.hash_key;
    let address_key = address_key(hash_key, &address);
    let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
    let links = SetupLinkRepository::builder()
        .connection(transaction)
        .build();
    let link = if let Some(code) = code {
        let code_hash = hash_key.keyed_hash(CODE_LABEL, code.expose());
        links
            .by_code_hash(&code_hash)
            .await
            .map_err(anyhow::Error::from)?
            .filter(|link| {
                link.used_at.is_none()
                    && link.account_id.is_none()
                    && link.signed_up_account_id.is_none()
                    && link.expires_at > now
                    && link
                        .email_key
                        .as_deref()
                        .is_none_or(|email_key| email_key == address_key.as_str())
            })
    } else {
        links
            .live_naming(&address_key, now)
            .await
            .map_err(anyhow::Error::from)?
    };
    let ask = SignUpAsk::builder()
        .address(address)
        .address_key(address_key)
        .setup_link(link.map(|link| {
            LiveSetupLink::builder()
                .id(link.id)
                .tenant_id(link.tenant_id)
                .build()
        }))
        .build();
    if state.sign_up_policy.may_sign_up(transaction, &ask).await? {
        Ok(())
    } else {
        Err(SignUpError::NotAllowed)
    }
}
