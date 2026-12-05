use lorebay_auth::TENANT_ID;
use lorebay_core::{
    Caller, LibraryState, NewTenant, TenantDetails, TenantError, create_tenant, rename_tenant,
    tenants_by_id,
};
use sea_orm::{DatabaseConnection, TransactionTrait};

use crate::OrgConfig;

pub(crate) async fn initialize_tenant(
    state: &LibraryState,
    database: &DatabaseConnection,
    org: &OrgConfig,
    creator: &str,
) -> anyhow::Result<()> {
    let slug = org.slug_or_default();
    let name = org.name_or_default();
    if org.slug.is_none() {
        tracing::info!("org.slug is not set; using the default {slug}");
    }
    if org.name.is_none() {
        tracing::info!("org.name is not set; using the default {name}");
    }
    let transaction = database.begin().await?;
    let mut existing = tenants_by_id(&transaction, &[TENANT_ID.to_owned()]).await?;
    transaction.commit().await?;
    let caller = Caller {
        person_id: creator.to_owned(),
        agent_name: None,
        tenant_id: TENANT_ID.to_owned(),
    };
    let input = TenantDetails::new(name.to_owned(), slug.to_owned().try_into()?)?;
    if let Some(tenant) = existing.remove(TENANT_ID) {
        if tenant.slug != slug || tenant.name != name {
            state
                .run_write(async |write| {
                    rename_tenant(write, Some(&caller), TENANT_ID, input).await
                })
                .await?;
        }
        return Ok(());
    }
    let input = NewTenant::builder()
        .id(TENANT_ID)
        .details(input)
        .creator_person_id(creator)
        .build();
    match state
        .run_write(async |write| create_tenant(write, Some(&caller), input).await)
        .await
    {
        Ok(_) | Err(TenantError::IdTaken) => Ok(()),
        Err(error) => Err(error.into()),
    }
}
