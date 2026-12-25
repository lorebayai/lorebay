use anyhow::Context;
use lorebay_core::{TenantError, TenantKind, TenantSlug, slug_from_name, tenant_slug_availability};
use sea_orm::DatabaseTransaction;

/// Suggests a free username from the identity's username or name, with a fixed fallback.
pub(crate) async fn suggest_username(
    transaction: &DatabaseTransaction,
    username: Option<&str>,
    name: Option<&str>,
) -> Result<TenantSlug, TenantError> {
    let base = [username, name]
        .into_iter()
        .flatten()
        .find_map(slug_from_name)
        .unwrap_or_else(|| FALLBACK_BASE.to_owned());
    let slug = TenantSlug::try_from(base.clone())
        .or_else(|_| TenantSlug::try_from(format!("{base}-2")))?;
    let availability = tenant_slug_availability(transaction, &slug, TenantKind::Personal).await?;
    if availability.available {
        return Ok(slug);
    }
    let suggestion = availability
        .suggestion
        .context("missing tenant slug suggestion")?;
    TenantSlug::try_from(suggestion).map_err(TenantError::from)
}

const FALLBACK_BASE: &str = "person";
