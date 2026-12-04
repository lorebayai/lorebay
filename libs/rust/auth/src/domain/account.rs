use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use anyhow::{Context, Result};
use lorebay_core::{
    LibraryState, PersonDetails, add_person, delete_memberships_by_accounts, people_in_tenant,
    remove_person,
};
use sea_orm::{
    DatabaseConnection, DatabaseTransaction, SqliteTransactionMode, TransactionOptions,
    TransactionTrait,
};

use super::user_store::UserStore;
use super::{TENANT_ID, primary_key};
use crate::AuthState;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::device_sign_in_request::DeviceSignInRequestRepository;
use crate::repository::oauth_code::OauthCodeRepository;
use crate::repository::person_sign_in::PersonSignInRepository;

/// Runs the host bootstrap with the first username's person ID, then synchronizes that users snapshot.
pub async fn sync_people(
    state: &AuthState,
    users: &dyn UserStore,
    bootstrap: impl AsyncFnOnce(&str) -> Result<()>,
) -> Result<()> {
    let database = &state.database;
    let state = &state.library;
    let usernames: BTreeSet<_> = users.usernames()?.into_iter().collect();
    let transaction = database.begin().await?;
    let mut people: BTreeMap<_, _> = people_in_tenant(&transaction, TENANT_ID)
        .await?
        .into_iter()
        .map(|person| (person.username.clone(), person))
        .collect();
    transaction.commit().await?;
    let first = usernames
        .first()
        .context("user store returned no usernames")?;
    let creator = people
        .get(first)
        .map_or_else(|| primary_key().to_string(), |person| person.id.clone());
    bootstrap(&creator).await?;
    // Each person change and its product effects require their own handed transaction.
    for username in &usernames {
        let existing = people.remove(username);
        if existing
            .as_ref()
            .is_some_and(|person| person.removed_at.is_none())
        {
            continue;
        }
        let id = existing.map_or_else(
            || {
                if username == first {
                    creator.clone()
                } else {
                    primary_key().to_string()
                }
            },
            |person| person.id,
        );
        add_user(state, database, &id, username).await?;
    }
    for person in people
        .into_values()
        .filter(|person| person.removed_at.is_none())
    {
        let transaction = begin_change(database).await?;
        let result = state
            .run_write_in_transaction(&transaction, async |write| {
                remove_person(write, TENANT_ID, &person.id).await?;
                remove_credentials(write.transaction(), from_ref(&person.id)).await?;
                Ok::<_, anyhow::Error>(())
            })
            .await;
        finish_change(transaction, result.map(|_| ())).await?;
    }
    Ok(())
}

async fn add_user(
    state: &LibraryState,
    database: &DatabaseConnection,
    id: &str,
    username: &str,
) -> Result<()> {
    let input = PersonDetails::new(username.to_owned(), username.to_owned())?;
    let transaction = begin_change(database).await?;
    let result = state
        .run_write_in_transaction(&transaction, async |write| {
            add_person(write, TENANT_ID, id, input).await
        })
        .await;
    finish_change(transaction, result.map(|_| ())).await
}

async fn begin_change(database: &DatabaseConnection) -> Result<DatabaseTransaction> {
    Ok(database
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await?)
}

async fn finish_change<E: Into<anyhow::Error>>(
    transaction: DatabaseTransaction,
    result: Result<(), E>,
) -> Result<()> {
    if let Err(error) = result {
        let error = error.into();
        transaction
            .rollback()
            .await
            .with_context(|| format!("{error:#}; could not roll back person synchronization"))?;
        return Err(error);
    }
    transaction.commit().await?;
    Ok(())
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
