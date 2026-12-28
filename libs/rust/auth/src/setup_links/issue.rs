use aws_lc_rs::rand::fill;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use lorebay_core::{
    SetupLinkSpaceOffer, TenantError, TenantKind, Write, WriteOutcome,
    lock_tenant_for_person_change,
};
use lorebay_types::{Bases, Secret};
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use typed_builder::TypedBuilder;
use url::form_urlencoded::Serializer;
use uuid::Uuid;

use super::spaces::{check_offers, offers, stored_offers};
use super::{NewSetupLink, SetupLinkError, SetupLinkGiven};
use crate::domain::access::{AccessError, tenant_kind};
use crate::domain::account_deletion::refuse_deleted_account;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::setup_link::{ActiveModel, Model};
use crate::repository::account::AccountRepository;
use crate::repository::setup_link::{CODE_LABEL, SetupLinkRepository};
use crate::sign_up_policy::address::{address_key, normalized_address};
use crate::{AccountFeature, AuthState};

const SETUP_LINK_CODE_BYTES: usize = 32;

/// A new link that names an account, which always has a code.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountLinkGiven {
    pub id: Uuid,
    pub code: Secret<String>,
    pub expires_at: DateTime<Utc>,
}

/// Gives a setup link, or renews the live one for the same tenant and address in place.
/// Commits a `CreateSetupLink` record through the host's transaction adapter.
pub async fn create_setup_link(
    state: &AuthState,
    link: NewSetupLink,
) -> Result<SetupLinkGiven, SetupLinkError> {
    let transaction = state
        .database
        .begin_write()
        .await
        .map_err(anyhow::Error::from)?;
    let result = create_setup_link_in_transaction(state, &transaction, link)
        .await
        .map(PreparedWrite::from);
    finish_write(&state.library, transaction, result, "setup link issuance").await
}

/// Call directly on a bounded Host transaction; commit the outcome once with finish_write, or roll back.
/// Runs the sole Core entry internally; do not wrap this call in another entry.
pub async fn create_setup_link_in_transaction(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    link: NewSetupLink,
) -> Result<WriteOutcome<SetupLinkGiven>, SetupLinkError> {
    let (link, email_key) = checked_link(state, link)?;
    state
        .library
        .run_write_in_transaction(transaction, async |write| {
            lock_offering_org(state, write.transaction(), link.tenant_id).await?;
            let tenant = link.tenant_id.to_string();
            let given = give_link_in(state, write.transaction(), link, email_key).await?;
            write.record_setup_link(&tenant, given.id)?;
            Ok(given)
        })
        .await
}

/// Gives a setup link from the effect of a server's request kind, committing or rolling back with the decision.
/// Fails unless a kind that `changes_people` is being approved in the link's tenant.
pub async fn give_setup_link(
    state: &AuthState,
    write: &mut Write<'_>,
    link: NewSetupLink,
) -> Result<SetupLinkGiven, SetupLinkError> {
    let (link, email_key) = checked_link(state, link)?;
    let tenant = link.tenant_id.to_string();
    write.check_gives_setup_link(&tenant)?;
    lock_offering_org(state, write.transaction(), link.tenant_id).await?;
    let given = give_link_in(state, write.transaction(), link, email_key).await?;
    write.record_given_setup_link(&tenant, given.id)?;
    Ok(given)
}

/// Builds the web address for accepting the link by its code.
pub fn setup_link_address(bases: &Bases, code: &Secret<String>) -> String {
    let mut query = Serializer::new(String::new());
    query.append_pair("code", code.expose());
    let web = bases.web.as_str().trim_end_matches('/');
    format!("{web}/sign-in/setup?{}", query.finish())
}

