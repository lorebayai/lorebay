use chrono::{DateTime, FixedOffset};
use sea_orm::sea_query::{Expr, ExprTrait, JoinType, LockBehavior, LockType};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, QueryTrait, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::key::ItemRef;
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::space_agent_file::{ActiveModel, Column, Entity, Model, Relation};
use crate::entity::{space, space_tenant};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentFileRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentFileRepository<'_, C> {
    pub async fn expired_store(
        &self,
        before: DateTime<FixedOffset>,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::DeclaredSize.is_not_null())
            .filter(Column::CompletedAt.is_null())
            .filter(Column::RefusedAt.is_null())
            .filter(Column::ExpiresAt.lt(before))
            .order_by_asc(Column::Id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn tenant_files(
        &self,
        tenant: Uuid,
        from: Option<&str>,
        to: Option<&str>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(tenant))
            .apply_if(from, |query, key| {
                query.filter(Column::Id.gt(stored_id(key)))
            })
            .apply_if(to, |query, key| {
                query.filter(Column::Id.lte(stored_id(key)))
            })
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn delete_ids(&self, ids: Vec<Uuid>) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::Id.is_in(ids))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn abandoned(
        &self,
        before: i64,
        after: Option<&str>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .column(space::Column::TenantId)
            .join(JoinType::InnerJoin, Relation::Space.def())
            .join(JoinType::InnerJoin, space::Relation::SpaceTenant.def())
            .filter(space_tenant::Column::DeletedAt.is_null())
            .filter(Column::CompletedAt.is_null())
            .filter(Column::RefusedAt.is_null())
            .filter(Column::DeclaredSize.is_null())
            .filter(Column::CreatedAt.lt(stored_time(before)?))
            .apply_if(after, |query, after| {
                query.filter(Column::Id.gt(stored_id(after)))
            })
            .order_by_asc(Column::Id)
            .limit(limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn delete_abandoned(&self, ids: Vec<Uuid>) -> Result<Vec<Model>, DbErr> {
        self.delete_returning(
            Expr::col(Column::Id)
                .is_in(ids)
                .and(Column::CompletedAt.is_null())
                .and(Column::RefusedAt.is_null()),
        )
        .await
    }

    pub async fn referenced_locations(&self, locations: Vec<String>) -> Result<Vec<String>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::StorageKey)
            .filter(Column::StorageKey.is_in(locations))
            .filter(Column::RefusedAt.is_null())
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn by_storage_key(&self, location: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::StorageKey.eq(location))
            .one(self.connection)
            .await
    }

    pub async fn completed_by_storage_key(&self, location: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::StorageKey.eq(location))
            .filter(Column::CompletedAt.is_not_null())
            .one(self.connection)
            .await
    }

    pub async fn completed_in_space(
        &self,
        space_id: &str,
        item: ItemRef<'_>,
    ) -> Result<Option<Model>, DbErr> {
        let Some(condition) = item.condition(Column::Number, Column::Id) else {
            return Ok(None);
        };
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space_id)))
            .filter(condition)
            .filter(Column::CompletedAt.is_not_null())
            .one(self.connection)
            .await
    }

    pub async fn by_item(
        &self,
        task_id: &str,
        item: ItemRef<'_>,
        lock: bool,
    ) -> Result<Option<Model>, DbErr> {
        let Some(condition) = item.condition(Column::Number, Column::Id) else {
            return Ok(None);
        };
        let query = Entity::find()
            .filter(Column::TaskId.eq(stored_id(task_id)))
            .filter(condition);
        let query = if lock && self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn completed(&self, task_id: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskId.eq(stored_id(task_id)))
            .filter(Column::CompletedAt.is_not_null())
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn delete_task_agent_files(&self, task_id: &str) -> Result<Vec<Model>, DbErr> {
        self.delete_returning(Column::TaskId.eq(stored_id(task_id)))
            .await
    }

    pub async fn delete_completed(
        &self,
        task_id: &str,
        item: ItemRef<'_>,
    ) -> Result<Option<Model>, DbErr> {
        let Some(condition) = item.condition(Column::Number, Column::Id) else {
            return Ok(None);
        };
        let rows = self
            .delete_returning(
                Column::TaskId
                    .eq(stored_id(task_id))
                    .and(condition)
                    .and(Column::CompletedAt.is_not_null()),
            )
            .await?;
        Ok(rows.into_iter().next())
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    /// The space of a file in the given tenant; `None` for a malformed ID or a file in another tenant.
    pub async fn space_of(&self, tenant: &str, id: &str) -> Result<Option<Uuid>, DbErr> {
        let (Some(tenant), Some(id)) = (stored_id(tenant), stored_id(id)) else {
            return Ok(None);
        };
        Entity::find_by_id(id)
            .select_only()
            .column(Column::SpaceId)
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(tenant))
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await
    }

    async fn delete_returning(&self, condition: Expr) -> Result<Vec<Model>, DbErr> {
        let mut rows = Entity::delete_many()
            .filter(condition)
            .exec_with_returning(self.connection)
            .await?;
        rows.sort_by_key(|row| row.id);
        Ok(rows)
    }
}
