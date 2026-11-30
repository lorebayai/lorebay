use lorebay_lib_core::{
    Caller, LibraryState, NewSpace, Space, SpaceError, SpaceRole, TenantDetails, TenantError,
    create_space as insert_space, create_tenant, tenants_by_id,
};
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, Set,
    TransactionTrait,
};

use crate::entity::member;
use crate::repository::account::AccountRepository;
use crate::repository::member::MemberRepository;

use crate::time::now_millis;

use super::TENANT_ID;
use super::caller::VerifiedCaller;
use super::primary_key;

pub(crate) async fn initialize_tenant(
    state: &LibraryState,
    database: &DatabaseConnection,
) -> anyhow::Result<()> {
    let transaction = database.begin().await?;
    let existing = tenants_by_id(&transaction, &[TENANT_ID.to_owned()]).await?;
    let creator = AccountRepository::builder()
        .connection(&transaction)
        .build()
        .list_active(None, 1)
        .await?;
    transaction.commit().await?;
    if existing.contains_key(TENANT_ID) {
        return Ok(());
    }
    let Some(creator) = creator.into_iter().next() else {
        return Ok(());
    };
    let caller = Caller {
        person_id: creator.id,
        agent_name: None,
        tenant_id: TENANT_ID.to_owned(),
    };
    let input = TenantDetails::new("Lorebay".to_owned(), "lorebay".to_owned().try_into()?)?;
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
            lock_numbers(write.transaction()).await?;
            let role = SpaceRole::Owner;
            let (space, reference) = insert_space(write, &caller, role, input).await?;
            let now = now_millis()?;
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

const SPACE_NUMBER_LOCK: i64 = 0x7370616365;

async fn lock_numbers(transaction: &DatabaseTransaction) -> Result<(), DbErr> {
    if transaction.get_database_backend() == DbBackend::Postgres {
        transaction
            .query_one(
                Query::select()
                    .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(SPACE_NUMBER_LOCK)),
            )
            .await?;
    }
    Ok(())
}
