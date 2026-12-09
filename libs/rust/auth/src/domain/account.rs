use std::collections::BTreeMap;
use std::slice::from_ref;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, FixedOffset};
use lorebay_core::{
    LibraryState, NewTenant, OperationWriteRecord, Person, PersonDetails, RecordRef, Refs,
    TenantDetails, TenantKind, TenantSlug, WriteOperation, WriteOutcome, WriteScope, add_person,
    create_tenant, delete_memberships_by_accounts, lock_tenant_for_person_change, people_in_tenant,
    person_by_id, remove_person,
};
use lorebay_database::Database;
use lorebay_types::now_millis;
use sea_orm::{DatabaseTransaction, IntoActiveModel, TransactionTrait};
use uuid::Uuid;

use super::stored::stored_time;
use super::users::{UsersFileAccountMap, UsersFileAccounts};
use super::{primary_key, stored::require_stored_id};
use crate::entity::{account, account_person};
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::device_sign_in_request::DeviceSignInRequestRepository;
use crate::repository::oauth_code::OauthCodeRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::{account::AccountRepository, account_person::AccountPersonRepository};
use crate::{AuthState, begin_org_write};

impl UsersFileAccounts {
    /// Synchronizes accounts, mapping rows and org people, then populates the in-memory ID map.
    pub async fn apply(&self, state: &AuthState, org_tenant_id: &str) -> Result<()> {
        ensure!(
            !self.hashes.is_empty(),
            "users_file accounts cannot be empty"
        );
        let database = &state.database;
        let library = &state.library;
        let (people, linked, mapped) =
            read_sync_state(database, org_tenant_id, self.map.as_ref()).await?;
        let mut resolved = BTreeMap::new();
        // Each person change and its product effects require their own handed transaction.
        for username in self.hashes.keys() {
            let account = match mapped.get(username) {
                Some(id) => *id,
                None => {
                    let details = TenantSlug::try_from(username.clone())
                        .and_then(|slug| TenantDetails::new(username.clone(), slug))
                        .with_context(|| {
                            format!("could not provision account for username {username}")
                        })?;
                    provision_account(library, database, username, details, self.map.as_ref())
                        .await
                        .with_context(|| {
                            format!("could not provision account for username {username}")
                        })?
                }
            };
            resolved.insert(username.clone(), account);
            if linked
                .get(&account)
                .is_some_and(|id| people.contains_key(&id.to_string()))
            {
                continue;
            }
            join_org(library, database, org_tenant_id, account, username)
                .await
                .with_context(|| format!("could not add username {username} to the org"))?;
        }
        for (username, account_id) in &mapped {
            if resolved.contains_key(username) {
                continue;
            }
            if let Some(person_id) = linked.get(account_id)
                && people.contains_key(&person_id.to_string())
            {
                remove_member(library, database, org_tenant_id, *account_id)
                    .await
                    .with_context(|| {
                        format!("could not remove username {username} from the org")
                    })?;
            }
        }
        self.account_ids
            .set(resolved)
            .map_err(|_| anyhow::anyhow!("users_file accounts are already applied"))?;
        Ok(())
    }
}

type SyncSnapshot = (
    BTreeMap<String, Person>,
    BTreeMap<Uuid, Uuid>,
    BTreeMap<String, Uuid>,
);

async fn read_sync_state(
    database: &Database,
    org_tenant_id: &str,
    map: &dyn UsersFileAccountMap,
) -> Result<SyncSnapshot> {
    let transaction = database.connection().begin().await?;
    let people: BTreeMap<_, _> = people_in_tenant(&transaction, org_tenant_id)
        .await?
        .into_iter()
        .filter(|person| person.removed_at.is_none())
        .map(|person| (person.id.clone(), person))
        .collect();
    let links = AccountPersonRepository::builder()
        .connection(&transaction)
        .build()
        .in_tenant(require_stored_id(org_tenant_id)?)
        .await?;
    let linked: BTreeMap<_, _> = links
        .iter()
        .map(|link| (link.account_id, link.person_id))
        .collect();
    let mapped = map.all(&transaction).await?;
    transaction.commit().await?;
    Ok((people, linked, mapped))
}

