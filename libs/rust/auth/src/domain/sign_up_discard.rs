use chrono::{DateTime, Utc};
use lorebay_core::{discard_personal_namespace, tenants_by_slug};
use lorebay_database::DatabaseTimeout;
use lorebay_storage::journal_entry;
use lorebay_types::Secret;
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use super::account_deletion::delete_account_rows;
use super::sign_up::unconfirmed;
use super::write::{PreparedWrite, finish_optional_write};
use crate::AuthState;
use crate::entity::account;
use crate::repository::account::AccountRepository;
use crate::repository::account_link::AccountLinkRepository;
use crate::repository::account_password::AccountPasswordRepository;

pub(crate) const RECEIPT_LABEL: &str = "account-link.sign_up.receipt";

pub(crate) async fn candidates<C: ConnectionTrait>(
    state: &AuthState,
    tx: &C,
    key: Option<&str>,
    replaces: Option<&Secret<String>>,
) -> anyhow::Result<Vec<Uuid>> {
    let accounts = AccountRepository { connection: tx };
    let mut ids = Vec::new();
    if let Some(key) = key
        && let Some(account) = accounts.by_email_key(key).await?.filter(unconfirmed)
    {
        ids.push(account.id);
    }
    if let Some(receipt) = replaces {
        let hash = state
            .identity
            .hash_key
            .keyed_hash(RECEIPT_LABEL, receipt.expose());
        if let Some(link) = (AccountLinkRepository { connection: tx })
            .by_sign_up_hash(&hash)
            .await?
            && let Some(account) = accounts.by_id(link.account_id).await?.filter(unconfirmed)
            && account.created_at.to_utc() + state.settings.links.confirm
                > DateTime::<Utc>::from(state.clock.now())
            && !ids.contains(&account.id)
        {
            ids.push(account.id);
        }
    }
    Ok(ids)
}

pub(crate) async fn username_owner(
    tx: &DatabaseTransaction,
    username: &str,
) -> anyhow::Result<Option<account::Model>> {
    let mut tenants = tenants_by_slug(tx, &[username.to_owned()]).await?;
    let Some(tenant) = tenants
        .remove(username)
        .filter(|tenant| tenant.slug == username)
    else {
        return Ok(None);
    };
    Ok(AccountRepository { connection: tx }
        .by_namespace(tenant.id.parse()?)
        .await?)
}

pub(crate) async fn discard(
    state: &AuthState,
    key: Option<&str>,
    replaces: Option<&Secret<String>>,
    deadline: Option<Instant>,
) -> anyhow::Result<bool> {
    let ids = candidates(state, state.database.connection(), key, replaces).await?;
    let mut discarded = false;
    // Each namespace erasure is the only Core operation of its write.
    for id in ids {
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(DatabaseTimeout.into());
        }
        let tx = match deadline {
            Some(deadline) => timeout_at(deadline, state.database.begin_write())
                .await
                .map_err(|_| DatabaseTimeout)??,
            None => state.database.begin_write().await?,
        };
        let prepared = discard_in(state, &tx, id, key, replaces);
        let result = match deadline {
            Some(deadline) => match timeout_at(deadline, prepared).await {
                Ok(result) if Instant::now() < deadline => result,
                _ => Err(DatabaseTimeout.into()),
            },
            None => prepared.await,
        };
        if let Some(record) =
            finish_optional_write(&state.library, tx, result, "sign-up discard").await?
        {
            journal_entry(
                &state.database,
                state.blobs.as_ref(),
                state.settings.storage_timeout,
                &record,
            )
            .await?;
            discarded = true;
        }
    }
    Ok(discarded)
}

async fn discard_in(
    state: &AuthState,
    tx: &DatabaseTransaction,
    id: Uuid,
    key: Option<&str>,
    replaces: Option<&Secret<String>>,
) -> anyhow::Result<Option<PreparedWrite<lorebay_storage::ErasureRecord>>> {
    let accounts = AccountRepository { connection: tx };
    let Some(account) = accounts.lock_for_update(id).await?.filter(unconfirmed) else {
        return Ok(None);
    };
    if !candidates(state, tx, key, replaces).await?.contains(&id) {
        return Ok(None);
    }
    let outcome = state
        .library
        .run_write_in_transaction(tx, async |write| {
            discard_personal_namespace(
                write,
                &account.namespace_tenant_id.to_string(),
                &state.erasure,
            )
            .await
            .map_err(anyhow::Error::from)
        })
        .await?;
    AccountPasswordRepository { connection: tx }
        .delete_by_account(id)
        .await?;
    delete_account_rows(tx, &accounts, id).await?;
    Ok(Some(PreparedWrite::from(outcome)))
}
