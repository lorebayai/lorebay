use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{delete_in_tenant, delete_matching_ids, expired_owner_page};
use crate::domain::stored::stored_time;
use crate::entity::oauth_code::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OauthCodeRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> OauthCodeRepository<'_, C> {
    pub async fn by_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        let query = Entity::find().filter(Column::CodeHash.eq(hash));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn read_by_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::CodeHash.eq(hash))
            .one(self.connection)
            .await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<(), DbErr> {
        model.update(self.connection).await?;
        Ok(())
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn expired_page(
        &self,
        now: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        expired_owner_page::<Entity, Uuid>(
            self.connection,
            (Column::Id, Column::TenantId),
            Column::ExpiresAt.lte(stored_time(now)?),
            after,
            limit,
        )
        .await
    }

    pub async fn delete_expired_in_tenant(
        &self,
        tenant_id: Uuid,
        ids: &[Uuid],
        now: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        let filter = Condition::all()
            .add(Column::TenantId.eq(tenant_id))
            .add(Column::ExpiresAt.lte(stored_time(now)?));
        delete_matching_ids::<Entity>(self.connection, Column::Id, ids, filter, |row| row.id).await
    }

    pub async fn delete_in_tenant(
        &self,
        tenant_id: Uuid,
        account_id: Option<Uuid>,
    ) -> Result<(), DbErr> {
        delete_in_tenant::<Entity>(
            self.connection,
            Column::TenantId,
            Column::AccountId,
            tenant_id,
            account_id,
        )
        .await
    }

    pub async fn delete_by_agent_sign_ins(&self, sign_in_ids: &[Uuid]) -> Result<u64, DbErr> {
        if sign_in_ids.is_empty() {
            return Ok(0);
        }
        let mut deleted = 0_u64;
        for chunk in sign_in_ids.chunks(super::session::SESSION_ID_BATCH_SIZE) {
            let result = Entity::delete_many()
                .filter(Column::AgentSignInId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
            deleted = deleted.saturating_add(result.rows_affected);
        }
        Ok(deleted)
    }
}
