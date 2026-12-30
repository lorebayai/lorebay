use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, FixedOffset};
use lorebay_core::{
    Caller, CliSignInEndReason, LibraryState, NewTenant, OperationWriteRecord, Person,
    PersonAddOffer, PersonAddVia, PersonChange, PersonDetails, PersonError, RecordRef, Refs,
    RoleChange, TenantDetails, TenantKind, TenantSlug, Write, WriteOperation, WriteScope,
    add_person, add_person_approved, add_person_for, add_person_from_setup_link,
    change_person_with_role, create_tenant, lock_tenant_for_person_change, people_in_tenant,
    person_by_id, remove_person, taken_tenant_slugs,
};
use lorebay_database::Database;
use lorebay_messages::Locale;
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
use crate::{AuthState, PreparedPassword, begin_org_write, set_password_in};

impl UsersFileAccounts {
    /// Synchronizes accounts, mapping rows and org people, then populates the in-memory ID map.
    pub async fn apply(&self, state: &AuthState, org_tenant_id: &str) -> Result<()> {
        ensure!(
            !self.hashes.is_empty(),
            "users_file accounts cannot be empty"
        );
        let snapshot = read_sync_state(&state.database, org_tenant_id, self.map.as_ref()).await?;
        self.refuse_held_admin_usernames(state, &snapshot.mapped)
            .await?;
        let mut resolved = BTreeMap::new();
        // Each person change and its product effects require their own handed transaction.
        for username in self.hashes.keys() {
            let account = self
                .sync_user(state, org_tenant_id, username, &snapshot)
                .await?;
            resolved.insert(username.clone(), account);
        }
        for (username, account_id) in &snapshot.mapped {
            if resolved.contains_key(username) {
                continue;
            }
            if let Some(link) = snapshot.linked.get(account_id)
                && snapshot.people.contains_key(&link.person_id.to_string())
            {
                remove_member(
                    &state.library,
                    &state.database,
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

    async fn refuse_held_admin_usernames(
        &self,
        state: &AuthState,
        mapped: &BTreeMap<String, Uuid>,
    ) -> Result<()> {
        if self
            .admins
            .keys()
            .all(|username| mapped.contains_key(username))
        {
            return Ok(());
        }
        let transaction = begin_org_write(&state.database).await?;
        let current_mapped = self.map.all(&transaction).await?;
        let unmapped: Vec<_> = self
            .admins
            .iter()
            .filter(|(username, _)| !current_mapped.contains_key(*username))
            .collect();
        let slugs = unmapped
            .iter()
            .map(|(username, _)| TenantSlug::try_from((*username).clone()))
            .collect::<Result<Vec<_>, _>>()?;
        let taken = taken_tenant_slugs(&transaction, &slugs).await?;
        for (username, name) in unmapped {
            ensure!(
                !taken.contains(username),
                "Server admin {name} ({username}): another account holds this username"
            );
        }
        transaction.commit().await?;
        Ok(())
    }

    async fn sync_user(
        &self,
        state: &AuthState,
        org_tenant_id: &str,
        username: &str,
        snapshot: &SyncSnapshot,
    ) -> Result<Uuid> {
        let account = match snapshot.mapped.get(username) {
            Some(id) => *id,
            None => provision_account(state, username, username, self.map.as_ref())
                .await
                .with_context(|| format!("could not provision account for username {username}"))?,
        };
        let named = self.admins.contains_key(username);
        let active = snapshot.active(account);
        if active.is_none() {
            let role = if named {
                OrgRole::Admin
            } else {
                OrgRole::Member
            };
            join_org(
                &state.library,
                &state.database,
                org_tenant_id,
                account,
                role,
            )
            .await
            .with_context(|| format!("could not add username {username} to the org"))?;
        }
        // Promote only: re-checked under lock, which also covers a peer process's join since the snapshot.
        if named && active.is_none_or(|link| link.role.as_deref() != Some(OrgRole::Admin.as_str()))
        {
            promote_configured_admin(&state.library, &state.database, org_tenant_id, account)
                .await
                .with_context(|| format!("could not promote username {username} to org admin"))?;
        }
        Ok(account)
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NewAccountRow {
    pub(crate) name: String,
    pub(crate) time_zone: String,
    #[builder(default = None)]
    pub(crate) language_detected: Option<Locale>,
    #[builder(default = None)]
    pub(crate) email: Option<String>,
    #[builder(default = None)]
    pub(crate) email_key: Option<String>,
    #[builder(default = None)]
    pub(crate) email_verified_at: Option<DateTime<FixedOffset>>,
    pub(crate) username_confirmed: bool,
    #[builder(default = None)]
    pub(crate) adding_tenant_id: Option<Uuid>,
    pub(crate) created_at: DateTime<FixedOffset>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonalAccountIds {
    pub(crate) account_id: Uuid,
    pub(crate) tenant_id: Uuid,
    pub(crate) person_id: Uuid,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum OrgJoinMode {
    /// The approval already judged the add, so the join records no second operation.
    Approved,
    Direct,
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
    #[builder(default = OrgJoinMode::Direct)]
    pub(crate) mode: OrgJoinMode,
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

pub(crate) async fn create_database_account(
    library: &LibraryState,
    transaction: &DatabaseTransaction,
    username: &TenantSlug,
    row: NewAccountRow,
    password: Option<&PreparedPassword>,
) -> Result<PreparedWrite<Uuid>> {
    let ids = PersonalAccountIds::builder()
        .account_id(primary_key())
        .tenant_id(primary_key())
        .person_id(primary_key())
        .build();
    let mut outcome = library
        .run_write_in_transaction(transaction, async |write| {
            write_personal_account(write, &ids, username, row).await?;
            if let Some(password) = password {
                set_password_in(write.transaction(), ids.account_id, password).await?;
            }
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
        if matches!(join.mode, OrgJoinMode::Approved) {
            add_person_approved(write, caller, &target_id, details).await?
        } else if let Some(offer) = join.setup_offer {
            add_person_from_setup_link(write, caller, details, offer).await?
        } else {
            let offer = PersonAddOffer::builder()
                .account(join.account_id)
                .role(join.new_link_role)
                .via(PersonAddVia::Caller)
                .build();
            add_person_for(write, caller, &target_id, details, offer).await?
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
    AccountRepository::builder()
        .connection(write.transaction())
        .build()
        .clear_adding_tenant(join.account_id)
        .await?;
    Ok(person)
}

pub(super) struct SyncSnapshot {
    people: BTreeMap<String, Person>,
    linked: BTreeMap<Uuid, account_person::Model>,
    mapped: BTreeMap<String, Uuid>,
}

impl SyncSnapshot {
    /// The account's link, if its person is in the org now.
    fn active(&self, account: Uuid) -> Option<&account_person::Model> {
        self.linked
            .get(&account)
            .filter(|link| self.people.contains_key(&link.person_id.to_string()))
    }

    pub(super) fn is_active_admin(&self, account: Uuid) -> bool {
        self.active(account)
            .is_some_and(|link| link.role.as_deref() == Some(OrgRole::Admin.as_str()))
    }
}

pub(super) async fn read_sync_state(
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
        .into_iter()
        .map(|link| (link.account_id, link))
        .collect();
    let mapped = map.all(&transaction).await?;
    transaction.commit().await?;
    Ok(SyncSnapshot {
        people,
        linked,
        mapped,
    })
}

pub(super) async fn provision_account(
    state: &AuthState,
    username: &str,
    name: &str,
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
                    .name(name)
                    .time_zone("UTC")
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
                adding_tenant_id: row.adding_tenant_id,
                name: row.name,
                email: row.email,
                email_key: row.email_key,
                email_verified_at: row.email_verified_at,
                hosted_change_claim_id: None,
                hosted_change_claim_expires_at: None,
                username_confirmed_at: row.username_confirmed.then_some(now),
                time_zone: row.time_zone,
                language: None,
                language_detected: row
                    .language_detected
                    .map(|locale| locale.as_str().to_owned()),
                photo_object_id: None,
                signed_in_before: false,
                signed_out_before: None,
                stopped_at: None,
                restarted_at: None,
                display_revision: 0,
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

pub(super) async fn join_org_in_write(
    write: &mut Write<'_>,
    account: &account::Model,
    org_tenant_id: &str,
    link: Option<&account_person::Model>,
    role: OrgRole,
) -> Result<Uuid> {
    let transaction = write.transaction();
    let account_id = account.id;
    let tenant_id = require_stored_id(org_tenant_id)?;
    let username = read_personal_slug(transaction, account.namespace_tenant_id).await?;
    let (id, input) = if let Some(link) = link {
        let person = person_by_id(transaction, org_tenant_id, &link.person_id.to_string())
            .await?
            .context("missing linked org person")?;
        if person.removed_at.is_none() {
            return Ok(link.person_id);
        }
        // Renames skip removed people, so a returning person takes the account's current username.
        (link.person_id, PersonDetails::new(username, person.name)?)
    } else {
        (
            primary_key(),
            PersonDetails::new(username, account.name.clone())?,
        )
    };
    let join = OrgJoin::builder()
        .account_id(account_id)
        .tenant_id(org_tenant_id)
        .person_id(id)
        .details(input)
        .new_link_role(role)
        .caller(None)
        .has_link(link.is_some())
        .build();

    add_linked_person(write, &join).await?;
    if join.has_link {
        AccountPersonRepository::builder()
            .connection(write.transaction())
            .build()
            .set_role(account_id, tenant_id, role.as_str())
            .await?;
    }
    Ok(id)
}

pub(super) async fn join_org(
    state: &LibraryState,
    database: &Database,
    org_tenant_id: &str,
    account_id: Uuid,
    role: OrgRole,
) -> Result<()> {
    let transaction = begin_org_write(database).await?;
    let result = async {
        // FOR NO KEY UPDATE conflicts with change_profile and clears adding_tenant_id without a lock upgrade.
        let account = AccountRepository::builder()
            .connection(&transaction)
            .build()
            .lock_for_no_key_update(account_id)
            .await?
            .context("missing account")?;
        lock_tenant_for_person_change(&transaction, org_tenant_id).await?;
        let tenant_id = require_stored_id(org_tenant_id)?;
        let links = AccountPersonRepository::builder()
            .connection(&transaction)
            .build();
        let link = links.lock_no_key_update(account_id, tenant_id).await?;
        if let Some(link) = &link {
            let person = person_by_id(&transaction, org_tenant_id, &link.person_id.to_string())
                .await?
                .context("missing linked org person")?;
            if person.removed_at.is_none() {
                return Ok(PreparedWrite::empty(()));
            }
        }
        let outcome = state
            .run_write_in_transaction(&transaction, async |write| {
                join_org_in_write(write, &account, org_tenant_id, link.as_ref(), role).await?;
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        Ok(PreparedWrite::from(outcome))
    }
    .await;
    finish_write(state, transaction, result, "org join").await
}

pub(super) async fn promote_configured_admin(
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
        let tenant_id = require_stored_id(org_tenant_id)?;
        let link = AccountPersonRepository::builder()
            .connection(&transaction)
            .build()
            .lock_no_key_update(account_id, tenant_id)
            .await?
            .context("missing org account link")?;
        let current = link
            .role
            .as_deref()
            .and_then(OrgRole::parse)
            .context("missing or invalid org role")?;
        if current == OrgRole::Admin {
            return Ok::<_, anyhow::Error>(PreparedWrite::empty(()));
        }
        let person = person_by_id(&transaction, org_tenant_id, &link.person_id.to_string())
            .await?
            .context("missing linked org person")?;
        if person.removed_at.is_some() {
            return Ok(PreparedWrite::empty(()));
        }
        let outcome = state
            .run_write_in_transaction(&transaction, async |write| {
                promote_org_admin_in_write(write, org_tenant_id, &link).await?;
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        Ok(PreparedWrite::from(outcome))
    }
    .await;
    finish_write(state, transaction, result, "org admin promotion").await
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
            .lock_for_no_key_update(account_id)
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

pub(super) async fn promote_org_admin_in_write(
    write: &mut Write<'_>,
    org_tenant_id: &str,
    link: &account_person::Model,
) -> Result<Uuid> {
    let current = link
        .role
        .as_deref()
        .and_then(OrgRole::parse)
        .context("missing or invalid org role")?;
    let person_id = link.person_id.to_string();
    let person = person_by_id(write.transaction(), org_tenant_id, &person_id)
        .await?
        .context("missing linked org person")?;
    if person.removed_at.is_some() || current == OrgRole::Admin {
        return Ok(link.person_id);
    }
    let change = PersonChange::builder()
        .details(PersonDetails::new(person.username, person.name)?)
        .role(RoleChange::between(current, Some(OrgRole::Admin)))
        .build();
    change_person_with_role(write, org_tenant_id, &person_id, change).await?;
    AccountPersonRepository::builder()
        .connection(write.transaction())
        .build()
        .set_role(link.account_id, link.tenant_id, OrgRole::Admin.as_str())
        .await?;
    Ok(link.person_id)
}
