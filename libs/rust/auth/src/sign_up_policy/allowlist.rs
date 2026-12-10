use chrono::Utc;
use lorebay_database::Database;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;

use super::address::{address_key, normalized_address};
use crate::Config;
use crate::rate_limit::HashKey;
use crate::repository::sign_up_allowlist::SignUpAllowlistRepository;

/// A change to the server's sign-up allowlist.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AllowlistChange {
    Add,
    Remove,
}

#[derive(Debug, Error)]
pub enum AllowlistError {
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("The value is not an email address")]
    NotAnAddress,
}

/// Adds or removes an address as the server, with no caller; true when the list changed.
pub async fn change_allowlist_in(
    database: &Database,
    config: &Config,
    change: AllowlistChange,
    address: &str,
) -> Result<bool, AllowlistError> {
    let hash_key = HashKey::new(config)?;
    let address = normalized_address(address).ok_or(AllowlistError::NotAnAddress)?;
    let address_key = address_key(&hash_key, &address);
    let transaction = database.begin_write().await.map_err(anyhow::Error::from)?;
    let allowlist = SignUpAllowlistRepository::builder()
        .connection(&transaction)
        .build();
    let changed = match change {
        AllowlistChange::Add => {
            allowlist
                .insert_missing(&address_key, Utc::now().fixed_offset())
                .await
        }
        AllowlistChange::Remove => allowlist.delete(&address_key).await,
    }
    .map_err(anyhow::Error::from)?;
    database
        .commit_write(transaction)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(changed)
}

pub(crate) async fn contains(
    transaction: &DatabaseTransaction,
    address_key: &str,
) -> Result<bool, DbErr> {
    SignUpAllowlistRepository::builder()
        .connection(transaction)
        .build()
        .contains(address_key)
        .await
}
