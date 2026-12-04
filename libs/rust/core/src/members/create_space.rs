use lorebay_types::now_millis;
use sea_orm::Set;
use uuid::Uuid;

use crate::entity::member;
use crate::repository::MemberRepository;
use crate::{
    Caller, LibraryState, NewSpace, Space, SpaceError, SpaceRole, create_space as insert_space,
};

/// Creates the space and makes the caller its owner.
pub async fn create_space_as_owner(
    state: &LibraryState,
    caller: &Caller,
    input: NewSpace,
) -> Result<Space, SpaceError> {
    caller.person()?;
    state
        .run_write(async |write| {
            let role = SpaceRole::Owner;
            let (space, reference) = insert_space(write, caller, role, input).await?;
            let now = now_millis().map_err(anyhow::Error::from)?;
            MemberRepository::builder()
                .connection(write.transaction())
                .build()
                .insert(member::ActiveModel {
                    id: Set(Uuid::now_v7().to_string()),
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