/// Checks a link's lifetime and address, and keys the address.
fn checked_link(
    state: &AuthState,
    mut link: NewSetupLink,
) -> Result<(NewSetupLink, Option<String>), SetupLinkError> {
    let links = &state.settings.links;
    let lifetime = link.lifetime.unwrap_or(links.setup_link);
    if lifetime.is_zero() || lifetime > links.longest_setup {
        return Err(SetupLinkError::InvalidLifetime {
            max: links.longest_setup,
        });
    }
    link.email = link
        .email
        .as_deref()
        .map(|email| normalized_address(email).ok_or(SetupLinkError::InvalidEmail))
        .transpose()?;
    let email_key = link
        .email
        .as_deref()
        .map(|email| address_key(&state.identity.hash_key, email));
    Ok((link, email_key))
}

/// Ends the account's live link and gives one that names it. The caller holds the account's row lock.
pub(crate) async fn give_account_link(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    link: NewSetupLink,
    account_id: Uuid,
) -> Result<AccountLinkGiven, SetupLinkError> {
    lock_offering_org(state, transaction, link.tenant_id).await?;
    let now = DateTime::<Utc>::from(state.clock.now());
    let links = SetupLinkRepository::builder()
        .connection(transaction)
        .build();
    links
        .end_for_account(account_id, now.fixed_offset())
        .await
        .map_err(anyhow::Error::from)?;
    let (code, code_hash) = new_code(state)?;
    let expires_at = now + link.lifetime.unwrap_or(state.settings.links.setup_link);
    let mut new = new_link(link, None, code_hash, now, expires_at)?;
    new.account_id = Set(Some(account_id));
    let row = links.insert(new).await.map_err(anyhow::Error::from)?;
    Ok(AccountLinkGiven::builder()
        .id(row.id)
        .code(code)
        .expires_at(row.expires_at.to_utc())
        .build())
}

/// A new link's code and the hash that stores it.
fn new_code(state: &AuthState) -> anyhow::Result<(Secret<String>, String)> {
    let mut bytes = [0; SETUP_LINK_CODE_BYTES];
    fill(&mut bytes).map_err(|_| anyhow::anyhow!("generate setup-link code"))?;
    let code = URL_SAFE_NO_PAD.encode(bytes);
    let code_hash = state.identity.hash_key.keyed_hash(CODE_LABEL, &code);
    Ok((Secret::from(code), code_hash))
}

async fn give_link_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    mut link: NewSetupLink,
    email_key: Option<String>,
) -> Result<SetupLinkGiven, SetupLinkError> {
    check_offers(state, transaction, link.tenant_id, link.spaces.as_deref()).await?;
    let links = SetupLinkRepository::builder()
        .connection(transaction)
        .build();
    let existing = match email_key.as_deref() {
        Some(key) => links
            .lock_by_tenant_and_email_key(link.tenant_id, key)
            .await
            .map_err(anyhow::Error::from)?,
        None => None,
    };

    let now = DateTime::<Utc>::from(state.clock.now());
    let expires_at = now + link.lifetime.unwrap_or(state.settings.links.setup_link);
    let (row, code, offer_changed) = match existing {
        Some(row)
            if row.used_at.is_none()
                && row.expires_at > now
                && bound_account_is_live(transaction, &row).await? =>
        {
            link.offer_changed |= changes_offer(&row, &link)?;
            let changed = link.offer_changed;
            let renewed = renew_link(row, &link, now, expires_at)?;
            (
                links.update(renewed).await.map_err(anyhow::Error::from)?,
                None,
                changed,
            )
        }
        ended => {
            if let Some(row) = ended {
                retire_link(transaction, row, now).await?;
            }
            let (code, code_hash) = new_code(state)?;
            let new = new_link(link, email_key, code_hash, now, expires_at)?;
            (
                links.insert(new).await.map_err(anyhow::Error::from)?,
                Some(code),
                false,
            )
        }
    };
    Ok(SetupLinkGiven::builder()
        .id(row.id)
        .offer_changed(offer_changed)
        .code(code)
        .revision(row.revision)
        .expires_at(row.expires_at.to_utc())
        .build())
}

