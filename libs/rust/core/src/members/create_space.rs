use crate::{
    CallTarget, Caller, LibraryState, NewSpace, Space, SpaceError, Write, WriteOperation,
    build_space, create_begun_space,
};

/// Creates the space and makes the caller its owner.
pub async fn create_space_as_owner(
    state: &LibraryState,
    caller: &Caller,
    input: NewSpace,
) -> Result<Space, SpaceError> {
    state
        .run_write(async |write| create_space_as_owner_in(write, caller, input).await)
        .await
}

pub async fn create_space_as_owner_in(
    write: &mut Write<'_>,
    caller: &Caller,
    input: NewSpace,
) -> Result<Space, SpaceError> {
    write
        .begin_operation(caller, WriteOperation::CreateSpace, CallTarget::None)
        .await??;
    caller.person()?;
    let (authorized, caller_person, _) = create_begun_space(write, caller, input).await?;
    build_space(
        write.transaction(),
        write.state().settings(),
        &caller.tenant_id,
        authorized,
        caller_person,
    )
    .await
}
