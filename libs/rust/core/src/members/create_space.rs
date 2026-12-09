use lorebay_types::now_millis;
use sea_orm::Set;
use uuid::Uuid;

use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::member;
use crate::repository::MemberRepository;
use crate::{
    CallTarget, Caller, LibraryState, NewSpace, Space, SpaceError, SpaceRole, WriteOperation,
    create_begun_space,
};

/// Creates the space and makes the caller its owner.
pub async fn create_space_as_owner(
    state: &LibraryState,
    caller: &Caller,
    input: NewSpace,
) -> Result<Space, SpaceError> {
    state
        .run_write(async |write| {
            write
                .begin_operation(caller, WriteOperation::CreateSpace, CallTarget::None)
                .await??;
            caller.person()?;
            let role = SpaceRole::Owner;
            let (space, reference) = create_begun_space(write, caller, role, input).await?;
            let now = now_millis().map_err(anyhow::Error::from)?;
            MemberRepository::builder()
                .connection(write.transaction())
                .build()
                .insert(member::ActiveModel {
                    id: Set(Uuid::now_v7()),
                    space_id: Set(require_stored_id(&reference.id)?),
                    account_id: Set(require_stored_id(&caller.person_id)?),
                    role: Set(role.as_str().to_owned()),
                    created_at: Set(stored_time(now)?),
                    updated_at: Set(stored_time(now)?),
                })
                .await?;
            Ok(space)
        })
        .await
}
