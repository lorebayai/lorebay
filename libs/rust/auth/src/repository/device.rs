use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QuerySelect, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::device::{ActiveModel, Column, Entity};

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

    pub async fn delete_by_account(&self, account_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
