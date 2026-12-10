use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::setup_link::{Column, Entity, Model};

pub(crate) const CODE_LABEL: &str = "setup-link";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SetupLinkRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SetupLinkRepository<'_, C> {
    pub async fn by_code_hash(&self, code_hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::CodeHash.eq(code_hash))
            .one(self.connection)
            .await
    }

    pub async fn live_naming(
        &self,
        email_key: &str,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::EmailKey.eq(email_key))
            .filter(Column::UsedAt.is_null())
            .filter(Column::ExpiresAt.gt(now))
            .order_by_asc(Column::CreatedAt)
            .one(self.connection)
            .await
    }

    pub async fn delete_in_tenant(&self, tenant_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
