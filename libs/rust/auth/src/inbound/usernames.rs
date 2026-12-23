use anyhow::Context;
use lorebay_core::{
    TENANT_SLUG_MAX_BYTES, TenantError, TenantKind, TenantSlug, tenant_slug_availability,
};
use sea_orm::DatabaseTransaction;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Suggests a free username from the identity's username or name, with a fixed fallback.
pub(crate) async fn suggest_username(
    transaction: &DatabaseTransaction,
    username: Option<&str>,
    name: Option<&str>,
) -> Result<TenantSlug, TenantError> {
    let base = [username, name]
        .into_iter()
        .flatten()
        .map(slugify)
        .find(|slug| !slug.is_empty())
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

fn slugify(value: &str) -> String {
    let mut slug = String::new();
    let unaccented = value
        .nfkd()
        .filter(|&character| !is_combining_mark(character));
    for character in unaccented.flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() {
            slug.push(character);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() == TENANT_SLUG_MAX_BYTES {
            break;
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}
