use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use anyhow::{Context, Result, ensure};
use lorebay_core::{
    LibraryState, NewTenant, OperationWriteRecord, Person, PersonDetails, RecordRef, Refs,
    TenantDetails, TenantKind, TenantSlug, WriteOperation, WriteOutcome, WriteScope,
    active_person_by_username, add_person, create_tenant, delete_memberships_by_accounts,
    lock_tenant_for_person_change, people_in_tenant, remove_person, removed_people_by_username,
    tenants_by_slug,
};
use lorebay_database::Database;
use lorebay_types::now_millis;
use sea_orm::{ConnectionTrait, DatabaseTransaction, IntoActiveModel, TransactionTrait};
use uuid::Uuid;

use super::stored::stored_time;
use super::user_store::UserStore;
use super::{primary_key, stored::require_stored_id};
use crate::entity::{account, account_person};
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::device_sign_in_request::DeviceSignInRequestRepository;
use crate::repository::oauth_code::OauthCodeRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::{account::AccountRepository, account_person::AccountPersonRepository};
use crate::{AuthState, begin_org_write};

const ACCOUNT_LOOKUP_BATCH_SIZE: usize = 500;

/// Provisions personal accounts and synchronizes the users snapshot in the org's tenant.
pub async fn sync_people(
    state: &AuthState,
    users: &dyn UserStore,
    org_tenant_id: &str,
) -> Result<()> {
    let database = &state.database;
    let state = &state.library;
    let usernames = validated_users(users)?;
    let transaction = database.connection().begin().await?;
    let mut people: BTreeMap<_, _> = people_in_tenant(&transaction, org_tenant_id)
        .await?
        .into_iter()
        .filter(|person| person.removed_at.is_none())
        .map(|person| (person.username.clone(), person))
        .collect();
    let existing = existing_accounts(&transaction, usernames.keys().cloned().collect()).await?;
    transaction.commit().await?;
    // Each person change and its product effects require their own handed transaction.
    for (username, details) in usernames {
        if !existing.contains(&username) {
            provision_account(state, database, &username, details)
                .await
                .with_context(|| format!("could not provision account for username {username}"))?;
        }
        if people.remove(&username).is_some() {
            continue;
        }
        add_user(state, database, org_tenant_id, &username).await?;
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

fn validated_users(users: &dyn UserStore) -> Result<BTreeMap<String, TenantDetails>> {
    let usernames: BTreeSet<_> = users.usernames()?.into_iter().collect();
    ensure!(!usernames.is_empty(), "user store returned no usernames");
    usernames
        .into_iter()
        .map(|username| {
            let details = TenantSlug::try_from(username.clone())
                .and_then(|slug| TenantDetails::new(username.clone(), slug))
                .with_context(|| format!("could not provision account for username {username}"))?;
            Ok((username, details))
        })
        .collect()
}

async fn existing_accounts(
    transaction: &DatabaseTransaction,
    usernames: Vec<String>,
) -> Result<BTreeSet<String>> {
    let mut existing = BTreeSet::new();
    // Bound parameters for both slug and namespace lookups on every backend.
    for batch in usernames.chunks(ACCOUNT_LOOKUP_BATCH_SIZE) {
        let tenants = tenants_by_slug(transaction, batch).await?;
        let current: Vec<_> = tenants
            .iter()
            .filter(|(username, tenant)| **username == tenant.slug)
            .map(|(username, tenant)| Ok((username, require_stored_id(&tenant.id)?)))
            .collect::<Result<_>>()?;
        let ids: Vec<_> = current.iter().map(|(_, id)| *id).collect();
        let namespaces = AccountRepository::builder()
            .connection(transaction)
            .build()
            .namespace_ids(&ids)
            .await?;
        existing.extend(
            current
                .into_iter()
                .filter(|(_, id)| namespaces.contains(id))
                .map(|(username, _)| username.clone()),
        );
    }
    Ok(existing)
}

async fn find_account(
    transaction: &DatabaseTransaction,
    username: &str,
) -> Result<Option<account::Model>> {
    let tenants = tenants_by_slug(transaction, &[username.to_owned()]).await?;
    let Some(tenant) = tenants
        .get(username)
        .filter(|tenant| tenant.slug == username)
    else {
        return Ok(None);
    };
    Ok(AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_namespace(require_stored_id(&tenant.id)?)
        .await?)
}

async fn provision_account(
    state: &LibraryState,
    database: &Database,
    username: &str,
    details: TenantDetails,
) -> Result<()> {
    let account_id = primary_key();
    let tenant_id = primary_key();
    let person_id = primary_key();
    let transaction = begin_org_write(database).await?;
    let result = async {
        // Another startup may have provisioned this miss since the batched read.
        if find_account(&transaction, username).await?.is_some() {
            return Ok::<_, anyhow::Error>(None);
        }
        let mut outcome = state
            .run_write_in_transaction(&transaction, async |write| {
                create_tenant(
                    write,
                    None,
                    NewTenant::builder()
                        .id(tenant_id.to_string())
                        .details(details)
                        .creator_person_id(Some(person_id.to_string()))
                        .build(),
                )
                .await?;
                add_person(
                    write,
                    &tenant_id.to_string(),
                    TenantKind::Personal,
                    &person_id.to_string(),
                    PersonDetails::new(username.to_owned(), username.to_owned())?,
                )
                .await?;
                insert_account(
                    write.transaction(),
                    account_id,
                    tenant_id,
                    person_id,
                    username,
                )
                .await?;
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        outcome.records.insert(0, account_record(account_id));
        Ok(Some(outcome))
    }
    .await;
    finish_change(state, transaction, result).await
}

fn account_record(id: Uuid) -> OperationWriteRecord {
    OperationWriteRecord::builder()
        .operation(WriteOperation::CreateAccount)
        .caller(None)
        .scope(WriteScope::Account(id.to_string()))
        .space_id(None)
        .refs(vec![
            Refs::builder()
                .record(Some(RecordRef::builder().kind("account").id(id).build()))
                .build(),
        ])
        .build()
}

async fn insert_account<C: ConnectionTrait>(
    transaction: &C,
    account_id: Uuid,
    tenant_id: Uuid,
    person_id: Uuid,
    username: &str,
) -> Result<()> {
    let now = stored_time(now_millis()?)?;
    AccountRepository::builder()
        .connection(transaction)
        .build()
        .insert(
            account::Model {
                id: account_id,
                namespace_tenant_id: tenant_id,
                name: username.to_owned(),
                email: None,
                email_key: None,
                email_verified_at: None,
                username_confirmed_at: Some(now),
                time_zone: "UTC".into(),
                photo_object_id: None,
                signed_out_before: None,
                created_at: now,
            }
            .into_active_model(),
        )
        .await?;
    AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .insert(
            account_person::Model {
                account_id,
                tenant_id,
                person_id,
                role: None,
            }
            .into_active_model(),
        )
        .await?;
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
