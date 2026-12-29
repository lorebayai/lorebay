use std::time::SystemTime;

use chrono::{DateTime, Utc};
use lorebay_database::{Database, WriteError};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ColumnTrait, Condition, DbErr, EntityTrait, ExprTrait, QueryFilter, QueryOrder, QuerySelect,
};
use uuid::Uuid;

use crate::entity::{
    account_email_change as email_change, account_link, agent_sign_in,
    device_sign_in_request as device_req, hand_off, oauth_code, person_sign_in,
    refresh_token_history as refresh_history, session, setup_link, setup_link_confirm,
};

const RESTORED: &str = "restored";

/// Ends every live sign-in, token history, device request, code and unused link in bounded writes.
pub async fn release_credentials(
    db: &Database,
    now: SystemTime,
    batch: u64,
) -> Result<(), WriteError<DbErr>> {
    let now = DateTime::<Utc>::from(now).fixed_offset();
    macro_rules! end {
        ($m:ident) => {
            end_open::<$m::Entity>(
                db,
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
            delete_by_id::<$m::Entity>(db, $m::Column::Id, batch).await?
        };
    }
    end!(session);
    end!(person_sign_in);
    end!(agent_sign_in);
    expire!(setup_link_confirm);
    expire!(setup_link);
    delete_account_links(db, batch).await?;
    wipe!(email_change);
    wipe!(device_req);
    wipe!(oauth_code);
    wipe!(hand_off);
    wipe!(refresh_history);
    Ok(())
}

async fn end_open<E: EntityTrait>(
    db: &Database,
    (id, ended_at, reason): (E::Column, E::Column, E::Column),
    now: DateTimeWithTimeZone,
    batch: u64,
) -> Result<(), WriteError<DbErr>>
where
    E::Column: ColumnTrait + Copy,
{
    while db
        .write(async |tx| -> Result<u64, DbErr> {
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
        .await?
        > 0
    {}
    Ok(())
}

async fn expire_unused<E: EntityTrait>(
    db: &Database,
    (id, used_at, expires_at, updated_at): (E::Column, E::Column, E::Column, E::Column),
    now: DateTimeWithTimeZone,
    batch: u64,
) -> Result<(), WriteError<DbErr>>
where
    E::Column: ColumnTrait + Copy,
{
    while db
        .write(async |tx| -> Result<u64, DbErr> {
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
        .await?
        > 0
    {}
    Ok(())
}

async fn delete_account_links(db: &Database, batch: u64) -> Result<(), WriteError<DbErr>> {
    use account_link::{Column as C, Entity as E};
    while db
        .write(async |tx| -> Result<u64, DbErr> {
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
            let cond = keys
                .into_iter()
                .fold(Condition::any(), |cond, (id, purpose)| {
                    cond.add(C::AccountId.eq(id).and(C::Purpose.eq(purpose)))
                });
            Ok(E::delete_many().filter(cond).exec(tx).await?.rows_affected)
        })
        .await?
        > 0
    {}
    Ok(())
}

async fn delete_by_id<E: EntityTrait>(
    db: &Database,
    id: E::Column,
    batch: u64,
) -> Result<(), WriteError<DbErr>>
where
    E::Column: ColumnTrait + Copy,
{
    while db
        .write(async |tx| -> Result<u64, DbErr> {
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
        .await?
        > 0
    {}
    Ok(())
}
