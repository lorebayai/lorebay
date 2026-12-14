use sea_orm::ActiveValue::{Set, Unchanged};
use sea_orm::sea_query::{LockType, Query, SelectStatement};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account_person::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountPersonRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountPersonRepository<'_, C> {
    pub async fn in_tenant(&self, tenant_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .all(self.connection)
            .await
    }

    pub async fn by_account_and_tenant(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id((account_id, tenant_id))
            .one(self.connection)
            .await
    }

    pub async fn by_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .all(self.connection)
            .await
    }

    pub async fn by_person(
        &self,
        tenant_id: Uuid,
        person_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::PersonId.eq(person_id))
            .one(self.connection)
            .await
    }

    pub async fn lock_share(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_link(account_id, tenant_id, LockType::Share).await
    }

    pub async fn lock_no_key_update(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_link(account_id, tenant_id, LockType::NoKeyUpdate)
            .await
    }

    pub async fn lock_for_removal(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_link(account_id, tenant_id, LockType::Update)
            .await
    }

    pub async fn set_role(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
        role: &str,
    ) -> Result<Model, DbErr> {
        ActiveModel {
            account_id: Unchanged(account_id),
            tenant_id: Unchanged(tenant_id),
            role: Set(Some(role.to_owned())),
            ..Default::default()
        }
        .update(self.connection)
        .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn delete_by_account(&self, account_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    async fn lock_link(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
        mode: LockType,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id((account_id, tenant_id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(mode);
        }
        query.one(self.connection).await
    }
}

pub(crate) fn tenant_roles_select(tenant_id: Uuid) -> SelectStatement {
    Query::select()
        .column(Column::PersonId)
        .column(Column::Role)
        .from(Entity)
        .and_where(Column::TenantId.eq(tenant_id))
        .to_owned()
}
