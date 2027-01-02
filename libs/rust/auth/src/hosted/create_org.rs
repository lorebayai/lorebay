use lorebay_core::{
    ActorChannel, Caller, CallerError, NewSpace, NewTenant, Person, PersonDetails, PersonError,
    Space, SpaceError, SpaceInputError, Tenant, TenantDetails, TenantError, TenantKind, Write,
    WriteOperation, add_person, create_space, create_tenant,
};
use lorebay_http::{
    CALLER_ACCOUNT_DELETED, CALLER_ACCOUNT_STOPPED, NOT_FOUND_GENERIC, SERVER_INTERNAL,
};
use sea_orm::{DbErr, Set};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::AuthState;
use crate::OrgRole;
use crate::domain::access::AccessError;
use crate::domain::account_change::read_personal_slug;
use crate::domain::account_deletion::refuse_inactive_account;
use crate::domain::primary_key;
use crate::domain::sign_up::unconfirmed;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::account_person;
use crate::repository::account::AccountRepository;
use crate::repository::account_person::AccountPersonRepository;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewOrg {
    pub details: TenantDetails,
    /// The account that will become the org's admin.
    pub creator: Uuid,
    /// The calling channel, retained on the creation events.
    pub channel: ActorChannel,
    /// A first space, which the creator owns.
    #[builder(default = None)]
    pub first_space: Option<NewSpace>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CreatedOrg {
    pub tenant: Tenant,
    pub person: Person,
    pub space: Option<Space>,
}

#[derive(Debug, Error)]
pub enum CreateOrgError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", CallerError::AccountStopped)]
    AccountStopped,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Account not found")]
    NotFound,
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error(transparent)]
    Space(#[from] SpaceError),
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

impl CreateOrgError {
    /// Returns the problem code a Host can use for this failure.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::AccountDeleted => CALLER_ACCOUNT_DELETED.code,
            Self::AccountStopped => CALLER_ACCOUNT_STOPPED.code,
            Self::Caller(error) => error.code(),
            Self::Internal(_) => SERVER_INTERNAL.code,
            Self::NotFound => NOT_FOUND_GENERIC.code,
            Self::Person(error) => error.code(),
            Self::Space(error) => error.code(),
            Self::Tenant(error) => error.code(),
        }
    }

    /// Returns Core's suggested slug when the requested tenant or space slug is taken, or the
    /// first space needs one.
    pub fn suggestion(&self) -> Option<&str> {
        match self {
            Self::Tenant(TenantError::SlugTaken { suggestion })
            | Self::Space(
                SpaceError::SlugTaken { suggestion, .. }
                | SpaceError::Input(SpaceInputError::SlugRequired { suggestion }),
            ) => Some(suggestion),
            _ => None,
        }
    }
}

impl From<AccessError> for CreateOrgError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::AccountStopped => Self::AccountStopped,
            AccessError::Database(error) => error.into(),
            AccessError::Internal(error) => Self::Internal(error),
            error => Self::Internal(error.into()),
        }
    }
}

impl From<DbErr> for CreateOrgError {
    fn from(error: DbErr) -> Self {
        Self::Internal(error.into())
    }
}

/// Creates an org with its creator as admin and, when requested, a first space, in one entry.
/// The first space asks the configured Entitlements. The default uses the server's space creation settings.
pub async fn create_org(state: &AuthState, org: NewOrg) -> Result<CreatedOrg, CreateOrgError> {
    let transaction = state.database.begin_write().await?;
    let result = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            create_org_in_write(write, org).await
        })
        .await
        .map(PreparedWrite::from);
    finish_write(&state.library, transaction, result, "org creation").await
}

/// The host must call this first in its write entry and roll back the transaction on error.
/// The result and the host's rows become durable only through `LibraryState::finish_write`.
pub async fn create_org_in_write(
    write: &mut Write<'_>,
    org: NewOrg,
) -> Result<CreatedOrg, CreateOrgError> {
    let tenant_id = primary_key();
    let person_id = primary_key();
    let caller = Caller {
        token: None,
        sign_in_device: None,
        account_id: Some(org.creator.to_string()),
        org_role: Some(OrgRole::Admin),
        person_id: person_id.to_string(),
        person_sign_in_id: None,
        agent: None,
        agent_sign_in_id: None,
        vendor_code: None,
        agent_session_key: None,
        tenant_id: tenant_id.to_string(),
        tenant_kind: TenantKind::Org,
        channel: Some(org.channel),
    };
    create_org_in(write, org, &caller, tenant_id, person_id).await
}

async fn create_org_in(
    write: &mut Write<'_>,
    org: NewOrg,
    caller: &Caller,
    tenant_id: Uuid,
    person_id: Uuid,
) -> Result<CreatedOrg, CreateOrgError> {
    write
        .ask_caller_policy(caller, WriteOperation::CreateTenant)
        .await??;
    let account = AccountRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_for_no_key_update(org.creator)
        .await?;
    refuse_inactive_account(write.transaction(), org.creator).await?;
    let account = account.ok_or(CreateOrgError::NotFound)?;
    if unconfirmed(&account) {
        return Err(CreateOrgError::NotFound);
    }
    let username = read_personal_slug(write.transaction(), account.namespace_tenant_id).await?;

    let tenant = create_tenant(
        write,
        Some(caller),
        NewTenant {
            id: caller.tenant_id.clone(),
            details: org.details,
            kind: TenantKind::Org,
            creator_account_id: Some(org.creator),
            creator_person_id: Some(caller.person_id.clone()),
        },
    )
    .await?;
    let person = add_person(
        write,
        &caller.tenant_id,
        caller.tenant_kind,
        &caller.person_id,
        PersonDetails::new(username, account.name)?,
    )
    .await?;
    AccountPersonRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(account_person::ActiveModel {
            account_id: Set(org.creator),
            tenant_id: Set(tenant_id),
            person_id: Set(person_id),
            role: Set(Some(OrgRole::Admin.as_str().into())),
        })
        .await?;
    AccountRepository::builder()
        .connection(write.transaction())
        .build()
        .clear_adding_tenant(org.creator)
        .await?;
    let space = match org.first_space {
        Some(space) => Some(create_space(write, caller, space).await?.0),
        None => None,
    };
    Ok(CreatedOrg {
        tenant,
        person,
        space,
    })
}
