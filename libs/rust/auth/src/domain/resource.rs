use lorebay_core::{TenantError, tenants_by_slug};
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

/// The namespace slug an MCP address names, whether or not one holds it.
pub(crate) fn resource_slug<'a>(
    bases: &Bases,
    resource: &'a str,
) -> Result<&'a str, ResourceError> {
    let Some(slug) = resource
        .strip_prefix(&mcp_resource(bases))
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return Err(ResourceError::InvalidTarget);
    };
    if slug.is_empty() || slug.contains(['/', '?', '#']) {
        return Err(ResourceError::InvalidTarget);
    }
    Ok(slug)
}

pub(crate) async fn resolve_resource(
    transaction: &DatabaseTransaction,
    bases: &Bases,
    resource: &str,
) -> Result<String, ResourceError> {
    let slug = resource_slug(bases, resource)?;
    // An ID here, unlike at consent and MCP, would tell an anonymous caller which IDs exist.
    let tenant = tenants_by_slug(transaction, &[slug.to_owned()])
        .await?
        .remove(slug)
        .ok_or(TenantError::NotFound)?;
    Ok(tenant.id)
}
