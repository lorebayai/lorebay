use std::collections::BTreeMap;
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;

use aws_lc_rs::hmac;
use base64::Engine;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use chrono::Utc;
use lorebay_database::{Database, WriteError};
use lorebay_messages::Locale;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use url::Url;
use uuid::Uuid;

use crate::preferences::write_preference;
use crate::{Category, Choice, Config};

/// The current account lifecycle state read under the Host's purge guard.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnsubscribeAccountStatus {
    Active,
    Deleting,
    Gone,
}

#[derive(Debug, Error)]
pub enum UnsubscribeError {
    #[error(transparent)]
    Database(#[from] UnsubscribeDatabaseFailure),
    #[error("unsubscribe token is invalid")]
    Invalid,
    #[error("notifications.unsubscribe_keys.{id} must be base64url of at least 32 bytes")]
    Key { id: u8 },
}

/// A failed unsubscribe write with safe diagnostics and the database failure as its source.
#[derive(Error)]
#[error("could not change the notification preference")]
pub struct UnsubscribeDatabaseFailure {
    #[source]
    cause: WriteError<DbErr>,
}

/// Signing keys by key ID. The highest ID signs new links and all listed keys verify links.
#[derive(Clone)]
pub struct UnsubscribeKeys {
    id: u8,
    key: Arc<hmac::Key>,
    keys: Arc<BTreeMap<u8, Arc<hmac::Key>>>,
}

impl Debug for UnsubscribeDatabaseFailure {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UnsubscribeDatabaseFailure")
            .finish_non_exhaustive()
    }
}

impl Debug for UnsubscribeKeys {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UnsubscribeKeys")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl UnsubscribeKeys {
    /// An empty map returns `None`. Every configured key must decode to at least 32 bytes.
    pub fn from_config(config: &Config) -> Result<Option<Self>, UnsubscribeError> {
        let keys = config
            .unsubscribe_keys
            .iter()
            .map(|(&id, secret)| {
                URL_SAFE_NO_PAD
                    .decode(secret.expose())
                    .or_else(|_| URL_SAFE.decode(secret.expose()))
                    .ok()
                    .filter(|bytes| bytes.len() >= MIN_KEY_LENGTH)
                    .map(|bytes| (id, Arc::new(hmac::Key::new(hmac::HMAC_SHA256, &bytes))))
                    .ok_or(UnsubscribeError::Key { id })
            })
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        let Some((&id, key)) = keys.last_key_value() else {
            return Ok(None);
        };
        Ok(Some(Self {
            id,
            key: key.clone(),
            keys: Arc::new(keys),
        }))
    }

    fn sign(&self, account_id: Uuid, category: Category) -> String {
        let category = category.key().as_bytes();
        let mut token =
            Vec::with_capacity(HEADER_LENGTH + ACCOUNT_ID_LENGTH + category.len() + TAG_LENGTH);
        token.extend_from_slice(&[FORMAT_VERSION, self.id]);
        token.extend_from_slice(account_id.as_bytes());
        token.extend_from_slice(category);
        let tag = hmac::sign(&self.key, &token);
        token.extend_from_slice(tag.as_ref());
        URL_SAFE_NO_PAD.encode(token)
    }

    fn verify(&self, token: &str) -> Option<(Uuid, Category)> {
        let bytes = URL_SAFE_NO_PAD.decode(token).ok()?;
        let (signed, tag) = bytes.split_at_checked(bytes.len().checked_sub(TAG_LENGTH)?)?;
        let ([version, id], named) = signed.split_first_chunk::<HEADER_LENGTH>()?;
        if *version != FORMAT_VERSION {
            return None;
        }
        hmac::verify(self.keys.get(id)?, signed, tag).ok()?;
        let (account_id, category) = named.split_first_chunk::<ACCOUNT_ID_LENGTH>()?;
        let category = match category {
            key if key == Category::Digest.key().as_bytes() => Category::Digest,
            key if key == Category::WaitingOnYou.key().as_bytes() => Category::WaitingOnYou,
            _ => return None,
        };
        Some((Uuid::from_bytes(*account_id), category))
    }
}

/// Builds the one-click POST link on a validated web base, preserving its path prefix.
pub fn one_click_unsubscribe(web_base: &Url, token: &str) -> Url {
    unsubscribe_url(web_base, ["web", "email-unsubscribes"], token)
}

/// Turns off the authenticated category for its account. The caller supplies the categories
/// this server sends and enforces the `unsubscribe` surface.
///
/// `account_status` reads the named account using only the supplied database transaction.
/// It must coordinate with deletion and purge so an active account cannot be purged before
/// the preference write commits. Return a database error if the lookup could not complete.
/// A deleting or gone account receives the same result without a preference write.
pub async fn unsubscribe(
    database: &Database,
    keys: &UnsubscribeKeys,
    token: &str,
    supported_categories: &[Category],
    account_status: impl AsyncFnOnce(
        &DatabaseTransaction,
        Uuid,
    ) -> Result<UnsubscribeAccountStatus, DbErr>,
) -> Result<(Uuid, Category), UnsubscribeError> {
    let (account_id, category) = keys
        .verify(token)
        .filter(|(_, category)| supported_categories.contains(category))
        .ok_or(UnsubscribeError::Invalid)?;
    database
        .write(async |tx| {
            if account_status(tx, account_id).await? == UnsubscribeAccountStatus::Active {
                write_preference(tx, account_id, category, Choice::Off, Utc::now()).await?;
            }
            Ok::<(), DbErr>(())
        })
        .await
        .map_err(|cause| UnsubscribeDatabaseFailure { cause })?;
    Ok((account_id, category))
}

