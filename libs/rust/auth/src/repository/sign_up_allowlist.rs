use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ConnectionTrait, DbErr, EntityTrait, Set, TryInsertResult};
use typed_builder::TypedBuilder;

use crate::entity::sign_up_allowlist::{ActiveModel, Entity};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignUpAllowlistRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SignUpAllowlistRepository<'_, C> {
    pub async fn insert_missing(
        &self,
        address_key: &str,
        created_at: DateTimeWithTimeZone,
    ) -> Result<bool, DbErr> {
        let row = ActiveModel {
            address_key: Set(address_key.into()),
            created_at: Set(created_at),
        };
        Ok(matches!(
            Entity::insert(row)
                .on_conflict_do_nothing()
                .exec_without_returning(self.connection)
                .await?,
            TryInsertResult::Inserted(1)
        ))
    }

    pub async fn delete(&self, address_key: &str) -> Result<bool, DbErr> {
        Ok(Entity::delete_by_id(address_key)
            .exec(self.connection)
            .await?
            .rows_affected
            != 0)
    }

    pub async fn contains(&self, address_key: &str) -> Result<bool, DbErr> {
        Ok(Entity::find_by_id(address_key)
            .one(self.connection)
            .await?
            .is_some())
    }
}
