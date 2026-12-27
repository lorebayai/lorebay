use lorebay_core::{
    Caller, CallerError, Namespace, OrgRole, Person, PersonError, TenantError, require_live_tenant,
};
use lorebay_http::{
    CALLER_ACCOUNT_DELETED, CALLER_ACCOUNT_STOPPED, NOT_FOUND_GENERIC, SERVER_INTERNAL,
    VALIDATION_FAILED,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use sea_orm::{ConnectionTrait, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::AuthState;
use crate::domain::access::AccessError;
use crate::domain::stored::{require_stored_id, stored_id};
use crate::messages;
use crate::problem::personal_namespace_role_message;
use crate::repository::account_person::{AccountPersonRepository, OrgMemberRow};
use crate::sign_up_policy::address::{address_key, normalized_address};

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum OrgPersonError {
    #[error("{}", self.message().english())]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    InvalidChange {
        field: &'static str,
        detail: Message,
    },
    #[error("{}", self.message().english())]
    NotFound,
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error("{}", self.message().english())]
    PersonalNamespaceRole,
    #[error("{}", self.message().english())]
    RoleNotAllowed { tenant_name: String },
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ChangedOrgPerson {
    pub person: Person,
    pub role: Option<OrgRole>,
}

/// An accepted checked change, with the facts its locks held before it.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CheckedOrgPerson {
    pub changed: ChangedOrgPerson,
    pub before: HeldOrgPerson,
}

/// A person and their org role, read under the change's locks.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HeldOrgPerson {
    pub person: Person,
    pub role: OrgRole,
}

/// What a host's check rules on; it refuses with `CallerError::Refused` and may lock host rows, but never an account, tenant or link row.
/// Entitlements reads the same transaction next, so write what it reads, such as the person's host role, only after the entry returns.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgPersonCheck<'a> {
    pub caller: &'a Caller,
    pub namespace: &'a Namespace,
    pub held: &'a HeldOrgPerson,
    /// The requested role, or the held one where the request names none.
    pub proposed_role: OrgRole,
}

/// The person a checked change targets, in the caller's namespace.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgPersonTarget<'a> {
    pub namespace: &'a Namespace,
    pub person_id: Uuid,
}

/// Active membership facts for a host; only verified addresses are returned.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgMember {
    pub person_id: String,
    pub role: Option<OrgRole>,
    pub verified_address: Option<String>,
    /// True from account deletion's start, before its person is removed.
    pub deleting: bool,
}

/// Removed or unknown people have no role and are inactive; Personal members have no role.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgRoleState {
    pub role: Option<OrgRole>,
    pub active: bool,
}

impl OrgPersonError {
    /// The refusal's words; empty for failures answered as server errors.
    pub fn message(&self) -> Message {
        match self {
            Self::AccountDeleted => CallerError::AccountDeleted.message(),
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::InvalidChange { detail, .. } => detail.clone(),
            Self::NotFound => message!(messages, "auth-not-found-generic-person"),
            Self::Person(error) => error.message(),
            Self::PersonalNamespaceRole => personal_namespace_role_message(),
            Self::RoleNotAllowed { tenant_name } => message!(
                messages,
                "auth-access-role-not-allowed-change",
                tenant_name = MessageValue::Text(tenant_name.clone())
            ),
        }
    }

    pub const fn code(&self) -> &'static str {
        match self {
            Self::AccountDeleted => CALLER_ACCOUNT_DELETED.code,
            Self::AccountStopped => CALLER_ACCOUNT_STOPPED.code,
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => SERVER_INTERNAL.code,
            Self::InvalidChange { .. } | Self::PersonalNamespaceRole => VALIDATION_FAILED.code,
            Self::NotFound => NOT_FOUND_GENERIC.code,
            Self::Person(error) => error.code(),
            Self::RoleNotAllowed { .. } => "access.role_not_allowed",
        }
    }
}

impl From<TenantError> for OrgPersonError {
    fn from(error: TenantError) -> Self {
        match error {
            TenantError::Caller(error) => Self::Caller(error),
            TenantError::Database(error) => Self::Database(error),
            TenantError::Internal(error) => Self::Internal(error),
            TenantError::NotFound => Self::NotFound,
            other => Self::Internal(other.into()),
        }
    }
}

impl From<AccessError> for OrgPersonError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::AccountStopped => Self::AccountStopped,
            AccessError::Database(error) => Self::Database(error),
            AccessError::Tenant(error) => error.into(),
            other => Self::Internal(other.into()),
        }
    }
}

/// Reads active members in this live tenant, ordered by person ID; hosts control address disclosure.
pub async fn org_members_in<C: ConnectionTrait>(
    connection: &C,
    tenant: &str,
) -> Result<Vec<OrgMember>, TenantError> {
    require_live_tenant(connection, tenant).await?;
    AccountPersonRepository { connection }
        .active_members(require_stored_id(tenant)?)
        .await?
        .into_iter()
        .map(org_member)
        .collect()
}

/// Finds an active member of a live tenant by verified address, ignoring case.
/// Invalid addresses return none. The Host authorizes address disclosure.
pub async fn org_member_by_address_in<C: ConnectionTrait>(
    connection: &C,
    state: &AuthState,
    tenant: &str,
    address: &str,
) -> Result<Option<OrgMember>, TenantError> {
    let Some(address) = normalized_address(address) else {
        return Ok(None);
    };
    require_live_tenant(connection, tenant).await?;
    let key = address_key(&state.identity.hash_key, &address);
    AccountPersonRepository { connection }
        .active_member_by_address(require_stored_id(tenant)?, &key)
        .await?
        .map(org_member)
        .transpose()
}

/// Reads a person's role and active state in this live tenant without taking locks.
pub async fn org_role_in<C: ConnectionTrait>(
    connection: &C,
    tenant: &str,
    person: &str,
) -> Result<OrgRoleState, TenantError> {
    require_live_tenant(connection, tenant).await?;
    if let Some(person) = stored_id(person)
        && let Some(row) = (AccountPersonRepository { connection })
            .active_roles(require_stored_id(tenant)?, Some(person), None)
            .await?
            .into_iter()
            .next()
    {
        return Ok(OrgRoleState {
            role: parse_role(row.role)?,
            active: true,
        });
    }
    Ok(OrgRoleState {
        role: None,
        active: false,
    })
}

fn parse_role(value: Option<String>) -> Result<Option<OrgRole>, DbErr> {
    value
        .map(|value| {
            OrgRole::parse(&value).ok_or_else(|| DbErr::Type("Invalid stored org role".to_owned()))
        })
        .transpose()
}

fn org_member(row: OrgMemberRow) -> Result<OrgMember, TenantError> {
    Ok(OrgMember {
        person_id: row.person_id.to_string(),
        role: parse_role(row.role)?,
        verified_address: row.email_verified_at.and(row.email),
        deleting: row.deleting,
    })
}
