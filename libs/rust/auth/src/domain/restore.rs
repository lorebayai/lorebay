use std::time::SystemTime;

use chrono::{DateTime, Utc};
use lorebay_database::{Database, WriteError};
use lorebay_storage::{ReleaseError, require_open_hold};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ColumnTrait, Condition, DbErr, EntityTrait, ExprTrait, QueryFilter, QueryOrder, QuerySelect,
};
use uuid::Uuid;

use crate::entity::{
    account_email_change as email_change, account_link, agent_sign_in,
    device_sign_in_request as device_req, hand_off, oauth_code, person_sign_in, personal_token,
    refresh_token_history as refresh_history, session, setup_link, setup_link_confirm,
};

const RESTORED: &str = "restored";
const RESTORED_TOKEN_REASON: &str = "Lorebay was put back to an earlier time";
// Keeps OR expressions well below SQLite's expression-tree depth limit of 1,000.
const ACCOUNT_LINK_DELETE_CHUNK: usize = 100;

/// Ends every live sign-in, personal token, token history, device request, code and unused link in bounded writes.
pub async fn release_credentials(
    db: &Database,
    hold_id: Uuid,
    now: SystemTime,
    batch: u64,
) -> Result<(), ReleaseError> {
    let now = DateTime::<Utc>::from(now).fixed_offset();
    macro_rules! end {
        ($m:ident) => {
            end_open::<$m::Entity>(
                db,
                hold_id,
                ($m::Column::Id, $m::Column::EndedAt, $m::Column::EndReason),
                now,
                batch,
            )
            .await?
        };
    }
    macro_rules! expire {
        ($m:ident) => {
            expire_unused::<$m::Entity>(
                db,
                hold_id,
                (
                    $m::Column::Id,
                    $m::Column::UsedAt,
                    $m::Column::ExpiresAt,
                    $m::Column::UpdatedAt,
                ),
                now,
                batch,
            )
            .await?
        };
    }
    macro_rules! wipe {
        ($m:ident) => {
            delete_by_id::<$m::Entity>(db, hold_id, $m::Column::Id, batch).await?
        };
    }
    end!(session);
    end!(person_sign_in);
    end!(agent_sign_in);
    end_personal_tokens(db, hold_id, now, batch).await?;
    expire!(setup_link_confirm);
    expire!(setup_link);
    delete_account_links(db, hold_id, batch).await?;
    wipe!(email_change);
    wipe!(device_req);
    wipe!(oauth_code);
    wipe!(hand_off);
    wipe!(refresh_history);
    Ok(())
}

async fn run_batches(
    db: &Database,
    hold_id: Uuid,
    mut step: impl AsyncFnMut(&sea_orm::DatabaseTransaction) -> Result<u64, DbErr>,
) -> Result<(), ReleaseError> {
    loop {
        let changed = db
            .write(async |tx| -> Result<u64, ReleaseError> {
                require_open_hold(tx, hold_id).await?;
                Ok(step(tx).await?)
            })
            .await
            .map_err(map_write_err)?;
        if changed == 0 {
            return Ok(());
        }
    }
}

fn map_write_err(error: WriteError<ReleaseError>) -> ReleaseError {
    match error {
        WriteError::Database(error) => ReleaseError::Database(error),
        WriteError::Operation(error) => error,
        WriteError::Timeout(error) => ReleaseError::Database(DbErr::Custom(error.to_string())),
    }
}

async fn end_open<E: EntityTrait>(
    db: &Database,
    hold_id: Uuid,
    (id, ended_at, reason): (E::Column, E::Column, E::Column),
    now: DateTimeWithTimeZone,
    batch: u64,
) -> Result<(), ReleaseError>
where
    E::Column: ColumnTrait + Copy,
{
    run_batches(db, hold_id, async move |tx| {
        let ids: Vec<Uuid> = E::find()
            .select_only()
            .column(id)
            .filter(ended_at.is_null())
            .order_by_asc(id)
            .limit(batch)
            .into_tuple()
            .all(tx)
            .await?;
        if ids.is_empty() {
            return Ok(0);
        }
        Ok(E::update_many()
            .col_expr(ended_at, now.into())
            .col_expr(reason, RESTORED.into())
            .filter(id.is_in(ids))
            .filter(ended_at.is_null())
            .exec(tx)
            .await?
            .rows_affected)
    })
    .await
}

