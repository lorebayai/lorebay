use crate::{
    CallTarget, Caller, LibraryState, NewSpace, Space, SpaceError, WriteOperation,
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
            let (space, _) = create_begun_space(write, caller, input).await?;
            Ok(space)
        })
        .await
}
