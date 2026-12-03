use lorebay_core::{
    Caller, LibraryState, NewSpace, Space, SpaceError, SpaceRole, TenantDetails, TenantError,
    create_space as insert_space, create_tenant, rename_tenant, tenants_by_id,
};
use sea_orm::{DatabaseConnection, Set, TransactionTrait};

use crate::entity::member;
use crate::repository::member::MemberRepository;

use lorebay_types::now_millis;

use super::TENANT_ID;
use super::caller::VerifiedCaller;
use super::primary_key;

pub(crate) async fn initialize_tenant(
    state: &LibraryState,
    database: &DatabaseConnection,
    slug: &str,
    creator: &str,
) -> anyhow::Result<()> {
    let transaction = database.begin().await?;
    let mut existing = tenants_by_id(&transaction, &[TENANT_ID.to_owned()]).await?;
    transaction.commit().await?;
    let caller = Caller {
        person_id: creator.to_owned(),
        agent_name: None,
        tenant_id: TENANT_ID.to_owned(),
    };
    let input = TenantDetails::new("Lorebay".to_owned(), slug.to_owned().try_into()?)?;
    if let Some(tenant) = existing.remove(TENANT_ID) {
        if tenant.slug != slug {
            state
                .run_write(async |write| rename_tenant(write, &caller, input).await)
                .await?;
        }
        return Ok(());
    }
    match state
        .run_write(async |write| create_tenant(write, &caller, input).await)
        .await
    {
        Ok(_) | Err(TenantError::IdTaken) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn create_space(
    state: &LibraryState,
    caller: &VerifiedCaller,
    input: NewSpace,
) -> Result<Space, SpaceError> {
    let caller = caller.library_caller();
    caller.person()?;
    state
        .run_write(async |write| {
            let role = SpaceRole::Owner;
            let (space, reference) = insert_space(write, &caller, role, input).await?;
            let now = now_millis().map_err(anyhow::Error::from)?;
            MemberRepository::builder()
                .connection(write.transaction())
                .build()
                .insert(member::ActiveModel {
                    id: Set(primary_key()),
                    space_id: Set(reference.id),
                    space_number: Set(reference.number),
                    account_id: Set(caller.person_id.clone()),
                    role: Set(role.as_str().to_owned()),
                    created_at: Set(now),
                    updated_at: Set(now),
                })
                .await?;
            Ok(space)
        })
        .await
}
