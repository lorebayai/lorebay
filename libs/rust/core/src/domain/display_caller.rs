use lorebay_storage::{
    ErasureCause, Scope as ErasureScope, ScopeKind, covering_tombstones, guard_tombstones,
};
use sea_orm::{DatabaseTransaction, DbErr};
use uuid::Uuid;

use crate::repository::PersonRepository;
use crate::{
    Caller, CallerError, Hint, LibraryState, Scope, TenantError, Write, lock_tenant_for_write,
};

/// Takes the locks every Display state write takes, in order; `false` when the caller is no longer
/// this active person.
pub(super) async fn lock_display_caller<E>(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    account: Uuid,
) -> Result<bool, E>
where
    E: From<anyhow::Error> + From<CallerError> + From<DbErr> + From<TenantError>,
{
    state
        .display_accounts()
        .lock_display_account_in_transaction(tx, account)
        .await??;
    lock_tenant_for_write(tx, &caller.tenant_id).await?;
    if state.refresh_caller(tx, caller).await?.as_ref() != Some(caller) {
        return Ok(false);
    }
    let active = PersonRepository::builder()
        .connection(tx)
        .build()
        .share_ids(&caller.tenant_id, &[caller.person_id().to_owned()])
        .await?
        .into_iter()
        .any(|person| person.removed_at.is_none());
    if !active {
        return Ok(false);
    }
    let scope = ErasureScope {
        kind: ScopeKind::Account,
        id: account,
    };
    let erased = covering_tombstones(tx, &[scope])
        .await
        .map_err(anyhow::Error::from)?
        .iter()
        .any(|row| row.cause != ErasureCause::Removal);
    if erased {
        return Err(CallerError::AccountDeleted.into());
    }
    Ok(true)
}

/// Holds off erasures of what a Display state row names until the write commits; `false` when one
/// of them is erased already.
pub(super) async fn guard_display_scopes<E>(
    tx: &DatabaseTransaction,
    scopes: &[ErasureScope],
) -> Result<bool, E>
where
    E: From<anyhow::Error> + From<CallerError>,
{
    guard_tombstones(tx, scopes.iter().copied())
        .await
        .map_err(anyhow::Error::from)?;
    let erased: Vec<_> = covering_tombstones(tx, scopes)
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .filter(|row| row.cause != ErasureCause::Removal)
        .collect();
    if erased
        .iter()
        .any(|row| row.scope.kind == ScopeKind::Account)
    {
        return Err(CallerError::AccountDeleted.into());
    }
    Ok(erased.is_empty())
}

/// Raises the account's display revision and hints its other devices.
pub(super) async fn hint_display_account(
    write: &Write<'_>,
    account: Uuid,
    kinds: &[&str],
) -> anyhow::Result<()> {
    let (state, tx) = (write.state(), write.transaction());
    let revision = state
        .display_accounts()
        .raise_display_revision_in_transaction(tx, account)
        .await?;
    if let Some(bus) = &state.live_bus {
        let hint = Hint {
            scope: Scope::Account {
                account_id: account,
            },
            kinds: kinds.iter().map(|&kind| kind.into()).collect(),
        }
        .with_display_revision(revision);
        bus.publish(tx, &[hint]).await?;
    }
    Ok(())
}
