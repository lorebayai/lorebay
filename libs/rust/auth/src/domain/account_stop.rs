use anyhow::Result;
use lorebay_core::Write;
use sea_orm::ConnectionTrait;
use uuid::Uuid;

use crate::domain::stored::stored_time;
use crate::repository::account::AccountRepository;
use crate::repository::account_change::AccountChangeRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::repository::session::SessionRepository;
use crate::repository::setup_link::SetupLinkRepository;

const ACCOUNT_STOPPED_REASON: &str = "account_stopped";

/// Reads the account linked to `person_id` in `tenant_id`, if `tenant_id` is an org.
pub async fn org_person_account(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    person_id: Uuid,
) -> Result<Option<Uuid>> {
    if AccountRepository::builder()
        .connection(connection)
        .build()
        .by_namespace(tenant_id)
        .await?
        .is_some()
    {
        return Ok(None);
    }
    Ok(AccountPersonRepository::builder()
        .connection(connection)
        .build()
        .by_person(tenant_id, person_id)
        .await?
        .map(|link| link.account_id))
}

/// Stops or starts the account and records `account.stop_changed` when that changes.
/// Stopping sets `account.stopped_at`; starting clears it and sets `account.restarted_at`.
pub async fn change_account_stop(
    write: &mut Write<'_>,
    account_id: Uuid,
    stopped: bool,
) -> Result<()> {
    let deleting = AccountChangeRepository::builder()
        .connection(write.transaction())
        .build()
        .deletion_by_account(account_id)
        .await?
        .is_some();
    if deleting {
        write.finish_without_record();
        return Ok(());
    }
    let accounts = AccountRepository::builder()
        .connection(write.transaction())
        .build();
    let Some(account) = accounts.lock_for_no_key_update(account_id).await? else {
        write.finish_without_record();
        return Ok(());
    };
    let before = account.stopped_at.is_some();
    if before == stopped {
        write.finish_without_record();
        return Ok(());
    }
    let now = stored_time(write.clock_time().timestamp_millis())?;
    accounts.set_stop(account.id, stopped, now).await?;
    if stopped {
        SessionRepository::builder()
            .connection(write.transaction())
            .build()
            .end_open_for_account(account.id, now, ACCOUNT_STOPPED_REASON)
            .await?;
        SetupLinkRepository::builder()
            .connection(write.transaction())
            .build()
            .end_for_account(account.id, now)
            .await?;
    }
    write.record_account_stop(account.id, stopped)?;
    Ok(())
}
