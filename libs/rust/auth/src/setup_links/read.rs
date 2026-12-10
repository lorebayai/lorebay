use chrono::{DateTime, Utc};
use lorebay_core::{Tenant, tenants_by_id};
use lorebay_database::begin_read;
use lorebay_http::ApiTime;
use lorebay_types::Secret;
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::SetupLinkError;
use crate::repository::setup_link::{CODE_LABEL, SetupLinkRepository};
use crate::{AccountFeature, AuthState, OrgRole};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SetupLinkView {
    #[schema(value_type = String, format = "uuid")]
    id: Uuid,
    revision: i32,
    expires_at: ApiTime,
    names_address: bool,
    tenant: SetupLinkTenant,
    role: OrgRole,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SetupLinkTenant {
    id: String,
    name: String,
    slug: String,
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
        .expires_at(ApiTime(link.expires_at.to_utc()))
        .names_address(link.email.is_some())
        .tenant(
            SetupLinkTenant::builder()
                .id(tenant.id)
                .name(tenant.name)
                .slug(tenant.slug)
                .build(),
        )
        .role(role)
        .build())
}

async fn live_tenant(
    transaction: &DatabaseTransaction,
    id: &str,
) -> Result<Tenant, SetupLinkError> {
    tenants_by_id(transaction, &[id.to_owned()])
        .await
        .map_err(anyhow::Error::from)?
        .remove(id)
        .ok_or(SetupLinkError::NotFound)
}
