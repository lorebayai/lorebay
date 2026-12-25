//! The configured Server admins of a server that keeps its accounts in its database.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use lorebay_core::{TenantSlug, taken_tenant_slugs, tenants_by_slug};
use lorebay_types::{Secret, unix_millis};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::account::{join_org, promote_configured_admin, provision_account, read_sync_state};
use super::account_deletion::refuse_inactive_account;
use super::password_setup::end_every_sign_in;
use super::stored::{require_stored_id, stored_time};
use super::write::{PreparedWrite, finish_write};
use crate::repository::account::AccountRepository;
use crate::repository::account_change::AccountChangeRepository;
use crate::repository::account_password::AccountPasswordRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::repository::setup_link::SetupLinkRepository;
use crate::setup_links::{NewSetupLink, give_account_link};
use crate::{AuthState, OrgRole, UsersFileAccountMap, begin_org_write};

/// Finds or makes the account of each admin and makes it an org admin, answering the accounts by
/// username. `admins` maps usernames to names; a username another account holds refuses them all.
pub async fn join_server_admins(
    state: &AuthState,
    org_tenant_id: &str,
    admins: &BTreeMap<String, String>,
    map: &dyn UsersFileAccountMap,
) -> Result<BTreeMap<String, Uuid>> {
    let found = find_server_admins(state, org_tenant_id, admins, map).await?;
    let snapshot = read_sync_state(&state.database, org_tenant_id, map).await?;
    let mut accounts = BTreeMap::new();
    // Each person change and its product effects require their own handed transaction.
    for (username, name) in admins {
        let context = || format!("could not set up Server admin {name} ({username})");
        let account = match found.get(username) {
            Some(id) => *id,
            None => provision_account(state, username, name, map)
                .await
                .with_context(context)?,
        };
        accounts.insert(username.clone(), account);
        if snapshot.is_active_admin(account) {
            continue;
        }
        // A start that stopped after making the account finishes here at the next.
        join_org(
            &state.library,
            &state.database,
            org_tenant_id,
            account,
            OrgRole::Admin,
        )
        .await
        .with_context(context)?;
        promote_configured_admin(&state.library, &state.database, org_tenant_id, account)
            .await
            .with_context(context)?;
    }
    Ok(accounts)
}

/// Gives the account a new setup link where it has no password and no live link, or where
/// `reset_due` records a configured reset, which also deletes the password and ends every sign-in.
/// Answers the new link's code. A stopped account, or one being deleted, that would get a link is
/// an error, and nothing is written.
pub async fn give_server_admin_link(
    state: &AuthState,
    org_tenant_id: &str,
    account_id: Uuid,
    reset_due: impl AsyncFnOnce(&DatabaseTransaction) -> Result<bool>,
) -> Result<Option<Secret<String>>> {
    let transaction = state.database.begin_write().await?;
    let result = async {
        // The account lock lets two processes starting together give one live link.
        AccountRepository::builder()
            .connection(&transaction)
            .build()
            .lock_for_no_key_update(account_id)
            .await?
            .context("missing account")?;
        let reset = reset_due(&transaction).await?;
        if !reset && has_way_in(state, &transaction, account_id).await? {
            return Ok::<_, anyhow::Error>(PreparedWrite::empty(None));
        }
        // A link such an account could not use must not exist.
        refuse_inactive_account(&transaction, account_id).await?;
        let given = give_link(state, &transaction, org_tenant_id, account_id).await?;
        if reset {
            reset_sign_in(state, &transaction, account_id).await?;
        }
        Ok(given)
    }
    .await;
    finish_write(
        &state.library,
        transaction,
        result,
        "Server admin setup link",
    )
    .await
}

