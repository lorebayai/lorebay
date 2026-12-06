use lorebay_core::{TenantError, person_by_id, person_matches_identity};
use lorebay_types::now_millis;
use sea_orm::{DatabaseConnection, DbErr, TransactionTrait};
use thiserror::Error;
use typed_builder::TypedBuilder;

use super::token::{Claims, TokenKind};
use crate::OrgTenant;
use crate::domain::stored::wire_time;
use crate::repository::agent_sign_in::AgentSignInRepository;

#[derive(Debug, Error)]
pub(crate) enum AccessError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("Unauthorized")]
    Unauthorized,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentCaller {
    pub tenant_id: String,
    pub account_id: String,
    pub agent_sign_in_id: String,
    pub name: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonCaller {
    pub tenant_id: String,
    pub account_id: String,
    pub person_sign_in_id: String,
}

pub(crate) async fn verify_agent(
    database: &DatabaseConnection,
    claims: Claims,
    org_tenant: &OrgTenant,
) -> Result<AgentCaller, AccessError> {
    // TODO(#351): read the tenant from the verified sign-in.
    let tenant_id = org_tenant.get().ok_or(AccessError::Unauthorized)?;
    let now = now_millis().map_err(anyhow::Error::from)?;
    if claims.kind != TokenKind::AgentSignIn || claims.exp <= (now / 1000) as u64 {
        return Err(AccessError::Unauthorized);
    }
    let transaction = database.begin().await?;
    let sign_in = AgentSignInRepository::builder()
        .connection(&transaction)
        .build()
        .by_random_id(&claims.sid)
        .await?
        .filter(|sign_in| wire_time(sign_in.refresh_expires_at) > now)
        .ok_or(AccessError::Unauthorized)?;
    let account_id = sign_in.account_id.to_string();
    if !person_matches_identity(&transaction, &account_id, Some(&claims.sub)).await? {
        return Err(AccessError::Unauthorized);
    }
    person_by_id(&transaction, tenant_id, &sign_in.account_id.to_string())
        .await?
        .filter(|account| account.removed_at.is_none() && account.username == claims.sub)
        .ok_or(AccessError::Unauthorized)?;
    transaction.commit().await?;
    Ok(AgentCaller::builder()
        .tenant_id(tenant_id)
        .account_id(sign_in.account_id.to_string())
        .agent_sign_in_id(sign_in.id.to_string())
        .name(sign_in.name)
        .build())
}
