use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, FixedOffset};
use lorebay_core::{
    Caller, CliSignInEndReason, LibraryState, NewTenant, OperationWriteRecord, Person,
    PersonAddOffer, PersonDetails, PersonError, RecordRef, Refs, TenantDetails, TenantKind,
    TenantSlug, Write, WriteOperation, WriteScope, add_person, add_person_as, add_person_for,
    add_person_from_setup_link, create_tenant, lock_tenant_for_person_change, people_in_tenant,
    person_by_id, remove_person,
};
use lorebay_database::Database;
use lorebay_types::{Clock, unix_millis};
use sea_orm::{DatabaseTransaction, IntoActiveModel, TransactionTrait};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_change::read_personal_slug;
use super::stored::stored_time;
use super::tenant_deletion::{CliTenantEnding, end_tenant_credentials};
use super::users::{UsersFileAccountMap, UsersFileAccounts};
use super::write::{PreparedWrite, finish_write};
use super::{primary_key, stored::require_stored_id};
use crate::OrgRole;
use crate::entity::{account, account_person};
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
                None => provision_account(state, username, self.map.as_ref())
                    .await
                    .with_context(|| {
                        format!("could not provision account for username {username}")
                    })?,
            };
            resolved.insert(username.clone(), account);
            if linked
                .get(&account)
                .is_some_and(|id| people.contains_key(&id.to_string()))
            {
                continue;
            }
            join_org(library, database, org_tenant_id, account)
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
                remove_member(
                    library,
                    database,
                    state.clock.as_ref(),
                    org_tenant_id,
                    *account_id,
                )
                .await
                .with_context(|| format!("could not remove username {username} from the org"))?;
            }
        }
        self.account_ids
            .set(resolved)
            .map_err(|_| anyhow::anyhow!("users_file accounts are already applied"))?;
        Ok(())
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NewAccountRow {
    pub(crate) name: String,
    #[builder(default = None)]
    pub(crate) email: Option<String>,
    #[builder(default = None)]
    pub(crate) email_key: Option<String>,
    #[builder(default = None)]
    pub(crate) email_verified_at: Option<DateTime<FixedOffset>>,
    pub(crate) username_confirmed: bool,
    pub(crate) created_at: DateTime<FixedOffset>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonalAccountIds {
    pub(crate) account_id: Uuid,
    pub(crate) tenant_id: Uuid,
    pub(crate) person_id: Uuid,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OrgJoin<'a> {
    pub(crate) account_id: Uuid,
    pub(crate) tenant_id: &'a str,
    pub(crate) person_id: Uuid,
    pub(crate) details: PersonDetails,
    pub(crate) new_link_role: OrgRole,
    /// Authorizes the add as this actor in the join's org; the enclosing operation checks their permission.
    #[builder(default = None)]
    pub(crate) caller: Option<&'a Caller>,
    #[builder(default = None)]
    pub(crate) setup_offer: Option<PersonAddOffer>,
    pub(crate) has_link: bool,
}

/// Creates the Personal namespace, its person and the account rows in one write and returns the creation time.
pub(crate) async fn write_personal_account(
    write: &mut Write<'_>,
    ids: &PersonalAccountIds,
    username: &TenantSlug,
    row: NewAccountRow,
) -> Result<DateTime<FixedOffset>> {
    let tenant_id = ids.tenant_id.to_string();
    let person_id = ids.person_id.to_string();
    create_tenant(
        write,
        None,
        NewTenant::builder()
            .kind(TenantKind::Personal)
            .creator_account_id(Some(ids.account_id))
            .id(tenant_id.clone())
            .details(TenantDetails::new(row.name.clone(), username.clone())?)
            .creator_person_id(Some(person_id.clone()))
            .build(),
    )
    .await?;
    add_person(
        write,
        &tenant_id,
        TenantKind::Personal,
        &person_id,
        PersonDetails::new(username.as_str().to_owned(), row.name.clone())?,
    )
    .await?;
    insert_account(write.transaction(), ids, row).await
}

pub(crate) fn account_scoped_record(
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

/// Adds and links the account's person in the org under the locks held by the caller.
pub(crate) async fn add_linked_person(
    write: &mut Write<'_>,
    join: &OrgJoin<'_>,
) -> Result<Person, PersonError> {
    let details = join.details.clone();
    let person = if let Some(caller) = join.caller {
        if caller.tenant_kind != TenantKind::Org
            || require_stored_id(&caller.tenant_id)? != require_stored_id(join.tenant_id)?
        {
            return Err(PersonError::Internal(anyhow::anyhow!(
                "The caller must match the join's org"
            )));
        }
        let target_id = join.person_id.to_string();
        if let Some(offer) = join.setup_offer {
            add_person_from_setup_link(write, caller, details, offer).await?
        } else if caller.person_id() == target_id {
            add_person_as(write, caller, details).await?
        } else {
            add_person_for(write, caller, &target_id, details).await?
        }
    } else {
        add_person(
            write,
            join.tenant_id,
            TenantKind::Org,
            &join.person_id.to_string(),
            details,
        )
        .await?
    };
    if !join.has_link {
        let model = account_person::Model {
            account_id: join.account_id,
            tenant_id: require_stored_id(join.tenant_id)?,
            person_id: join.person_id,
            role: Some(join.new_link_role.as_str().into()),
        }
        .into_active_model();
        AccountPersonRepository::builder()
            .connection(write.transaction())
            .build()
            .insert(model)
            .await?;
    }
    Ok(person)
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
    state: &AuthState,
    username: &str,
    map: &dyn UsersFileAccountMap,
) -> Result<Uuid> {
    let slug = TenantSlug::try_from(username.to_owned())?;
    let ids = PersonalAccountIds::builder()
        .account_id(primary_key())
        .tenant_id(primary_key())
        .person_id(primary_key())
        .build();
    let transaction = begin_org_write(&state.database).await?;
    let result = async {
        // Another startup may have provisioned this username since the batched read.
        if let Some(existing_id) = map.all(&transaction).await?.get(username).copied() {
            return Ok::<_, anyhow::Error>(PreparedWrite::empty(existing_id));
        }
        let mut outcome = state
            .library
            .run_write_in_transaction(&transaction, async |write| {
                let row = NewAccountRow::builder()
                    .name(username)
                    .username_confirmed(true)
                    .created_at(stored_time(unix_millis(state.clock.now())?)?)
                    .build();
                let now = write_personal_account(write, &ids, &slug, row).await?;
                map.insert(write.transaction(), username, ids.account_id, now)
                    .await?;
                Ok::<_, anyhow::Error>(ids.account_id)
            })
            .await?;
        outcome.records.insert(
            0,
            account_scoped_record(
                WriteOperation::CreateAccount,
                ids.account_id,
                "account",
                ids.account_id,
            ),
        );
        Ok(PreparedWrite::from(outcome))
    }
    .await;
    finish_write(&state.library, transaction, result, "account provisioning").await
}

pub(crate) fn scoped_record(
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
    ids: &PersonalAccountIds,
    row: NewAccountRow,
) -> Result<DateTime<FixedOffset>> {
    let now = row.created_at;
    AccountRepository::builder()
        .connection(transaction)
        .build()
        .insert(
            account::Model {
                id: ids.account_id,
                namespace_tenant_id: ids.tenant_id,
                name: row.name,
                email: row.email,
                email_key: row.email_key,
                email_verified_at: row.email_verified_at,
                username_confirmed_at: row.username_confirmed.then_some(now),
                time_zone: "UTC".into(),
                photo_object_id: None,
                signed_in_before: false,
                signed_out_before: None,
                created_at: now,
                updated_at: now,
            }
            .into_active_model(),
        )
        .await?;
    AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .insert(
            account_person::Model {
                account_id: ids.account_id,
                tenant_id: ids.tenant_id,
                person_id: ids.person_id,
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
) -> Result<()> {
    let transaction = begin_org_write(database).await?;
    let result = async {
        // FOR SHARE conflicts with change_profile's NO KEY UPDATE, so a join or a return reads committed profile values.
        let account = AccountRepository::builder()
            .connection(&transaction)
            .build()
            .lock_share(account_id)
            .await?
            .context("missing account")?;
        lock_tenant_for_person_change(&transaction, org_tenant_id).await?;
        let tenant_id = require_stored_id(org_tenant_id)?;
        let links = AccountPersonRepository::builder()
            .connection(&transaction)
            .build();
        let link = links.by_account_and_tenant(account_id, tenant_id).await?;
        let username = read_personal_slug(&transaction, account.namespace_tenant_id).await?;
        let (id, input) = if let Some(link) = &link {
            let person = person_by_id(&transaction, org_tenant_id, &link.person_id.to_string())
                .await?
                .context("missing linked org person")?;
            if person.removed_at.is_none() {
                return Ok::<_, anyhow::Error>(PreparedWrite::empty(()));
            }
            // Renames skip removed people, so a returning person takes the account's current username.
            (link.person_id, PersonDetails::new(username, person.name)?)
        } else {
            (primary_key(), PersonDetails::new(username, account.name)?)
        };
        let join = OrgJoin::builder()
            .account_id(account_id)
            .tenant_id(org_tenant_id)
            .person_id(id)
            .details(input)
            .new_link_role(OrgRole::Member)
            .caller(None)
            .has_link(link.is_some())
            .build();
        let outcome = state
            .run_write_in_transaction(&transaction, async |write| {
                add_linked_person(write, &join).await?;
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        Ok(PreparedWrite::from(outcome))
    }
    .await;
    finish_write(state, transaction, result, "org join").await
}

async fn remove_member(
    state: &LibraryState,
    database: &Database,
    clock: &dyn Clock,
    org_tenant_id: &str,
    account_id: Uuid,
) -> Result<()> {
    let now = unix_millis(clock.now())?;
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
        let tenant_uuid = require_stored_id(org_tenant_id)?;
        state
            .run_write_in_transaction(&transaction, async |write| {
                end_tenant_credentials(
                    state,
                    write.transaction(),
                    (tenant_uuid, Some(account_id)),
                    CliTenantEnding::Retain {
                        now,
                        reason: CliSignInEndReason::Removed,
                    },
                    super::tenant_deletion::AgentTenantEnding::Retain(
                        super::agent_ending::AgentEnding::new(now, "removed", None),
                    ),
                )
                .await?;
                remove_person(write, org_tenant_id, &link.person_id.to_string()).await?;
                Ok::<_, anyhow::Error>(())
            })
            .await
    }
    .await;
    finish_write(
        state,
        transaction,
        result.map(PreparedWrite::from),
        "org member removal",
    )
    .await
}
