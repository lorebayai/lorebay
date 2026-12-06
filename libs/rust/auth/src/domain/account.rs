use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use anyhow::{Context, Result, ensure};
use lorebay_core::{
    LibraryState, PersonDetails, WriteOutcome, add_person, delete_memberships_by_accounts,
    people_in_tenant, person_by_username, remove_person,
};
use lorebay_database::Database;
use sea_orm::{DatabaseTransaction, TransactionTrait};

use super::primary_key;
use super::user_store::UserStore;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::device_sign_in_request::DeviceSignInRequestRepository;
use crate::repository::oauth_code::OauthCodeRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::{AuthState, begin_org_write};

/// Synchronizes the users snapshot in the org's tenant.
pub async fn sync_people(
    state: &AuthState,
    users: &dyn UserStore,
    org_tenant_id: &str,
) -> Result<()> {
    let database = &state.database;
    let state = &state.library;
    let usernames: BTreeSet<_> = users.usernames()?.into_iter().collect();
    ensure!(!usernames.is_empty(), "user store returned no usernames");
    let transaction = database.connection().begin().await?;
    let mut people: BTreeMap<_, _> = people_in_tenant(&transaction, org_tenant_id)
        .await?
        .into_iter()
        .map(|person| (person.username.clone(), person))
        .collect();
    transaction.commit().await?;
    // Each person change and its product effects require their own handed transaction.
    for username in &usernames {
        let existing = people.remove(username);
        if existing
            .as_ref()
            .is_some_and(|person| person.removed_at.is_none())
        {
            continue;
        }
        add_user(state, database, org_tenant_id, username).await?;
    }
    for person in people
        .into_values()
        .filter(|person| person.removed_at.is_none())
    {
        let transaction = begin_change(database).await?;
        let result = state
            .run_write_in_transaction(&transaction, async |write| {
                remove_person(write, org_tenant_id, &person.id).await?;
                remove_credentials(write.transaction(), from_ref(&person.id)).await?;
                Ok::<_, anyhow::Error>(())
            })
            .await;
        finish_change(state, transaction, result.map(Some)).await?;
    }
    Ok(())
}

async fn add_user(
    state: &LibraryState,
    database: &Database,
    org_tenant_id: &str,
    username: &str,
) -> Result<()> {
    let input = PersonDetails::new(username.to_owned(), username.to_owned())?;
    let transaction = begin_org_write(database).await?;
    let result = async {
        let existing = person_by_username(&transaction, org_tenant_id, username).await?;
        if existing
            .as_ref()
            .is_some_and(|person| person.removed_at.is_none())
        {
            return Ok::<_, anyhow::Error>(None);
        }
        let id = existing.map_or_else(|| primary_key().to_string(), |person| person.id);
        let outcome = state
            .run_write_in_transaction(&transaction, async |write| {
                add_person(write, org_tenant_id, &id, input).await?;
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        Ok(Some(outcome))
    }
    .await;
    finish_change(state, transaction, result).await
}

async fn begin_change(database: &Database) -> Result<DatabaseTransaction> {
    Ok(database.begin_write().await?)
}

async fn finish_change<E: Into<anyhow::Error>>(
    state: &LibraryState,
    transaction: DatabaseTransaction,
    result: Result<Option<WriteOutcome<()>>, E>,
) -> Result<()> {
    match result {
        Ok(Some(outcome)) => {
            state
                .finish_write(
                    transaction,
                    &outcome.records,
                    Some(outcome.pending_deletions),
                )
                .await
        }
        Ok(None) => state.finish_write(transaction, &[], None).await,
        Err(error) => {
            let error = error.into();
            transaction.rollback().await.with_context(|| {
                format!("{error:#}; could not roll back person synchronization")
            })?;
            Err(error)
        }
    }
}

async fn remove_credentials(transaction: &DatabaseTransaction, ids: &[String]) -> Result<()> {
    DeviceSignInRequestRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_accounts(ids)
        .await?;
    delete_memberships_by_accounts(transaction, ids).await?;
    OauthCodeRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_accounts(ids)
        .await?;
    AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_accounts(ids)
        .await?;
    PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_accounts(ids)
        .await?;
    Ok(())
}
