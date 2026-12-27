use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, IntoActiveModel,
    QueryFilter,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::stored_time;
use crate::entity::account_link::{Column, Entity, Model};

use super::{delete_matching_ids, expired_owner_page};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountLinkRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountLinkRepository<'_, C> {
    pub async fn by_hash(&self, purpose: &str, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::Purpose.eq(purpose))
            .filter(Column::CodeHash.eq(hash))
            .one(self.connection)
            .await
    }

    pub async fn by_sign_up_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::SignUpHash.eq(hash))
            .one(self.connection)
            .await
    }

    pub async fn by_accounts(&self, accounts: &[Uuid], purpose: &str) -> Result<Vec<Model>, DbErr> {
        if accounts.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::AccountId.is_in(accounts.iter().copied()))
            .filter(Column::Purpose.eq(purpose))
            .all(self.connection)
            .await
    }

    pub async fn expired_page(
        &self,
        now: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        expired_owner_page::<Entity, Uuid>(
            self.connection,
            (Column::AccountId, Column::AccountId),
            Condition::all().add(Column::ExpiresAt.lte(stored_time(now)?)),
            after,
            limit,
        )
        .await
    }

    pub async fn delete_expired(&self, account: Uuid, now: i64) -> Result<Vec<Uuid>, DbErr> {
        delete_matching_ids::<Entity>(
            self.connection,
            Column::AccountId,
            &[account],
            Condition::all().add(Column::ExpiresAt.lte(stored_time(now)?)),
            |row| row.account_id,
        )
        .await
    }

    pub async fn replace(&self, model: Model) -> Result<(), DbErr> {
        self.end(model.account_id, &[&model.purpose]).await?;
        model.into_active_model().insert(self.connection).await?;
        Ok(())
    }

    pub async fn take(&self, model: &Model, now: DateTimeWithTimeZone) -> Result<bool, DbErr> {
        let Some(code_hash) = model.code_hash.as_deref() else {
            return Ok(false);
        };
        Ok(Entity::delete_many()
            .filter(Column::AccountId.eq(model.account_id))
            .filter(Column::Purpose.eq(&model.purpose))
            .filter(Column::CodeHash.eq(code_hash))
            .filter(Column::ExpiresAt.gt(now))
            .exec(self.connection)
            .await?
            .rows_affected
            == 1)
    }

    pub async fn end(&self, account: Uuid, purposes: &[&str]) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account))
            .filter(Column::Purpose.is_in(purposes.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
