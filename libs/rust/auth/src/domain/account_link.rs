use std::fmt::{self, Debug, Formatter};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use lorebay_http::{RateLimitReservation, RateLimitStore};
use lorebay_types::{HashKey, Secret};
use sea_orm::{DatabaseTransaction, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::AccessError;
use super::account_deletion::{account_is_live_in, refuse_deleted_account};
use super::sign_up::unconfirmed;
use crate::AccountEmail;
use crate::entity::{account, account_link};
use crate::notification_reads::account_language_from;
use crate::rate_limit::{FixedRateLimit, reserve_address_email};
use crate::repository::account::AccountRepository;
use crate::repository::account_email_change::AccountEmailChangeRepository;
use crate::repository::account_link::AccountLinkRepository;

pub(crate) const EMAIL_CHANGE: &str = "email_change";
pub(crate) const EMAIL_CHANGE_LABEL: &str = "account-link.email_change";
pub(crate) const RECOVERY: &str = "recovery";
pub(crate) const SIGN_UP: &str = "sign_up";
pub(crate) const SIGN_UP_LABEL: &str = "account-link.sign_up";
// Codes need 256 random bits of entropy.
const CODE_BYTES: usize = 32;
const RECOVERY_LABEL: &str = "account-link.recovery";

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct IssueLink<'a> {
    pub account: &'a account::Model,
    #[builder(default = RECOVERY)]
    pub purpose: &'a str,
    #[builder(default = None)]
    pub sign_up_hash: Option<String>,
    #[builder(default = None)]
    pub new_address: Option<&'a str>,
    pub address_key: &'a str,
    pub hash_key: &'a HashKey,
    pub expires_at: DateTime<Utc>,
    pub now: DateTime<Utc>,
    pub limiter: &'a dyn RateLimitStore,
    pub window: &'a FixedRateLimit,
}

pub(crate) async fn issue_in(
    tx: &DatabaseTransaction,
    input: IssueLink<'_>,
    reservations: &mut Vec<RateLimitReservation>,
) -> anyhow::Result<Option<AccountEmail>> {
    let Some(address) = input.new_address.or(input.account.email.as_deref()) else {
        return Ok(None);
    };
    if !reserve_address_email(
        tx,
        input.hash_key,
        input.limiter,
        input.window,
        (input.address_key, reservations),
    )
    .await?
    {
        return Ok(None);
    }
    let mut bytes = [0; CODE_BYTES];
    getrandom::fill(&mut bytes)?;
    let code = Secret::from(URL_SAFE_NO_PAD.encode(bytes));
    AccountLinkRepository { connection: tx }
        .replace(account_link::Model {
            account_id: input.account.id,
            purpose: input.purpose.into(),
            code_hash: Some(
                input
                    .hash_key
                    .keyed_hash(label(input.purpose), code.expose()),
            ),
            sign_up_hash: input.sign_up_hash,
            new_address: input.new_address.map(str::to_owned),
            expires_at: input.expires_at.fixed_offset(),
            created_at: input.now.fixed_offset(),
            updated_at: input.now.fixed_offset(),
        })
        .await?;
    Ok(Some(
        AccountEmail::builder()
            .kind(if input.purpose == EMAIL_CHANGE {
                crate::AccountEmailKind::EmailChange
            } else if input.purpose == SIGN_UP {
                crate::AccountEmailKind::SignUp
            } else {
                crate::AccountEmailKind::Recovery
            })
            .address(address)
            .code(code)
            .expires_at(input.expires_at)
            .language(account_language_from(
                input.account.language.as_deref(),
                input.account.language_detected.as_deref(),
            ))
            .time_zone(input.account.time_zone.clone())
            .build(),
    ))
}

pub(crate) struct RecoveryLinkState {
    pub account_id: Uuid,
    pub email: String,
}

pub(crate) async fn read_recovery_in(
    tx: &DatabaseTransaction,
    key: &HashKey,
    code: &Secret<String>,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<RecoveryLinkState>> {
    let hash = key.keyed_hash(RECOVERY_LABEL, code.expose());
    let Some(link) = (AccountLinkRepository { connection: tx })
        .by_hash(RECOVERY, &hash)
        .await?
    else {
        return Ok(None);
    };
    if link.expires_at.to_utc() <= now {
        return Ok(None);
    }
    let Some(account) = (AccountRepository { connection: tx })
        .by_id(link.account_id)
        .await?
    else {
        return Ok(None);
    };
    if account.stopped_at.is_some() || unconfirmed(&account) {
        return Ok(None);
    }
    let Some(email) = account.email else {
        return Ok(None);
    };
    match refuse_deleted_account(tx, account.id).await {
        Ok(()) => Ok(Some(RecoveryLinkState {
            account_id: account.id,
            email,
        })),
        Err(AccessError::AccountDeleted) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn take_in(
    tx: &DatabaseTransaction,
    key: &HashKey,
    code: &Secret<String>,
    purpose: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<account_link::Model>> {
    let links = AccountLinkRepository { connection: tx };
    let hash = key.keyed_hash(label(purpose), code.expose());
    let Some(link) = links.by_hash(purpose, &hash).await? else {
        return Ok(None);
    };
    let Some(account) = (AccountRepository { connection: tx })
        .lock_for_no_key_update(link.account_id)
        .await?
    else {
        return Ok(None);
    };
    if account.stopped_at.is_some() || !account_is_live_in(tx, account.id).await? {
        return Ok(None);
    }
    Ok(links.take(&link, now.fixed_offset()).await?.then_some(link))
}

pub(crate) async fn save_receipt_in(
    tx: &DatabaseTransaction,
    account_id: Uuid,
    sign_up_hash: String,
    expires_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    AccountLinkRepository { connection: tx }
        .replace(account_link::Model {
            account_id,
            purpose: SIGN_UP.into(),
            code_hash: None,
            sign_up_hash: Some(sign_up_hash),
            new_address: None,
            expires_at: expires_at.fixed_offset(),
            created_at: now.fixed_offset(),
            updated_at: now.fixed_offset(),
        })
        .await
}

pub(crate) async fn end_in(
    tx: &DatabaseTransaction,
    account: Uuid,
    purposes: &[&str],
) -> Result<(), DbErr> {
    AccountLinkRepository { connection: tx }
        .end(account, purposes)
        .await
}

pub(crate) async fn end_password_links_in(
    tx: &DatabaseTransaction,
    account: Uuid,
) -> Result<(), DbErr> {
    end_in(tx, account, &[RECOVERY, EMAIL_CHANGE]).await?;
    AccountEmailChangeRepository { connection: tx }
        .delete_by_account(account)
        .await
}

impl Debug for IssueLink<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("IssueLink")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

fn label(purpose: &str) -> &'static str {
    if purpose == EMAIL_CHANGE {
        EMAIL_CHANGE_LABEL
    } else if purpose == SIGN_UP {
        SIGN_UP_LABEL
    } else {
        RECOVERY_LABEL
    }
}
