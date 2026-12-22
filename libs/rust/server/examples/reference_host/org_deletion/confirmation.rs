use std::slice::from_ref;

use lorebay_auth::TenantDeletionError;
use lorebay_core::{Tenant, TenantError, tenants_by_id};
use sea_orm::DatabaseTransaction;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("Enter the current org slug.")]
pub(super) struct SlugMismatch;

pub(super) async fn confirmed_org(
    tx: &DatabaseTransaction,
    tenant_id: &String,
    confirm_slug: &str,
) -> Result<Tenant, TenantDeletionError> {
    let current = tenants_by_id(tx, from_ref(tenant_id))
        .await?
        .remove(tenant_id)
        .ok_or(TenantError::NotFound)?;
    if current.slug != confirm_slug {
        return Err(anyhow::Error::from(SlugMismatch).into());
    }
    Ok(current)
}
