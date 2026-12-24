use std::collections::HashSet;

use sea_orm::DatabaseTransaction;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::repository::SpaceSlugRepository;

use super::spaces::{SpaceError, SpaceInputError};
use super::tenant_input::{TENANT_SLUG_MAX_BYTES, TenantInputError, TenantSlug};

pub(super) fn checked_slug(slug: String) -> Result<String, SpaceInputError> {
    match TenantSlug::try_from(slug.clone()) {
        Ok(_) | Err(TenantInputError::ReservedSlug) if slug != SETTINGS_SLUG => Ok(slug),
        _ => Err(SpaceInputError::InvalidSlug),
    }
}

pub(super) fn slug_from_name(name: &str) -> Result<String, SpaceInputError> {
    let lowered = name.trim().to_lowercase();
    let mut slug = String::new();
    for character in lowered
        .nfkd()
        .filter(|character| !is_combining_mark(*character))
    {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(TENANT_SLUG_MAX_BYTES);
    let slug = slug.trim_end_matches('-').to_owned();
    if slug.is_empty() {
        return Err(SpaceInputError::SlugRequired);
    }
    checked_slug(slug)
}

pub(super) async fn claim_space_slug(
    transaction: &DatabaseTransaction,
    tenant: &str,
    space_id: &str,
    slug: &str,
    now: i64,
) -> Result<(), SpaceError> {
    if SpaceSlugRepository::builder()
        .connection(transaction)
        .build()
        .claim(tenant, slug, space_id, now)
        .await?
        == 0
    {
        return Err(SpaceError::SlugTaken {
            slug: slug.to_owned(),
            suggestion: suggest_slug(transaction, tenant, slug).await?,
        });
    }
    Ok(())
}

/// Claims `slug`; with none, `space` or the next free one, such as `space-2`.
pub(super) async fn claim_new_space_slug(
    transaction: &DatabaseTransaction,
    tenant: &str,
    space_id: &str,
    slug: Option<String>,
    now: i64,
) -> Result<String, SpaceError> {
    if let Some(slug) = slug {
        claim_space_slug(transaction, tenant, space_id, &slug, now).await?;
        return Ok(slug);
    }
    let repository = SpaceSlugRepository::builder()
        .connection(transaction)
        .build();
    let mut candidate = FALLBACK_SLUG.to_owned();
    // A rename can take the free one first, so look again until the claim holds.
    while repository.claim(tenant, &candidate, space_id, now).await? == 0 {
        candidate = suggest_slug(transaction, tenant, FALLBACK_SLUG).await?;
    }
    Ok(candidate)
}

pub(super) async fn rename_space_slug(
    transaction: &DatabaseTransaction,
    tenant: &str,
    space_id: &str,
    slug: &str,
    now: i64,
) -> Result<(), SpaceError> {
    claim_space_slug(transaction, tenant, space_id, slug, now).await?;
    SpaceSlugRepository::builder()
        .connection(transaction)
        .build()
        .retire(space_id, slug, now)
        .await?;
    Ok(())
}

pub(super) const SETTINGS_SLUG: &str = "settings";
const FALLBACK_SLUG: &str = "space";
const SUGGESTION_BATCH: u64 = 32;

async fn suggest_slug(
    transaction: &DatabaseTransaction,
    tenant: &str,
    slug: &str,
) -> Result<String, SpaceError> {
    let repository = SpaceSlugRepository::builder()
        .connection(transaction)
        .build();
    let mut start = 2_u64;
    loop {
        let end = start
            .checked_add(SUGGESTION_BATCH)
            .ok_or_else(|| anyhow::anyhow!("Space slug suggestions exhausted"))?;
        let candidates: Vec<_> = (start..end)
            .map(|number| {
                let suffix = format!("-{number}");
                let stem = &slug[..slug.len().min(TENANT_SLUG_MAX_BYTES - suffix.len())];
                format!("{}{suffix}", stem.trim_end_matches('-'))
            })
            .collect();
        let taken: HashSet<_> = repository
            .by_slugs(tenant, &candidates)
            .await?
            .into_iter()
            .map(|row| row.slug)
            .collect();
        if let Some(candidate) = candidates
            .into_iter()
            .find(|candidate| !taken.contains(candidate) && candidate != SETTINGS_SLUG)
        {
            return Ok(candidate);
        }
        start = end;
    }
}
