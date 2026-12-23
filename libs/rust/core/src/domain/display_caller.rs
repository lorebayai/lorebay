use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones, guard_tombstones};
use sea_orm::{DatabaseTransaction, DbErr};
use uuid::Uuid;

use crate::repository::PersonRepository;
use crate::{Caller, CallerError, LibraryState, TenantError, lock_tenant_for_write};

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
    let scope = Scope {
        kind: ScopeKind::Account,
        id: account,
    };
    guard_tombstones(tx, [scope])
        .await
        .map_err(anyhow::Error::from)?;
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
