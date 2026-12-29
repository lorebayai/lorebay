use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, Order, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::device::{ActiveModel, Column, Entity, Model};
use crate::entity::session;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeviceUpsert<'a> {
    pub account_id: Uuid,
    pub browser: Option<&'a str>,
    pub device_hash: String,
    pub signed_in_at: DateTimeWithTimeZone,
    pub system: Option<&'a str>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeviceRepository<'a, C> {
    pub connection: &'a C,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DevicePage<'a> {
    pub account_id: Uuid,
    pub current: &'a str,
    pub cutoff: DateTimeWithTimeZone,
    pub after: Option<&'a (bool, DateTimeWithTimeZone, String)>,
    pub limit: u64,
}

impl<C: ConnectionTrait> DeviceRepository<'_, C> {
    /// Inserts or refreshes a device row and reports whether it was created.
    pub async fn upsert(&self, input: DeviceUpsert<'_>) -> Result<bool, DbErr> {
        let mut query = Entity::find_by_id((input.account_id, input.device_hash.clone()));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        let existing = query.one(self.connection).await?;
        match existing {
            None => {
                ActiveModel {
                    account_id: Set(input.account_id),
                    device_hash: Set(input.device_hash),
                    browser: Set(input.browser.map(str::to_owned)),
                    system: Set(input.system.map(str::to_owned)),
                    first_signed_in_at: Set(input.signed_in_at),
                    last_signed_in_at: Set(input.signed_in_at),
                }
                .insert(self.connection)
                .await?;
                Ok(true)
            }
            Some(device) if input.signed_in_at < device.last_signed_in_at => Ok(false),
            Some(device) => {
                let mut model: ActiveModel = device.into();
                model.browser = Set(input
                    .browser
                    .map(str::to_owned)
                    .or(model.browser.take().flatten()));
                model.system = Set(input
                    .system
                    .map(str::to_owned)
                    .or(model.system.take().flatten()));
                model.last_signed_in_at = Set(input.signed_in_at);
                model.update(self.connection).await?;
                Ok(false)
            }
        }
    }

    pub async fn all_by_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .order_by_asc(Column::FirstSignedInAt)
            .all(self.connection)
            .await
    }

    pub async fn by_account_and_hash(
        &self,
        account_id: Uuid,
        hash: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id((account_id, hash.to_owned()))
            .one(self.connection)
            .await
    }

    pub async fn list_recent_page(&self, page: DevicePage<'_>) -> Result<Vec<Model>, DbErr> {
        let DevicePage {
            account_id,
            current,
            cutoff,
            after,
            limit,
        } = page;
        let live_session = Query::select()
            .expr(Expr::value(1))
            .from(session::Entity)
            .and_where(Expr::col((session::Entity, session::Column::AccountId)).eq(account_id))
            .and_where(
                Expr::col((session::Entity, session::Column::DeviceHash))
                    .eq(Expr::col((Entity, Column::DeviceHash))),
            )
            .and_where(Expr::col((session::Entity, session::Column::EndedAt)).is_null())
            .and_where(Expr::col((session::Entity, session::Column::LastUsedAt)).gt(cutoff))
            .to_owned();
        let mut query = Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::LastSignedInAt.gt(cutoff))
            .filter(
                Condition::any()
                    .add(Column::DeviceHash.eq(current))
                    .add(Expr::exists(live_session)),
            );
        if let Some((was_current, time, hash)) = after {
            let later = Condition::any().add(Column::LastSignedInAt.lt(*time)).add(
                Condition::all()
                    .add(Column::LastSignedInAt.eq(*time))
                    .add(Column::DeviceHash.gt(hash.clone())),
            );
            let condition = if *was_current {
                Condition::any().add(Column::DeviceHash.ne(current)).add(
                    Condition::all()
                        .add(Column::DeviceHash.eq(current))
                        .add(later),
                )
            } else {
                Condition::all()
                    .add(Column::DeviceHash.ne(current))
                    .add(later)
            };
            query = query.filter(condition);
        }
        query
            .order_by(
                Expr::expr(Expr::col(Column::DeviceHash).eq(current)),
                Order::Desc,
            )
            .order_by_desc(Column::LastSignedInAt)
            .order_by_asc(Column::DeviceHash)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn delete_by_account(&self, account_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
