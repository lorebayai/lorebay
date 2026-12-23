use lorebay_core::{
    Caller, CallerError, OrgRole, Person, PersonDetails, PersonError, TenantError, TenantKind,
    Write, WriteOperation, lock_tenant_for_person_change, person_by_id,
};
use lorebay_http::{CALLER_ACCOUNT_DELETED, NOT_FOUND_GENERIC, SERVER_INTERNAL};
use lorebay_types::is_id_shaped;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::access::{AccessError, tenant_kind};
use crate::domain::account::{OrgJoin, add_linked_person};
use crate::domain::account_deletion::refuse_deleted_account;
use crate::domain::primary_key;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::repository::account::AccountRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::{AuthState, begin_org_write};

#[derive(Debug, Error)]
pub enum AddOrgPersonError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("This account already belongs to the org.")]
    AlreadyMember,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Org or account not found")]
    NotFound,
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error("{name}'s org is only for {name}, so no one else can join it.")]
    PersonalNamespace { name: String },
    #[error("Only admins of {tenant_name} can add people.")]
    RoleNotAllowed { tenant_name: String },
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgPersonJoin {
    pub tenant_id: Uuid,
    pub actor_account_id: Uuid,
    pub target_account_id: Uuid,
    pub username: String,
    pub name: String,
    pub role: OrgRole,
    pub caller: Caller,
}

impl AddOrgPersonError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::AccountDeleted => CALLER_ACCOUNT_DELETED.code,
            Self::AlreadyMember => "person.already_member",
            Self::Caller(error) => error.code(),
            Self::Internal(_) => SERVER_INTERNAL.code,
            Self::NotFound => NOT_FOUND_GENERIC.code,
            Self::Person(error) => error.code(),
            Self::PersonalNamespace { .. } => "tenant.personal_namespace",
            Self::RoleNotAllowed { .. } => "access.role_not_allowed",
            Self::Tenant(error) => error.code(),
        }
    }
}

impl From<DbErr> for AddOrgPersonError {
    fn from(error: DbErr) -> Self {
        Self::Internal(error.into())
    }
}

impl From<AccessError> for AddOrgPersonError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            error => Self::Internal(error.into()),
        }
    }
}

/// Adds an existing account to an org as its active admin, restoring a removed link when present.
/// Restoration keeps the person ID, name and creation time, and applies the requested role.
/// The person and account link commit together, with the admin as the AddPerson caller.
pub async fn add_org_person(
    state: &AuthState,
    join: OrgPersonJoin,
) -> Result<Person, AddOrgPersonError> {
    let transaction = begin_org_write(&state.database).await?;
    let result = state
        .library
        .run_write_in_transaction(&transaction, async |write| add_in(write, &join).await)
        .await
        .map(PreparedWrite::from);
    finish_write(&state.library, transaction, result, "hosted org person add").await
}

pub(super) async fn add_in(
    write: &mut Write<'_>,
    join: &OrgPersonJoin,
) -> Result<Person, AddOrgPersonError> {
    write
        .ask_caller_policy(&join.caller, WriteOperation::AddPerson)
        .await??;
    authorize_org_admin(write.transaction(), join, Some(join.target_account_id)).await?;
    add_target(write, join).await
}

pub(super) async fn authorize_org_admin(
    transaction: &DatabaseTransaction,
    join: &OrgPersonJoin,
    target: Option<Uuid>,
) -> Result<(), AddOrgPersonError> {
    join.caller.person()?;
    let accounts = AccountRepository {
        connection: transaction,
    };
    let mut ids = vec![join.actor_account_id];
    ids.extend(target);
    ids.sort_unstable();
    ids.dedup();
    // Account locks precede the tenant lock, in the same order as person changes.
    for id in ids {
        accounts
            .lock_key_share(id)
            .await?
            .ok_or(AddOrgPersonError::NotFound)?;
        refuse_deleted_account(transaction, id).await?;
    }
    let tenant_id = join.tenant_id.to_string();
    let tenant = lock_tenant_for_person_change(transaction, &tenant_id).await?;
    let links = AccountPersonRepository {
        connection: transaction,
    };
    let actor = links
        .lock_share(join.actor_account_id, join.tenant_id)
        .await?
        .ok_or(AddOrgPersonError::NotFound)?;
    let person = person_by_id(transaction, &tenant_id, &actor.person_id.to_string())
        .await?
        .filter(|person| person.removed_at.is_none())
        .ok_or(AddOrgPersonError::NotFound)?;
    if join.caller.tenant_id != tenant_id || join.caller.person_id() != person.id {
        return Err(AddOrgPersonError::NotFound);
    }
    if tenant_kind(transaction, &tenant_id).await? == TenantKind::Personal {
        return Err(AddOrgPersonError::PersonalNamespace { name: tenant.name });
    }
    if join.caller.tenant_kind != TenantKind::Org {
        return Err(AddOrgPersonError::NotFound);
    }
    if actor.role.as_deref() != Some(OrgRole::Admin.as_str()) {
        return Err(AddOrgPersonError::RoleNotAllowed {
            tenant_name: tenant.name,
        });
    }
    Ok(())
}

async fn add_target(
    write: &mut Write<'_>,
    join: &OrgPersonJoin,
) -> Result<Person, AddOrgPersonError> {
    let links = AccountPersonRepository {
        connection: write.transaction(),
    };
    let link = if join.actor_account_id == join.target_account_id {
        links
            .lock_share(join.target_account_id, join.tenant_id)
            .await?
    } else {
        links
            .lock_no_key_update(join.target_account_id, join.tenant_id)
            .await?
    };
    let details = PersonDetails::new(join.username.clone(), join.name.clone())?;
    let (id, details, stored_username) = if let Some(link) = &link {
        let person = person_by_id(
            write.transaction(),
            &join.tenant_id.to_string(),
            &link.person_id.to_string(),
        )
        .await?
        .ok_or(AddOrgPersonError::NotFound)?;
        if person.removed_at.is_none() {
            return Err(AddOrgPersonError::AlreadyMember);
        }
        (
            link.person_id,
            PersonDetails::new(join.username.clone(), person.name)?,
            Some(person.username),
        )
    } else {
        (primary_key(), details, None)
    };
    // A person coming back keeps their username; any other is new.
    if stored_username.as_ref() != Some(&join.username) && is_id_shaped(&join.username) {
        return Err(PersonError::InvalidName.into());
    }
    let input = OrgJoin::builder()
        .account_id(join.target_account_id)
        .tenant_id(join.caller.tenant_id.as_str())
        .person_id(id)
        .details(details)
        .new_link_role(join.role)
        .caller(Some(&join.caller))
        .has_link(link.is_some())
        .build();
    let person = add_linked_person(write, &input).await?;
    if link.is_some() {
        AccountPersonRepository {
            connection: write.transaction(),
        }
        .set_role(join.target_account_id, join.tenant_id, join.role.as_str())
        .await?;
    }
    Ok(person)
}
