use lorebay_core::{
    Caller, CallerError, OrgRole, Person, PersonDetails, PersonError, Tenant, TenantError,
    TenantKind, Write, WriteOperation, lock_tenant_for_person_change, person_by_id,
};
use lorebay_http::{
    CALLER_ACCOUNT_DELETED, CALLER_ACCOUNT_STOPPED, NOT_FOUND_GENERIC, SERVER_INTERNAL,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::is_id_shaped;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::SetupLinkJoined;
use crate::domain::access::{AccessError, tenant_kind};
use crate::domain::account::{OrgJoin, OrgJoinMode, add_linked_person};
use crate::domain::account_deletion::{refuse_deleted_account, refuse_inactive_account};
use crate::domain::primary_key;
use crate::domain::profile::validate_name;
use crate::domain::sign_up;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::{account, account_person};
use crate::repository::account::AccountRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::{AuthState, begin_org_write, messages};

#[derive(Debug, Error)]
pub enum AddOrgPersonError {
    #[error("{}", self.message().english())]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error("{}", self.message().english())]
    AlreadyMember,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    NotFound,
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error("{}", self.message().english())]
    PersonalNamespace { name: String },
    #[error("{}", self.message().english())]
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
    /// The refusal's words; empty for failures answered as server errors.
    pub fn message(&self) -> Message {
        match self {
            Self::AccountDeleted => CallerError::AccountDeleted.message(),
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::AlreadyMember => message!(messages, "person-already-member"),
            Self::Caller(error) => error.message(),
            Self::Internal(_) => Message::default(),
            Self::NotFound => message!(messages, "auth-not-found-generic-org-or-account"),
            Self::Person(error) => error.message(),
            Self::PersonalNamespace { name } => {
                TenantError::PersonalNamespace { name: name.clone() }.message()
            }
            Self::RoleNotAllowed { tenant_name } => message!(
                messages,
                "auth-access-role-not-allowed-add",
                tenant_name = MessageValue::Text(tenant_name.clone())
            ),
            Self::Tenant(error) => error.message(),
        }
    }

    pub const fn code(&self) -> &'static str {
        match self {
            Self::AccountDeleted => CALLER_ACCOUNT_DELETED.code,
            Self::AccountStopped => CALLER_ACCOUNT_STOPPED.code,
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
            AccessError::AccountStopped => Self::AccountStopped,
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

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OrgAddAuth<'a> {
    pub tenant_id: Uuid,
    pub actor_account_id: Uuid,
    #[builder(default = None)]
    pub target_account_id: Option<Uuid>,
    pub caller: &'a Caller,
}

#[derive(Clone, Debug)]
pub(crate) struct AuthorizedOrgAdd {
    pub tenant: Tenant,
    pub target_account: Option<account::Model>,
}

#[derive(Debug)]
pub(crate) enum OrgAddAuthError {
    Add(AddOrgPersonError),
    TargetDeleted,
    TargetMissing,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OrgTargetJoin<'a> {
    pub tenant_id: Uuid,
    pub actor_account_id: Uuid,
    pub target_account_id: Uuid,
    pub username: String,
    pub name: String,
    pub role: OrgRole,
    pub caller: &'a Caller,
    #[builder(default = OrgJoinMode::Direct)]
    pub mode: OrgJoinMode,
}

pub(super) async fn authorize_org_admin(
    transaction: &DatabaseTransaction,
    join: &OrgPersonJoin,
    target: Option<Uuid>,
) -> Result<(), AddOrgPersonError> {
    let auth = OrgAddAuth::builder()
        .tenant_id(join.tenant_id)
        .actor_account_id(join.actor_account_id)
        .target_account_id(target)
        .caller(&join.caller)
        .build();
    match authorize_org_add(transaction, &auth).await {
        Ok(_) => Ok(()),
        Err(OrgAddAuthError::Add(error)) => Err(error),
        Err(OrgAddAuthError::TargetDeleted) => Err(AddOrgPersonError::AccountDeleted),
        Err(OrgAddAuthError::TargetMissing) => Err(AddOrgPersonError::NotFound),
    }
}

pub(crate) async fn authorize_org_add(
    transaction: &DatabaseTransaction,
    auth: &OrgAddAuth<'_>,
) -> Result<AuthorizedOrgAdd, OrgAddAuthError> {
    auth.caller
        .person()
        .map_err(|error| OrgAddAuthError::Add(error.into()))?;
    let (actor_present, target_account) =
        lock_add_accounts(transaction, auth.actor_account_id, auth.target_account_id)
            .await
            .map_err(|error| OrgAddAuthError::Add(error.into()))?;
    if !actor_present {
        return Err(OrgAddAuthError::Add(AddOrgPersonError::NotFound));
    }
    refuse_inactive_account(transaction, auth.actor_account_id)
        .await
        .map_err(|error| OrgAddAuthError::Add(error.into()))?;
    let tenant_id = auth.tenant_id.to_string();
    let tenant = lock_tenant_for_person_change(transaction, &tenant_id)
        .await
        .map_err(|error| OrgAddAuthError::Add(error.into()))?;
    authorize_locked_org_actor(transaction, auth, &tenant_id, &tenant.name)
        .await
        .map_err(OrgAddAuthError::Add)?;
    if let Some(target_id) = auth.target_account_id {
        if target_account.as_ref().is_none_or(sign_up::unconfirmed) {
            return Err(OrgAddAuthError::TargetMissing);
        }
        if let Err(error) = refuse_deleted_account(transaction, target_id).await {
            return Err(match error {
                AccessError::AccountDeleted => OrgAddAuthError::TargetDeleted,
                other => OrgAddAuthError::Add(other.into()),
            });
        }
    }
    Ok(AuthorizedOrgAdd {
        tenant,
        target_account,
    })
}

pub(crate) async fn lock_add_accounts(
    transaction: &DatabaseTransaction,
    actor_id: Uuid,
    target_id: Option<Uuid>,
) -> Result<(bool, Option<account::Model>), DbErr> {
    let accounts = AccountRepository {
        connection: transaction,
    };
    match target_id {
        Some(target) if target == actor_id => {
            let model = accounts.lock_for_no_key_update(actor_id).await?;
            Ok((model.is_some(), model))
        }
        Some(target) if actor_id < target => {
            let actor = accounts.lock_key_share(actor_id).await?.is_some();
            let target_model = accounts.lock_for_no_key_update(target).await?;
            Ok((actor, target_model))
        }
        Some(target) => {
            let target_model = accounts.lock_for_no_key_update(target).await?;
            let actor = accounts.lock_key_share(actor_id).await?.is_some();
            Ok((actor, target_model))
        }
        None => Ok((accounts.lock_key_share(actor_id).await?.is_some(), None)),
    }
}

async fn authorize_locked_org_actor(
    transaction: &DatabaseTransaction,
    auth: &OrgAddAuth<'_>,
    tenant_id: &str,
    tenant_name: &str,
) -> Result<(), AddOrgPersonError> {
    let actor = AccountPersonRepository {
        connection: transaction,
    }
    .lock_share(auth.actor_account_id, auth.tenant_id)
    .await?;
    verify_org_admin_actor(transaction, auth.caller, tenant_id, tenant_name, actor).await
}

pub(crate) async fn verify_org_admin_actor(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    tenant_id: &str,
    tenant_name: &str,
    actor_link: Option<account_person::Model>,
) -> Result<(), AddOrgPersonError> {
    let actor = actor_link.ok_or(AddOrgPersonError::NotFound)?;
    let person = person_by_id(transaction, tenant_id, &actor.person_id.to_string())
        .await?
        .filter(|person| person.removed_at.is_none())
        .ok_or(AddOrgPersonError::NotFound)?;
    if caller.tenant_id != tenant_id || caller.person_id() != person.id {
        return Err(AddOrgPersonError::NotFound);
    }
    if tenant_kind(transaction, tenant_id).await? == TenantKind::Personal {
        return Err(AddOrgPersonError::PersonalNamespace {
            name: tenant_name.to_owned(),
        });
    }
    if caller.tenant_kind != TenantKind::Org {
        return Err(AddOrgPersonError::NotFound);
    }
    if actor.role.as_deref() != Some(OrgRole::Admin.as_str()) {
        return Err(AddOrgPersonError::RoleNotAllowed {
            tenant_name: tenant_name.to_owned(),
        });
    }
    Ok(())
}

async fn add_target(
    write: &mut Write<'_>,
    join: &OrgPersonJoin,
) -> Result<Person, AddOrgPersonError> {
    let target = OrgTargetJoin::builder()
        .tenant_id(join.tenant_id)
        .actor_account_id(join.actor_account_id)
        .target_account_id(join.target_account_id)
        .username(join.username.clone())
        .name(join.name.clone())
        .role(join.role)
        .caller(&join.caller)
        .build();
    match join_org_target(write, &target).await? {
        (SetupLinkJoined::Added(person), _) => Ok(person),
        (SetupLinkJoined::AlreadyIn(_), _) => Err(AddOrgPersonError::AlreadyMember),
    }
}

pub(crate) async fn join_org_target(
    write: &mut Write<'_>,
    join: &OrgTargetJoin<'_>,
) -> Result<(SetupLinkJoined, Option<String>), AddOrgPersonError> {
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
            write.finish_without_record();
            return Ok((SetupLinkJoined::AlreadyIn(person), link.role.clone()));
        }
        (
            link.person_id,
            PersonDetails::new(join.username.clone(), person.name)?,
            Some(person.username),
        )
    } else {
        validate_name(&join.name, write.state().settings().core.texts.name)?;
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
        .mode(join.mode)
        .new_link_role(join.role)
        .caller(Some(join.caller))
        .has_link(link.is_some())
        .build();
    let joined = SetupLinkJoined::Added(add_linked_person(write, &input).await?);
    if link.is_some() {
        AccountPersonRepository {
            connection: write.transaction(),
        }
        .set_role(join.target_account_id, join.tenant_id, join.role.as_str())
        .await?;
    }
    Ok((joined, Some(join.role.as_str().to_owned())))
}
