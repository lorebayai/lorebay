use lorebay_core::{TenantError, require_live_tenant, resolve_tenant_slug};
use lorebay_types::Bases;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;

use super::mcp_resource;
use crate::OrgTenant;

#[derive(Debug, Error)]
pub(crate) enum ResourceError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid target resource")]
    InvalidTarget,
}

impl From<TenantError> for ResourceError {
    fn from(error: TenantError) -> Self {
        match error {
            TenantError::Database(error) => Self::Database(error),
            TenantError::Internal(error) => Self::Internal(error),
            TenantError::NotFound => Self::InvalidTarget,
            error => Self::Internal(error.into()),
        }
    }
}

pub(crate) async fn resolve_resource(
    transaction: &DatabaseTransaction,
    bases: &Bases,
    org_tenant: &OrgTenant,
    resource: &str,
) -> Result<String, ResourceError> {
    let mcp = mcp_resource(bases);
    if resource == mcp {
        // TODO(#351): drop the bare MCP address scaffold once clients send a namespace address.
        let tenant_id = org_tenant.get().ok_or(ResourceError::InvalidTarget)?;
        require_live_tenant(transaction, tenant_id).await?;
        return Ok(tenant_id.to_owned());
    }
    let Some(slug) = resource
        .strip_prefix(&mcp)
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return Err(ResourceError::InvalidTarget);
    };
    if slug.is_empty() || slug.contains(['/', '?', '#']) {
        return Err(ResourceError::InvalidTarget);
    }
    let tenant = resolve_tenant_slug(transaction, slug).await?;
    Ok(tenant.id)
}
