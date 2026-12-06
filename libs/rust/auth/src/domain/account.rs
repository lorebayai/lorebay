use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use anyhow::{Context, Result, ensure};
use lorebay_core::{
    LibraryState, Person, PersonDetails, TenantKind, WriteOutcome, active_person_by_username,
    add_person, delete_memberships_by_accounts, lock_tenant_for_person_change, people_in_tenant,
    remove_person, removed_people_by_username,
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
        .filter(|person| person.removed_at.is_none())
        .map(|person| (person.username.clone(), person))
        .collect();
    transaction.commit().await?;
    // Each person change and its product effects require their own handed transaction.
    for username in &usernames {
        if people.remove(username).is_some() {
            continue;
        }
        add_user(state, database, org_tenant_id, username).await?;
    }
    for person in people.into_values() {
        let transaction = begin_change(database).await?;
        let result = state
            .run_write_in_transaction(&transaction, async |write| {
                remove_person(write, org_tenant_id, &person.id).await?;
                remove_credentials(write.transaction(), &person).await?;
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
    let transaction = begin_org_write(database).await?;
    let result = async {
        lock_tenant_for_person_change(&transaction, org_tenant_id).await?;
        if active_person_by_username(&transaction, org_tenant_id, username)
            .await?
            .is_some()
        {
            return Ok::<_, anyhow::Error>(None);
        }
        let mut candidates =
            removed_people_by_username(&transaction, org_tenant_id, username).await?;
        ensure!(
            candidates.len() <= 1,
            "ambiguous restoration for username {username}: multiple removed people"
        );
        let (id, input) = match candidates.pop() {
            Some(person) => (person.id, PersonDetails::new(person.username, person.name)?),
            None => (
                primary_key().to_string(),
                PersonDetails::new(username.to_owned(), username.to_owned())?,
            ),
        };
        let outcome = state
            .run_write_in_transaction(&transaction, async |write| {
                add_person(write, org_tenant_id, TenantKind::Org, &id, input).await?;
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

async fn remove_credentials(transaction: &DatabaseTransaction, person: &Person) -> Result<()> {
    let ids = from_ref(&person.id);
    DeviceSignInRequestRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_accounts(ids)
        .await?;
    delete_memberships_by_accounts(transaction, &person.tenant_id, ids).await?;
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
