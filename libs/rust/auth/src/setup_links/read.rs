use chrono::{DateTime, Utc};
use lorebay_core::{AccountCall, ActorChannel, Tenant, tenants_by_id};
use lorebay_database::begin_read;
use lorebay_types::{Secret, sha256_hex};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::SetupLinkError;
use super::confirm::confirm_is_live;
use crate::domain::account_deletion::account_is_live_in;
use crate::entity::{account, setup_link};
use crate::repository::account::AccountRepository;
use crate::repository::setup_link::{CODE_LABEL, SetupLinkRepository};
use crate::repository::setup_link_confirm::SetupLinkConfirmRepository;
use crate::{AccountFeature, AuthState, OrgRole};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkView {
    pub id: Uuid,
    pub revision: i32,
    pub expires_at: DateTime<Utc>,
    pub names_address: bool,
    pub tenant: Tenant,
    pub role: OrgRole,
    #[builder(default = false)]
    pub ended: bool,
    #[builder(default = false)]
    pub can_accept_without_code: bool,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SetupLinkAcceptanceMode {
    ConfirmLinkRequired,
    WithCode,
    WithoutCode,
}

pub(crate) async fn read_by_code(
    state: &AuthState,
    code: &Secret<String>,
    account: Option<Uuid>,
) -> Result<(SetupLinkView, Option<SetupLinkAcceptanceMode>), SetupLinkError> {
    let offered = state
        .identity
        .account_store
        .capabilities()
        .features
        .contains(&AccountFeature::SetupLinks);
    let bootstrap_org = if offered {
        None
    } else {
        Some(state.org_tenant.get().ok_or(SetupLinkError::NotFound)?)
    };

    // One snapshot keeps concurrent tenant deletion from separating the link and tenant reads.
    let transaction = begin_read(state.database.connection())
        .await
        .map_err(anyhow::Error::from)?;
    if let Some(account_id) = account {
        let call = AccountCall::builder()
            .account_id(account_id)
            .operation("get_setup_link_by_code")
            .channel(ActorChannel::Web)
            .build();
        state
            .library
            .allow_account_call(&transaction, &call)
            .await??;
    }
    if let Some(org) = bootstrap_org {
        let tenant = live_tenant(&transaction, org).await?;
        return Err(SetupLinkError::NotOffered { org: tenant.name });
    }

    let hash = state
        .identity
        .hash_key
        .keyed_hash(CODE_LABEL, code.expose());
    let original = SetupLinkRepository::builder()
        .connection(&transaction)
        .build()
        .by_code_hash(&hash)
        .await?;
    let (link, acceptance) = if let Some(link) = original {
        if link.used_at.is_some() || link.expires_at <= DateTime::<Utc>::from(state.clock.now()) {
            return Err(SetupLinkError::Ended);
        }
        let acceptance = match account {
            Some(id) => Some(original_acceptance(&transaction, state, &link, id).await?),
            None => None,
        };
        (link, acceptance)
    } else {
        let account = account.ok_or(SetupLinkError::NotFound)?;
        (
            live_confirm_link(&transaction, state, account, code).await?,
            Some(SetupLinkAcceptanceMode::WithCode),
        )
    };
    let tenant = live_tenant(&transaction, &link.tenant_id.to_string()).await?;
    transaction.commit().await.map_err(anyhow::Error::from)?;
    Ok((view(link, tenant)?, acceptance))
}

async fn original_acceptance(
    transaction: &DatabaseTransaction,
    state: &AuthState,
    link: &setup_link::Model,
    account: Uuid,
) -> Result<SetupLinkAcceptanceMode, SetupLinkError> {
    if link.signed_up_account_id.is_some_and(|id| id != account) {
        return Err(SetupLinkError::NotFound);
    }
    if link.email_key.is_none() {
        return Ok(SetupLinkAcceptanceMode::WithCode);
    }
    let account = AccountRepository {
        connection: transaction,
    }
    .by_id(account)
    .await?
    .ok_or(SetupLinkError::NotFound)?;
    if matches_address(state, link, &account) {
        Ok(SetupLinkAcceptanceMode::WithoutCode)
    } else if link.signed_up_account_id.is_some() {
        Err(SetupLinkError::NotFound)
    } else {
        Ok(SetupLinkAcceptanceMode::ConfirmLinkRequired)
    }
}

pub(super) async fn live_tenant(
    transaction: &DatabaseTransaction,
    id: &str,
) -> Result<Tenant, SetupLinkError> {
    tenants_by_id(transaction, &[id.to_owned()])
        .await
        .map_err(anyhow::Error::from)?
        .remove(id)
        .ok_or(SetupLinkError::NotFound)
}

/// Reads only this tenant's link in the supplied snapshot; a Host authorizes disclosure.
pub async fn read_setup_link_in(
    transaction: &DatabaseTransaction,
    state: &AuthState,
    tenant: Uuid,
    id: Uuid,
    account: Option<Uuid>,
) -> Result<SetupLinkView, SetupLinkError> {
    let org = live_tenant(transaction, &tenant.to_string()).await?;
    if !state
        .identity
        .account_store
        .capabilities()
        .features
        .contains(&AccountFeature::SetupLinks)
    {
        return Err(SetupLinkError::NotOffered { org: org.name });
    }
    let (link, eligible) = SetupLinkRepository {
        connection: transaction,
    }
    .by_id_for_account(tenant, id, account)
    .await?
    .ok_or(SetupLinkError::NotFound)?;
    let ended =
        link.used_at.is_some() || link.expires_at <= DateTime::<Utc>::from(state.clock.now());
    let can_accept_without_code = !ended
        && eligible
        && state
            .identity
            .account_store
            .capabilities()
            .features
            .contains(&AccountFeature::EmailVerified);
    let mut view = view(link, org)?;
    view.ended = ended;
    view.can_accept_without_code = can_accept_without_code;
    Ok(view)
}

/// Reads a live confirm for this tenant and account; a Host authorizes disclosure.
pub async fn read_setup_link_by_confirm_code_in(
    transaction: &DatabaseTransaction,
    state: &AuthState,
    tenant: Uuid,
    account: Uuid,
    code: &Secret<String>,
) -> Result<SetupLinkView, SetupLinkError> {
    let link = live_confirm_link(transaction, state, account, code).await?;
    if link.tenant_id != tenant {
        return Err(SetupLinkError::NotFound);
    }
    let view = read_setup_link_in(transaction, state, tenant, link.id, Some(account)).await?;
    if view.ended {
        return Err(SetupLinkError::NotFound);
    }
    Ok(view)
}

async fn live_confirm_link(
    tx: &DatabaseTransaction,
    state: &AuthState,
    account: Uuid,
    code: &Secret<String>,
) -> Result<setup_link::Model, SetupLinkError> {
    let hash = sha256_hex(code.expose());
    let (confirm, link) = SetupLinkConfirmRepository { connection: tx }
        .by_code_hash(account, &hash)
        .await?
        .ok_or(SetupLinkError::NotFound)?;
    if !confirm_is_live(&confirm, &link, DateTime::<Utc>::from(state.clock.now()))
        || !account_is_live_in(tx, account).await?
    {
        return Err(SetupLinkError::NotFound);
    }
    Ok(link)
}

fn view(link: setup_link::Model, org: Tenant) -> Result<SetupLinkView, SetupLinkError> {
    Ok(SetupLinkView::builder()
        .id(link.id)
        .revision(link.revision)
        .expires_at(link.expires_at.to_utc())
        .names_address(link.email.is_some())
        .tenant(org)
        .role(OrgRole::parse(&link.role).ok_or_else(|| anyhow::anyhow!("invalid setup-link role"))?)
        .build())
}

pub(super) fn matches_address(
    state: &AuthState,
    link: &setup_link::Model,
    account: &account::Model,
) -> bool {
    state
        .identity
        .account_store
        .capabilities()
        .features
        .contains(&AccountFeature::EmailVerified)
        && account.email_verified_at.is_some()
        && link.email_key.is_some()
        && link.email_key == account.email_key
}
