use lorebay_lib_core::{
    LibraryState, NewSpace, Space, SpaceError, SpaceRole, create_space as insert_space,
    highest_space_number,
};
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, Set};

use crate::entity::member;
use crate::repository::member::MemberRepository;

use crate::time::now_millis;

use super::caller::VerifiedCaller;
use super::primary_key;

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
            let number = highest_space_number(write.transaction())
                .await?
                .unwrap_or(0)
                .checked_add(1)
                .ok_or_else(|| DbErr::Type("Space numbers exhausted".into()))?;
            let role = SpaceRole::Owner;
            let (space, reference) = insert_space(write, &caller, number, role, input).await?;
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