fn changes_offer(row: &Model, link: &NewSetupLink) -> Result<bool, SetupLinkError> {
    let untimed = |offer: &SetupLinkSpaceOffer| SetupLinkSpaceOffer {
        given_at: None,
        ..*offer
    };
    let spaces_change = match &link.spaces {
        Some(spaces) => !offers(row)?
            .iter()
            .map(untimed)
            .eq(spaces.iter().map(untimed)),
        None => false,
    };
    Ok(spaces_change || row.role != link.role.as_str())
}

async fn retire_link(
    transaction: &DatabaseTransaction,
    row: Model,
    now: DateTime<Utc>,
) -> Result<(), SetupLinkError> {
    let was_unused = row.used_at.is_none();
    let mut retired = row.into_active_model();
    retired.email = Set(None);
    retired.email_key = Set(None);
    retired.updated_at = Set(now.fixed_offset());
    if was_unused {
        // The use timestamp also records replacement by a newer link.
        retired.used_at = Set(Some(now.fixed_offset()));
    }
    SetupLinkRepository::builder()
        .connection(transaction)
        .build()
        .update(retired)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(())
}

async fn bound_account_is_live(
    transaction: &DatabaseTransaction,
    row: &Model,
) -> anyhow::Result<bool> {
    let Some(account_id) = row.signed_up_account_id else {
        return Ok(true);
    };
    // Check the deletion record before the account row so a finishing purge cannot slip between reads.
    match refuse_deleted_account(transaction, account_id).await {
        Ok(()) => {}
        Err(AccessError::AccountDeleted) => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    // Stopped accounts keep their row and have no deletion record, so their link stays renewable.
    Ok(AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_id(account_id)
        .await?
        .is_some())
}

pub(super) async fn lock_offering_org(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
) -> Result<(), SetupLinkError> {
    let tenant_id = tenant_id.to_string();
    let tenant = lock_tenant_for_person_change(transaction, &tenant_id)
        .await
        .map_err(|error| match error {
            TenantError::NotFound => SetupLinkError::NotFound,
            error => SetupLinkError::Internal(error.into()),
        })?;
    if tenant_kind(transaction, &tenant_id)
        .await
        .map_err(anyhow::Error::from)?
        == TenantKind::Personal
    {
        return Err(SetupLinkError::PersonalNamespace { name: tenant.name });
    }
    if !state
        .identity
        .account_store
        .capabilities()
        .features
        .contains(&AccountFeature::SetupLinks)
    {
        return Err(SetupLinkError::NotOffered { org: tenant.name });
    }
    Ok(())
}

fn renew_link(
    row: Model,
    link: &NewSetupLink,
    now: DateTime<Utc>,
    expires_at: DateTime<Utc>,
) -> Result<ActiveModel, SetupLinkError> {
    let revision = row.revision;
    let mut renewed = row.into_active_model();
    renewed.role = Set(link.role.as_str().into());
    renewed.issued_by = Set(link.issued_by);
    if let Some(spaces) = &link.spaces {
        renewed.spaces = Set(stored_offers(spaces)?);
    }
    renewed.expires_at = Set(expires_at.fixed_offset());
    renewed.updated_at = Set(now.fixed_offset());
    if link.offer_changed {
        renewed.revision = Set(revision
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("setup-link revision overflow"))?);
    }
    Ok(renewed)
}

fn new_link(
    link: NewSetupLink,
    email_key: Option<String>,
    code_hash: String,
    now: DateTime<Utc>,
    expires_at: DateTime<Utc>,
) -> Result<ActiveModel, SetupLinkError> {
    Ok(ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(link.tenant_id),
        role: Set(link.role.as_str().into()),
        email: Set(link.email),
        email_key: Set(email_key),
        issued_by: Set(link.issued_by),
        spaces: Set(stored_offers(link.spaces.as_deref().unwrap_or_default())?),
        code_hash: Set(code_hash),
        revision: Set(1),
        expires_at: Set(expires_at.fixed_offset()),
        used_at: Set(None),
        signed_up_account_id: Set(None),
        account_id: Set(None),
        created_at: Set(now.fixed_offset()),
        updated_at: Set(now.fixed_offset()),
    })
}