/// The accounts already recorded for, or holding, the admins' usernames, recorded in one write.
async fn find_server_admins(
    state: &AuthState,
    org_tenant_id: &str,
    admins: &BTreeMap<String, String>,
    map: &dyn UsersFileAccountMap,
) -> Result<BTreeMap<String, Uuid>> {
    let org = require_stored_id(org_tenant_id)?;
    let transaction = begin_org_write(&state.database).await?;
    let mut found = map.all(&transaction).await?;
    let unmapped: Vec<_> = admins
        .iter()
        .filter(|(username, _)| !found.contains_key(*username))
        .collect();
    let holders = org_accounts_named(&transaction, org, &unmapped).await?;
    let now = stored_time(unix_millis(state.clock.now())?)?;
    // `UsersFileAccountMap` records one name at a time.
    for (username, account) in holders {
        map.insert(&transaction, &username, account, now).await?;
        found.insert(username, account);
    }
    refuse_deleting_admins(&transaction, admins, &found).await?;
    transaction.commit().await?;
    Ok(found)
}

/// The account holding each taken username. Only one that is or was in the org is the admin's, so
/// any other holder refuses them all.
async fn org_accounts_named(
    transaction: &DatabaseTransaction,
    org: Uuid,
    admins: &[(&String, &String)],
) -> Result<BTreeMap<String, Uuid>> {
    let mut slugs = Vec::new();
    for (username, name) in admins {
        let slug = TenantSlug::try_from((*username).clone())
            .with_context(|| format!("invalid username for Server admin {name} ({username})"))?;
        slugs.push(slug);
    }
    let taken: Vec<_> = taken_tenant_slugs(transaction, &slugs)
        .await?
        .into_iter()
        .collect();
    let namespaces = tenants_by_slug(transaction, &taken).await?;
    let ids = namespaces
        .values()
        .map(|namespace| require_stored_id(&namespace.id))
        .collect::<Result<Vec<_>, _>>()?;
    let accounts: HashMap<_, _> = AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_namespaces(&ids)
        .await?
        .into_iter()
        .map(|account| (account.namespace_tenant_id.to_string(), account.id))
        .collect();
    let members: HashSet<_> = AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .in_tenant(org)
        .await?
        .into_iter()
        .map(|link| link.account_id)
        .collect();
    admins
        .iter()
        .filter(|(username, _)| taken.contains(*username))
        .map(|(username, name)| {
            let account = namespaces
                .get(*username)
                .and_then(|namespace| accounts.get(&namespace.id))
                .filter(|account| members.contains(*account))
                .with_context(|| {
                    format!("Server admin {name} ({username}): another account holds this username")
                })?;
            Ok(((*username).clone(), *account))
        })
        .collect()
}

/// Refuses before the join, which would add an account being deleted back to the org.
async fn refuse_deleting_admins(
    transaction: &DatabaseTransaction,
    admins: &BTreeMap<String, String>,
    found: &BTreeMap<String, Uuid>,
) -> Result<()> {
    let accounts: Vec<_> = admins
        .keys()
        .filter_map(|username| found.get(username).copied())
        .collect();
    let deleting = AccountChangeRepository::builder()
        .connection(transaction)
        .build()
        .deleting_by_accounts(&accounts)
        .await?;
    for (username, name) in admins {
        if found.get(username).is_some_and(|id| deleting.contains(id)) {
            bail!("Server admin {name} ({username}): this account is being deleted");
        }
    }
    Ok(())
}

async fn has_way_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<bool> {
    let password = AccountPasswordRepository::builder()
        .connection(transaction)
        .build()
        .set_at(account_id)
        .await?;
    if password.is_some() {
        return Ok(true);
    }
    let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
    let link = SetupLinkRepository::builder()
        .connection(transaction)
        .build()
        .live_for_account(account_id, now)
        .await?;
    Ok(link.is_some())
}

async fn give_link(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    org_tenant_id: &str,
    account_id: Uuid,
) -> Result<PreparedWrite<Option<Secret<String>>>> {
    let link = NewSetupLink::builder()
        .tenant_id(require_stored_id(org_tenant_id)?)
        .role(OrgRole::Admin)
        .build();
    let outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            let (id, code) =
                give_account_link(state, write.transaction(), link, account_id).await?;
            write.record_setup_link(org_tenant_id, id)?;
            Ok::<_, anyhow::Error>(Some(code))
        })
        .await?;
    Ok(PreparedWrite::from(outcome))
}

async fn reset_sign_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<()> {
    AccountPasswordRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_account(account_id)
        .await?;
    end_every_sign_in(state, transaction, account_id).await?;
    Ok(())
}
