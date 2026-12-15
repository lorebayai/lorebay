use lorebay_core::{OrgRole, TenantError, require_live_tenant};
use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;

use crate::domain::stored::{require_stored_id, stored_id};
use crate::repository::account_person::AccountPersonRepository;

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

/// Lists only this live tenant's active admins, ordered by person ID.
pub async fn active_org_admins_in<C: ConnectionTrait>(
    connection: &C,
    tenant: &str,
) -> Result<Vec<String>, TenantError> {
    require_live_tenant(connection, tenant).await?;
    Ok(AccountPersonRepository { connection }
        .active_roles(
            require_stored_id(tenant)?,
            None,
            Some(OrgRole::Admin.as_str()),
        )
        .await?
        .into_iter()
        .map(|row| row.person_id.to_string())
        .collect())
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
        .map(|row| {
            Ok(OrgMember {
                person_id: row.person_id.to_string(),
                role: parse_role(row.role)?,
                verified_address: row.email_verified_at.and(row.email),
                deleting: row.deleting,
            })
        })
        .collect()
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
