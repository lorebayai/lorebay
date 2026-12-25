use std::collections::HashSet;

use lorebay_core::{
    SetupLinkSpace, SetupLinkSpaceOffer, SpaceMemberError, SpaceRole, are_tenant_spaces,
    held_setup_link_spaces,
};
use sea_orm::DatabaseTransaction;
use sea_orm::entity::prelude::Json;
use uuid::Uuid;

use super::SetupLinkError;
use crate::AuthState;
use crate::entity::setup_link;
use crate::repository::setup_link::SetupLinkRepository;

/// The spaces on a link that the person is in, in the link's order, as its acceptance answers.
/// Reads only this tenant's link; a Host authorizes disclosure.
pub async fn accepted_spaces_in(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    link: Uuid,
    person: Uuid,
) -> Result<Vec<SetupLinkSpace>, SetupLinkError> {
    let link = SetupLinkRepository {
        connection: transaction,
    }
    .by_id(link)
    .await?
    .filter(|link| link.tenant_id == tenant)
    .ok_or(SetupLinkError::NotFound)?;
    held_setup_link_spaces(transaction, tenant, &offers(&link)?, person)
        .await
        .map_err(|error| anyhow::Error::from(error).into())
}

/// The offers of Open spaces a person may choose. None names a giver, so Core gives each the
/// space's joining role and never the one here.
pub(super) fn open_offers(spaces: impl IntoIterator<Item = Uuid>) -> Vec<SetupLinkSpaceOffer> {
    spaces
        .into_iter()
        .map(|space| {
            SetupLinkSpaceOffer::builder()
                .space_id(space)
                .role(SpaceRole::Viewer)
                .build()
        })
        .collect()
}

pub(super) fn offers(link: &setup_link::Model) -> Result<Vec<SetupLinkSpaceOffer>, SetupLinkError> {
    serde_json::from_value(link.spaces.clone()).map_err(|error| anyhow::Error::from(error).into())
}

pub(super) fn stored_offers(offers: &[SetupLinkSpaceOffer]) -> Result<Json, SetupLinkError> {
    serde_json::to_value(offers).map_err(|error| anyhow::Error::from(error).into())
}

pub(super) async fn check_offers(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    offers: Option<&[SetupLinkSpaceOffer]>,
) -> Result<(), SetupLinkError> {
    let Some(offers) = offers else {
        return Ok(());
    };
    let limit = state.settings.setup_link_space_limit;
    if offers.len() > limit {
        return Err(SetupLinkError::TooManySpaces { limit });
    }
    let named: HashSet<_> = offers.iter().map(|offer| offer.space_id).collect();
    if named.len() != offers.len() || !are_tenant_spaces(transaction, tenant, offers).await? {
        return Err(SetupLinkError::InvalidSpaces);
    }
    Ok(())
}

pub(super) fn space_error(error: SpaceMemberError) -> SetupLinkError {
    match error {
        SpaceMemberError::Caller(error) => error.into(),
        error => SetupLinkError::Internal(error.into()),
    }
}
