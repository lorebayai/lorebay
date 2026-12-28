use std::collections::HashSet;

use sea_orm::DatabaseTransaction;

use crate::repository::SpaceSlugRepository;

use super::spaces::{SpaceError, SpaceInputError};
use super::tenant_input::{TENANT_SLUG_MAX_BYTES, TenantInputError, TenantSlug};

pub(super) fn checked_slug(slug: String) -> Result<String, SpaceInputError> {
    if slug == SETTINGS_SLUG {
        return Err(SpaceInputError::ReservedSlug);
    }
    match TenantSlug::try_from(slug.clone()) {
        Ok(_) | Err(TenantInputError::ReservedSlug) => Ok(slug),
        _ => Err(SpaceInputError::InvalidSlug),
    }
}

pub(super) async fn claim_space_slug(
    (transaction, batch): (&DatabaseTransaction, u64),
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
            suggestion: suggest_slug((transaction, batch), tenant, slug).await?,
        });
    }
    Ok(())
}

/// Claims `slug`; with none, `space` or the next free one, such as `space-2`.
pub(super) async fn claim_new_space_slug(
    (transaction, batch): (&DatabaseTransaction, u64),
    tenant: &str,
    space_id: &str,
    slug: Option<String>,
    now: i64,
) -> Result<String, SpaceError> {
    if let Some(slug) = slug {
        claim_space_slug((transaction, batch), tenant, space_id, &slug, now).await?;
        return Ok(slug);
    }
    let repository = SpaceSlugRepository::builder()
        .connection(transaction)
        .build();
    let mut candidate = FALLBACK_SLUG.to_owned();
    // A rename can take the free one first, so look again until the claim holds.
    while repository.claim(tenant, &candidate, space_id, now).await? == 0 {
        candidate = suggest_slug((transaction, batch), tenant, FALLBACK_SLUG).await?;
    }
    Ok(candidate)
}

/// `space` where it is free, or the next free one, such as `space-2`, for a person to choose.
pub(super) async fn free_space_slug(
    (transaction, batch): (&DatabaseTransaction, u64),
    tenant: &str,
) -> Result<String, SpaceError> {
    let taken = SpaceSlugRepository::builder()
        .connection(transaction)
        .build()
        .by_slug(tenant, FALLBACK_SLUG)
        .await?
        .is_some();
    if taken {
        suggest_slug((transaction, batch), tenant, FALLBACK_SLUG).await
    } else {
        Ok(FALLBACK_SLUG.to_owned())
    }
}

pub(super) async fn rename_space_slug(
    (transaction, batch): (&DatabaseTransaction, u64),
    tenant: &str,
    space_id: &str,
    slug: &str,
    now: i64,
) -> Result<(), SpaceError> {
    claim_space_slug((transaction, batch), tenant, space_id, slug, now).await?;
    SpaceSlugRepository::builder()
        .connection(transaction)
        .build()
        .retire(space_id, slug, now)
        .await?;
    Ok(())
}

pub(super) const SETTINGS_SLUG: &str = "settings";
const FALLBACK_SLUG: &str = "space";

async fn suggest_slug(
    (transaction, batch): (&DatabaseTransaction, u64),
    tenant: &str,
    slug: &str,
) -> Result<String, SpaceError> {
    let repository = SpaceSlugRepository::builder()
        .connection(transaction)
        .build();
    let mut start = 2_u64;
    loop {
        let end = start
            .checked_add(batch)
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
