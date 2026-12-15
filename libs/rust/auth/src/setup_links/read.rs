use chrono::{DateTime, Utc};
use lorebay_core::{Tenant, tenants_by_id};
use lorebay_database::begin_read;
use lorebay_types::Secret;
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::SetupLinkError;
use crate::domain::access::AccessError;
use crate::domain::account_deletion::refuse_deleted_account;
use crate::entity::{account, setup_link};
use crate::repository::account::AccountRepository;
use crate::repository::setup_link::{CODE_LABEL, SetupLinkRepository};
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

pub(crate) async fn read_by_code(
    state: &AuthState,
    code: &Secret<String>,
) -> Result<SetupLinkView, SetupLinkError> {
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
    if let Some(org) = bootstrap_org {
        let tenant = live_tenant(&transaction, org).await?;
        return Err(SetupLinkError::NotOffered { org: tenant.name });
    }

    let hash = state
        .identity
        .hash_key
        .keyed_hash(CODE_LABEL, code.expose());
    let link = SetupLinkRepository::builder()
        .connection(&transaction)
        .build()
        .by_code_hash(&hash)
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(SetupLinkError::NotFound)?;
    if link.used_at.is_some() || link.expires_at <= DateTime::<Utc>::from(state.clock.now()) {
        return Err(SetupLinkError::Ended);
    }

    let tenant = live_tenant(&transaction, &link.tenant_id.to_string()).await?;
    let role =
        OrgRole::parse(&link.role).ok_or_else(|| anyhow::anyhow!("invalid setup-link role"))?;
    transaction.commit().await.map_err(anyhow::Error::from)?;
    Ok(SetupLinkView::builder()
        .id(link.id)
        .revision(link.revision)
        .expires_at(link.expires_at.to_utc())
        .names_address(link.email.is_some())
        .tenant(tenant)
        .role(role)
        .build())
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
    let link = SetupLinkRepository {
        connection: transaction,
    }
    .by_id(tenant, id)
    .await?
    .ok_or(SetupLinkError::NotFound)?;
    let tenant = live_tenant(transaction, &tenant.to_string()).await?;
    if !state
        .identity
        .account_store
        .capabilities()
        .features
        .contains(&AccountFeature::SetupLinks)
    {
        return Err(SetupLinkError::NotOffered { org: tenant.name });
    }
    let ended =
        link.used_at.is_some() || link.expires_at <= DateTime::<Utc>::from(state.clock.now());
    let can_accept_without_code = if let Some(id) = account {
        match refuse_deleted_account(transaction, id).await {
            Ok(()) => AccountRepository {
                connection: transaction,
            }
            .by_id(id)
            .await?
            .is_some_and(|account| !ended && matches_address(state, &link, &account)),
            Err(AccessError::AccountDeleted) => false,
            Err(error) => return Err(SetupLinkError::Internal(error.into())),
        }
    } else {
        false
    };
    Ok(SetupLinkView::builder()
        .id(link.id)
        .revision(link.revision)
        .expires_at(link.expires_at.to_utc())
        .names_address(link.email.is_some())
        .tenant(tenant)
        .role(OrgRole::parse(&link.role).ok_or_else(|| anyhow::anyhow!("invalid setup-link role"))?)
        .ended(ended)
        .can_accept_without_code(can_accept_without_code)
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
