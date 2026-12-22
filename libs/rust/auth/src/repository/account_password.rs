use chrono::{DateTime, FixedOffset};
use lorebay_types::Secret;
use sea_orm::sea_query::{LockType, OnConflict};
use sea_orm::{ConnectionTrait, DbBackend, DbErr, EntityTrait, QuerySelect, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account_password::{ActiveModel, Column, Entity};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountPasswordRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountPasswordRepository<'_, C> {
    pub async fn hash(&self, id: Uuid) -> Result<Option<Secret<String>>, DbErr> {
        Entity::find_by_id(id)
            .select_only()
            .column(Column::PasswordHash)
            .into_tuple::<String>()
            .one(self.connection)
            .await
            .map(|row| row.map(Secret::from))
    }

    pub async fn set_at(&self, id: Uuid) -> Result<Option<DateTime<FixedOffset>>, DbErr> {
        Entity::find_by_id(id)
            .select_only()
            .column(Column::SetAt)
            .into_tuple::<DateTime<FixedOffset>>()
            .one(self.connection)
            .await
    }

    pub async fn lock(
        &self,
        id: Uuid,
    ) -> Result<Option<(Secret<String>, DateTime<FixedOffset>)>, DbErr> {
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        query
            .select_only()
            .columns([Column::PasswordHash, Column::SetAt])
            .into_tuple::<(String, DateTime<FixedOffset>)>()
            .one(self.connection)
            .await
            .map(|row| row.map(|(hash, set_at)| (Secret::from(hash), set_at)))
    }

    pub async fn upsert(
        &self,
        id: Uuid,
        hash: &Secret<String>,
        set_at: DateTime<FixedOffset>,
    ) -> Result<(), DbErr> {
        Entity::insert(ActiveModel {
            account_id: Set(id),
            password_hash: Set(hash.expose().clone()),
            set_at: Set(set_at),
        })
        .on_conflict(
            OnConflict::column(Column::AccountId)
                .update_columns([Column::PasswordHash, Column::SetAt])
                .to_owned(),
        )
        .exec_without_returning(self.connection)
        .await?;
        Ok(())
    }

    pub async fn delete_by_account(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_by_id(id).exec(self.connection).await?;
        Ok(())
    }
}
