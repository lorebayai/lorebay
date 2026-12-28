use anyhow::Context;
use lorebay_core::{
    TENANT_SLUG_MAX_BYTES, TenantError, TenantKind, TenantSlug, slug_from_name,
    tenant_slug_availability,
};
use sea_orm::DatabaseTransaction;

/// Suggests a free username from the identity's username or name, with a fixed fallback.
pub(crate) async fn suggest_username(
    transaction: &DatabaseTransaction,
    username: Option<&str>,
    name: Option<&str>,
    batch: u64,
) -> Result<TenantSlug, TenantError> {
    let base = [username, name]
        .into_iter()
        .flatten()
        .find_map(slug_from_name)
        .unwrap_or_else(|| FALLBACK_BASE.to_owned());
    let slug = match TenantSlug::try_from(base.clone()) {
        Ok(slug) => slug,
        Err(_) => {
            let limit = TENANT_SLUG_MAX_BYTES.saturating_sub(2);
            let end = base.floor_char_boundary(base.len().min(limit));
            let stem = base[..end].trim_end_matches('-');
            let stem = if stem.is_empty() { FALLBACK_BASE } else { stem };
            TenantSlug::try_from(format!("{stem}-2"))?
        }
    };
    let availability =
        tenant_slug_availability(transaction, &slug, TenantKind::Personal, batch).await?;
    if availability.available {
        return Ok(slug);
    }
    let suggestion = availability
        .suggestion
        .context("missing tenant slug suggestion")?;
    TenantSlug::try_from(suggestion).map_err(TenantError::from)
}

pub(crate) fn is_fallback_username(name: &str) -> bool {
    name == FALLBACK_BASE
        || name
            .strip_prefix(FALLBACK_BASE)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|digits| {
                !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
            })
}

const FALLBACK_BASE: &str = "person";