async fn provision_account(
    state: &LibraryState,
    database: &Database,
    username: &str,
    details: TenantDetails,
    map: &dyn UsersFileAccountMap,
) -> Result<Uuid> {
    let mut account_id = primary_key();
    let tenant_id = primary_key();
    let person_id = primary_key();
    let transaction = begin_org_write(database).await?;
    let result = async {
        // Another startup may have provisioned this username since the batched read.
        if let Some(existing_id) = map.all(&transaction).await?.get(username).copied() {
            account_id = existing_id;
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
                let now = insert_account(
                    write.transaction(),
                    account_id,
                    tenant_id,
                    person_id,
                    username,
                )
                .await?;
                map.insert(write.transaction(), username, account_id, now)
                    .await?;
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        outcome.records.insert(
            0,
            account_scoped_record(
                WriteOperation::CreateAccount,
                account_id,
                "account",
                account_id,
            ),
        );
        Ok(Some(outcome))
    }
    .await;
    finish_change(state, transaction, result).await?;
    Ok(account_id)
}

pub(super) fn account_scoped_record(
    operation: WriteOperation,
    account_id: Uuid,
    kind: &'static str,
    id: Uuid,
) -> OperationWriteRecord {
    scoped_record(
        operation,
        WriteScope::Account(account_id.to_string()),
        kind,
        id,
    )
}

pub(super) fn scoped_record(
    operation: WriteOperation,
    scope: WriteScope,
    kind: &'static str,
    id: Uuid,
) -> OperationWriteRecord {
    OperationWriteRecord::builder()
        .operation(operation)
        .caller(None)
        .scope(scope)
        .space_id(None)
        .refs(vec![
            Refs::builder()
                .record(Some(RecordRef::builder().kind(kind).id(id).build()))
                .build(),
        ])
        .build()
}

async fn insert_account(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    tenant_id: Uuid,
    person_id: Uuid,
    username: &str,
) -> Result<DateTime<FixedOffset>> {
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
    Ok(now)
}

async fn join_org(
    state: &LibraryState,
    database: &Database,
    org_tenant_id: &str,
    account_id: Uuid,
    username: &str,
) -> Result<()> {
    let transaction = begin_org_write(database).await?;
    let result = async {
        AccountRepository::builder()
            .connection(&transaction)
            .build()
            .lock_key_share(account_id)
            .await?
            .context("missing account")?;
        lock_tenant_for_person_change(&transaction, org_tenant_id).await?;
        let tenant_id = require_stored_id(org_tenant_id)?;
        let links = AccountPersonRepository::builder()
            .connection(&transaction)
            .build();
        let link = links.by_account_and_tenant(account_id, tenant_id).await?;
        let (id, input) = if let Some(link) = &link {
            let person = person_by_id(&transaction, org_tenant_id, &link.person_id.to_string())
                .await?
                .context("missing linked org person")?;
            if person.removed_at.is_none() {
                return Ok::<_, anyhow::Error>(None);
            }
            (
                link.person_id,
                PersonDetails::new(person.username, person.name)?,
            )
        } else {
            (
                primary_key(),
                PersonDetails::new(username.to_owned(), username.to_owned())?,
            )
        };
        let outcome = state
            .run_write_in_transaction(&transaction, async |write| {
                add_person(
                    write,
                    org_tenant_id,
                    TenantKind::Org,
                    &id.to_string(),
                    input,
                )
                .await?;
                if link.is_none() {
                    let model = account_person::Model {
                        account_id,
                        tenant_id,
                        person_id: id,
                        role: Some("member".into()),
                    }
                    .into_active_model();
                    links.insert(model).await?;
                }
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        Ok(Some(outcome))
    }
    .await;
    finish_change(state, transaction, result).await
}

async fn remove_member(
    state: &LibraryState,
    database: &Database,
    org_tenant_id: &str,
    account_id: Uuid,
) -> Result<()> {
    let transaction = database.begin_write().await?;
    let result = async {
        AccountRepository::builder()
            .connection(&transaction)
            .build()
            .lock_key_share(account_id)
            .await?
            .context("missing account")?;
        lock_tenant_for_person_change(&transaction, org_tenant_id).await?;
        let link = AccountPersonRepository::builder()
            .connection(&transaction)
            .build()
            .lock_for_removal(account_id, require_stored_id(org_tenant_id)?)
            .await?
            .context("missing org account link")?;
        state
            .run_write_in_transaction(&transaction, async |write| {
                let person =
                    remove_person(write, org_tenant_id, &link.person_id.to_string()).await?;
                remove_credentials(write.transaction(), &person, account_id).await?;
                Ok::<_, anyhow::Error>(())
            })
            .await
    }
    .await;
    finish_change(state, transaction, result.map(Some)).await
}

async fn finish_change(
    state: &LibraryState,
    transaction: DatabaseTransaction,
    result: Result<Option<WriteOutcome<()>>>,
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
            transaction.rollback().await.with_context(|| {
                format!("{error:#}; could not roll back person synchronization")
            })?;
            Err(error)
        }
    }
}

pub(super) async fn remove_credentials(
    transaction: &DatabaseTransaction,
    person: &Person,
    account: Uuid,
) -> Result<()> {
    let account = account.to_string();
    let ids = from_ref(&account);
    DeviceSignInRequestRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_accounts(ids)
        .await?;
    delete_memberships_by_accounts(transaction, &person.tenant_id, from_ref(&person.id)).await?;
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
