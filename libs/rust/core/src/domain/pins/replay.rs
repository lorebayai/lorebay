use super::super::space_access::{
    AuthorizedSpace, READ_ROLES, check_caller_namespace, check_space,
};
use super::super::space_state::space_hold_at;
use super::read::{kind_key, pin_places, render_pin, visible_pins};
use super::target::Resolver;
use super::{Pin, PinCallIds, PinError};
use crate::repository::{PinLockRepository, PinRepository};
use crate::{
    CallContext, CallOperation, CallTarget, Caller, LibraryState, OperationAccess, OperationHandle,
    PINS_SURFACE, SpaceAccessError, SpaceRole, WriteOperation, space_of_target,
};

/// Checks the namespace before applying the person-only restriction.
pub async fn check_pin_namespace(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
) -> Result<(), PinError> {
    check_pin_request(state, caller, namespace, None).await
}

/// Checks the namespace and lets Host policy rule on an agent's call before refusing it.
pub async fn check_pin_call(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    operation: CallOperation,
    space: &str,
) -> Result<(), PinError> {
    check_pin_request(
        state,
        caller,
        namespace,
        Some((operation, CallTarget::Space(space))),
    )
    .await
}

async fn check_pin_request(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    call: Option<(CallOperation, CallTarget<'_>)>,
) -> Result<(), PinError> {
    state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            check_caller_namespace(tx, caller, namespace)
                .await
                .map_err(SpaceAccessError::from)?;
            if !state.settings().released.contains(PINS_SURFACE) {
                return Err(PinError::Unsupported);
            }
            if let Some((operation, target)) = call.filter(|_| caller.is_agent()) {
                let space = match operation {
                    CallOperation::Write(_) => space_of_target(tx, caller, target).await?,
                    CallOperation::Read(_) => None,
                };
                let context = CallContext::builder()
                    .caller(caller)
                    .operation(operation)
                    .target(target)
                    .space(space.as_ref())
                    .build();
                state.allow_caller_policy(tx, &context).await??;
            }
            caller.person()?;
            Ok(())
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
            render_pin(
                tx,
                state.settings(),
                caller,
                place.ok_or(PinError::NotFound)?,
                row,
            )
            .await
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
                // A resolved identity can still replay a commit made before the archive or hold.
                let target_id = match result {
                    Err(error) if error.problem().is_some() => {
                        if space.space.state == "archived" {
                            return Err(SpaceAccessError::Archived {
                                space: space.space.name,
                            }
                            .into());
                        }
                        if let Some(hold) =
                            space_hold_at(handle.transaction(), &space.space).await?
                        {
                            return Err(hold.refusal(handle.catalogs()).into());
                        }
                        return Err(error);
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
