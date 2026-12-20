use super::super::space_access::{
    AuthorizedSpace, READ_ROLES, check_caller_namespace, check_space,
};
use super::read::{kind_key, pin_places, render_pin, visible_pins};
use super::target::Resolver;
use super::{Pin, PinCallIds, PinError};
use crate::repository::{PinLockRepository, PinRepository};
use crate::{
    CallTarget, Caller, LibraryState, OperationAccess, OperationHandle, PINS_SURFACE,
    SpaceAccessError, SpaceRole, WriteOperation,
};

/// Checks the namespace before applying the person-only restriction.
pub async fn check_pin_namespace(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
) -> Result<(), PinError> {
    state
        .run_server_read(async |handle| {
            check_caller_namespace(handle.transaction(), caller, namespace)
                .await
                .map_err(SpaceAccessError::from)?;
            check_pin_caller(state, caller)
        })
        .await
}

/// Resolves an add to the identities bound to a keyed write.
pub async fn prepare_pin_add(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    target: &str,
    version: Option<i64>,
) -> Result<PinCallIds, PinError> {
    prepare(
        state,
        caller,
        space,
        WriteOperation::AddPin,
        async |resolver| resolver.add(target, version).await.map(|row| row.id),
    )
    .await
}

/// Resolves a move or remove to its target identity, even after the pin is gone.
pub async fn prepare_pin_record(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    record: &str,
    operation: WriteOperation,
) -> Result<PinCallIds, PinError> {
    prepare(state, caller, space, operation, async |resolver| {
        resolver.record(record).await.map(|row| row.id)
    })
    .await
}

/// Answers an earlier add or move from the current readable pin.
pub async fn replay_pin(
    state: &LibraryState,
    caller: &Caller,
    reference: &str,
    expected: PinCallIds,
) -> Result<Pin, PinError> {
    check_pin_caller(state, caller)?;
    state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let space = authorize_pin_write(handle, caller, reference).await?;
            if space.space.id != expected.space_id {
                return Err(PinError::NotFound);
            }
            let target = Resolver {
                handle,
                state,
                caller,
                space: &space,
                space_ref: reference,
            }
            .record(&expected.target_id.to_string())
            .await?;
            let repo = PinRepository(tx);
            let row = repo
                .by_target(expected.space_id, kind_key(target.kind), target.id)
                .await?
                .ok_or(PinError::NotFound)?;
            let visible = visible_pins(tx, state, caller, (reference, expected.space_id)).await?;
            let (_, place, _) = pin_places(tx, visible, row.id, None).await?;
            render_pin(tx, caller, place.ok_or(PinError::NotFound)?, row).await
        })
        .await
}

/// Rechecks access to a recorded remove without requiring the removed pin.
pub async fn replay_pin_remove(
    state: &LibraryState,
    caller: &Caller,
    reference: &str,
    expected: PinCallIds,
) -> Result<(), PinError> {
    let ids = prepare_pin_record(
        state,
        caller,
        reference,
        &expected.target_id.to_string(),
        WriteOperation::RemovePin,
    )
    .await?;
    if ids != expected {
        return Err(PinError::NotFound);
    }
    Ok(())
}

pub(in crate::domain) async fn authorize_pin_write(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
) -> Result<AuthorizedSpace, SpaceAccessError> {
    caller.person()?;
    let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    if PinLockRepository(handle.transaction())
        .scope_gone(authorized.space.tenant_id, authorized.space.id)
        .await
        .map_err(anyhow::Error::from)?
    {
        return Err(SpaceAccessError::NotFound);
    }
    if !matches!(authorized.role, SpaceRole::Owner | SpaceRole::Admin) {
        return Err(SpaceAccessError::PinRoleRequired {
            space: authorized.space.name,
        });
    }
    Ok(authorized)
}

pub(super) fn check_pin_caller(state: &LibraryState, caller: &Caller) -> Result<(), PinError> {
    if !state.settings().released.contains(PINS_SURFACE) {
        return Err(PinError::Unsupported);
    }
    caller.person()?;
    Ok(())
}

async fn prepare(
    state: &LibraryState,
    caller: &Caller,
    reference: &str,
    operation: WriteOperation,
    resolve: impl AsyncFnOnce(Resolver<'_>) -> Result<uuid::Uuid, PinError>,
) -> Result<PinCallIds, PinError> {
    check_pin_caller(state, caller)?;
    state
        .run_read(
            caller,
            operation,
            CallTarget::Space(reference),
            async |handle| {
                let space = authorize_pin_write(handle, caller, reference).await?;
                let result = resolve(Resolver {
                    handle,
                    state,
                    caller,
                    space: &space,
                    space_ref: reference,
                })
                .await;
                let target_id = match result {
                    Err(error) if space.space.state == "archived" && error.problem().is_some() => {
                        return Err(SpaceAccessError::Archived {
                            space: space.space.name,
                        }
                        .into());
                    }
                    other => other?,
                };
                Ok(PinCallIds {
                    space_id: space.space.id,
                    target_id,
                })
            },
        )
        .await
}
