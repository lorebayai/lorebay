use lorebay_core::{TenantError, resolve_tenant_slug};
use lorebay_types::Bases;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;

use super::mcp_resource;

#[derive(Debug, Error)]
pub(crate) enum ResourceError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid target resource")]
    InvalidTarget,
    /// A well-formed MCP address whose slug names no organization or person.
    #[error("Invalid target resource")]
    UnknownTenant,
}

impl From<TenantError> for ResourceError {
    fn from(error: TenantError) -> Self {
        match error {
            TenantError::Database(error) => Self::Database(error),
            TenantError::Internal(error) => Self::Internal(error),
            TenantError::NotFound => Self::UnknownTenant,
            error => Self::Internal(error.into()),
        }
    }
}

pub(crate) async fn resolve_resource(
    transaction: &DatabaseTransaction,
    bases: &Bases,
    resource: &str,
) -> Result<String, ResourceError> {
    let Some(slug) = resource
        .strip_prefix(&mcp_resource(bases))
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