async fn end_personal_tokens(
    db: &Database,
    hold_id: Uuid,
    now: DateTimeWithTimeZone,
    batch: u64,
) -> Result<(), ReleaseError> {
    use personal_token::{Column as C, Entity as E};
    run_batches(db, hold_id, async move |tx| {
        let ids: Vec<Uuid> = E::find()
            .select_only()
            .column(C::Id)
            .filter(C::EndedAt.is_null())
            .filter(C::ExpiresAt.gt(now))
            .order_by_asc(C::ExpiresAt)
            .order_by_asc(C::Id)
            .limit(batch)
            .into_tuple()
            .all(tx)
            .await?;
        if ids.is_empty() {
            return Ok(0);
        }
        Ok(E::update_many()
            .col_expr(C::EndedAt, now.into())
            .col_expr(C::UpdatedAt, now.into())
            .col_expr(C::EndState, "stopped".into())
            .col_expr(C::ReasonCode, RESTORED.into())
            .col_expr(C::ReasonName, RESTORED_TOKEN_REASON.into())
            .filter(C::Id.is_in(ids))
            .filter(C::EndedAt.is_null())
            .exec(tx)
            .await?
            .rows_affected)
    })
    .await
}

async fn expire_unused<E: EntityTrait>(
    db: &Database,
    hold_id: Uuid,
    (id, used_at, expires_at, updated_at): (E::Column, E::Column, E::Column, E::Column),
    now: DateTimeWithTimeZone,
    batch: u64,
) -> Result<(), ReleaseError>
where
    E::Column: ColumnTrait + Copy,
{
    run_batches(db, hold_id, async move |tx| {
        let ids: Vec<Uuid> = E::find()
            .select_only()
            .column(id)
            .filter(used_at.is_null())
            .filter(expires_at.gt(now))
            .order_by_asc(expires_at)
            .order_by_asc(id)
            .limit(batch)
            .into_tuple()
            .all(tx)
            .await?;
        if ids.is_empty() {
            return Ok(0);
        }
        Ok(E::update_many()
            .col_expr(expires_at, now.into())
            .col_expr(updated_at, now.into())
            .filter(id.is_in(ids))
            .filter(used_at.is_null())
            .filter(expires_at.gt(now))
            .exec(tx)
            .await?
            .rows_affected)
    })
    .await
}

async fn delete_account_links(
    db: &Database,
    hold_id: Uuid,
    batch: u64,
) -> Result<(), ReleaseError> {
    use account_link::{Column as C, Entity as E};
    run_batches(db, hold_id, async move |tx| {
        let keys: Vec<(Uuid, String)> = E::find()
            .select_only()
            .columns([C::AccountId, C::Purpose])
            .order_by_asc(C::AccountId)
            .order_by_asc(C::Purpose)
            .limit(batch)
            .into_tuple()
            .all(tx)
            .await?;
        if keys.is_empty() {
            return Ok(0);
        }
        let mut deleted = 0_u64;
        for chunk in keys.chunks(ACCOUNT_LINK_DELETE_CHUNK) {
            let cond = chunk.iter().fold(Condition::any(), |cond, (id, purpose)| {
                cond.add(C::AccountId.eq(*id).and(C::Purpose.eq(purpose.clone())))
            });
            deleted =
                deleted.saturating_add(E::delete_many().filter(cond).exec(tx).await?.rows_affected);
        }
        Ok(deleted)
    })
    .await
}

async fn delete_by_id<E: EntityTrait>(
    db: &Database,
    hold_id: Uuid,
    id: E::Column,
    batch: u64,
) -> Result<(), ReleaseError>
where
    E::Column: ColumnTrait + Copy,
{
    run_batches(db, hold_id, async move |tx| {
        let ids: Vec<Uuid> = E::find()
            .select_only()
            .column(id)
            .order_by_asc(id)
            .limit(batch)
            .into_tuple()
            .all(tx)
            .await?;
        if ids.is_empty() {
            return Ok(0);
        }
        Ok(E::delete_many()
            .filter(id.is_in(ids))
            .exec(tx)
            .await?
            .rows_affected)
    })
    .await
}