/// Builds the footer's confirmation link on a validated web base, preserving its path prefix.
/// `lang` names the mail's language; the token doesn't sign it.
pub fn unsubscribe_page(web_base: &Url, token: &str, locale: &Locale) -> Url {
    let mut url = unsubscribe_url(web_base, ["notifications", "unsubscribe"], token);
    url.query_pairs_mut().append_pair("lang", locale.as_str());
    url
}

/// Signs an account's category for use in its email unsubscribe links.
pub fn unsubscribe_token(
    keys: &UnsubscribeKeys,
    account_id: Uuid,
    category: Category,
) -> Result<String, UnsubscribeError> {
    Ok(keys.sign(account_id, category))
}

const ACCOUNT_ID_LENGTH: usize = 16;
const FORMAT_VERSION: u8 = 1;
const HEADER_LENGTH: usize = 2;
const MIN_KEY_LENGTH: usize = 32;
const TAG_LENGTH: usize = 32;

fn unsubscribe_url(web_base: &Url, path: [&str; 2], token: &str) -> Url {
    let mut url = web_base.clone();
    if let Ok(mut segments) = url.path_segments_mut() {
        segments.pop_if_empty().extend(path);
    } else {
        return url;
    }
    url.query_pairs_mut().clear().append_pair("token", token);
    url.set_fragment(None);
    url
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use anyhow::{Context, Result};
    use aws_lc_rs::hmac;
    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
    use uuid::Uuid;

    use super::{UnsubscribeError, UnsubscribeKeys, unsubscribe_token};
    use crate::{Category, Config};

    #[test]
    fn unsubscribe_token_authenticates_version_key_account_and_category() -> Result<()> {
        const NEW_KEY: [u8; 32] = [0xfb; 32];
        const PRIOR_LINK: &str = "AQIAESIzRFVmd4iZqrvM3e7_d2FpdGluZ19vbl95b3WTNK-OiXFHXRSDaFhmVblvoRkp7P_-gD1CsSSjz40NSw";
        const EXPECTED_LINK: &str =
            "AQkAESIzRFVmd4iZqrvM3e7_ZGlnZXN0HpO0qqhFoeUa2u4DH2qgsaIVy-sk4dibs77NjBuEAs4";

        let account = Uuid::parse_str("00112233-4455-6677-8899-aabbccddeeff")?;
        let current = Config::builder()
            .unsubscribe_keys(BTreeMap::from([(9, URL_SAFE.encode(NEW_KEY).into())]))
            .build();
        let mut rotating = current.clone();
        rotating
            .unsubscribe_keys
            .insert(2, URL_SAFE_NO_PAD.encode([0xc3; 32]).into());
        let keys =
            UnsubscribeKeys::from_config(&rotating)?.context("two signing keys are configured")?;
        let retired =
            UnsubscribeKeys::from_config(&current)?.context("the new key survives rotation")?;
        let token = unsubscribe_token(&keys, account, Category::Digest)?;
        let mut bytes = URL_SAFE_NO_PAD.decode(&token)?;
        assert!(
            token == EXPECTED_LINK,
            "the wire format uses the independent HMAC vector"
        );
        assert_eq!(&bytes[..2], &[1, 9]);
        assert_eq!(&bytes[2..18], account.as_bytes());
        assert_eq!(&bytes[18..24], b"digest");
        assert_eq!(bytes[24..].len(), 32);
        bytes[3] ^= 1;

        let digest = Some((account, Category::Digest));
        let waiting = Some((account, Category::WaitingOnYou));
        let signed_fixture = |header, category: &[u8]| fixture(&NEW_KEY, header, account, category);
        for (case, candidate, expected) in [
            ("round trip", token.clone(), digest),
            ("listed old key", PRIOR_LINK.into(), waiting),
            ("invalid alphabet", "!invalid".into(), None),
            ("padding", token + "=", None),
            ("short token", URL_SAFE_NO_PAD.encode(&bytes[..31]), None),
            ("changed account bytes", URL_SAFE_NO_PAD.encode(bytes), None),
            ("unknown key ID", signed_fixture([1, 8], b"digest"), None),
            ("unknown version", signed_fixture([2, 9], b"digest"), None),
            ("unknown category", signed_fixture([1, 9], b"DIGEST"), None),
            ("empty category", signed_fixture([1, 9], b""), None),
        ] {
            assert_eq!(
                keys.verify(&candidate),
                expected,
                "{case} determines the link's authority"
            );
        }
        assert!(
            retired.verify(PRIOR_LINK).is_none(),
            "retirement removes verification authority"
        );
        assert_configuration()
    }

    fn assert_configuration() -> Result<()> {
        assert!(UnsubscribeKeys::from_config(&Config::default())?.is_none());
        for key in [
            STANDARD.encode([0xfb; 32]),
            URL_SAFE_NO_PAD.encode([0xfb; 31]),
        ] {
            let config = Config::builder()
                .unsubscribe_keys(BTreeMap::from([(7, key.into())]))
                .build();
            assert!(matches!(
                UnsubscribeKeys::from_config(&config),
                Err(UnsubscribeError::Key { id: 7 })
            ));
        }
        Ok(())
    }

    fn fixture(key: &[u8], header: [u8; 2], account: Uuid, category: &[u8]) -> String {
        let mut bytes = [&header[..], account.as_bytes(), category].concat();
        let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), &bytes);
        bytes.extend_from_slice(tag.as_ref());
        URL_SAFE_NO_PAD.encode(bytes)
    }
}
