use std::collections::{BTreeSet, HashSet};

use sea_orm::sea_query::{LockType, OnConflict};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::stored_id;
use crate::entity::space_person::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> PersonRepository<'_, C> {
    pub async fn all(&self, tenant: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .order_by_asc(Column::Username)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn by_id(&self, tenant: &str, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        Entity::find_by_id(id)
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .one(self.connection)
            .await
    }

    pub async fn identity_matches(&self, id: &str, username: Option<&str>) -> Result<bool, DbErr> {
        let query = Entity::find()
            .filter(Column::Id.eq(stored_id(id)))
            .filter(Column::RemovedAt.is_null());
        let query = if let Some(username) = username {
            query.filter(Column::Username.eq(username))
        } else {
            query
        };
        Ok(query.one(self.connection).await?.is_some())
    }

    pub async fn active_by_username(
        &self,
        tenant: &str,
        username: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::Username.eq(username))
            .filter(Column::RemovedAt.is_null())
            .one(self.connection)
            .await
    }

    pub async fn by_username(&self, tenant: &str, username: &str) -> Result<Option<Model>, DbErr> {
        let mut people = Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::Username.eq(username))
            .order_by_desc(Column::RemovedAt.is_null())
            .limit(2)
            .all(self.connection)
            .await?;
        let unique = people.len() == 1
            || people
                .first()
                .is_some_and(|person| person.removed_at.is_none());
        Ok(unique.then(|| people.remove(0)))
    }

    pub async fn by_ids(&self, tenant: &str, ids: &[String]) -> Result<Vec<Model>, DbErr> {
        let parsed: HashSet<Uuid> = ids.iter().filter_map(|id| stored_id(id)).collect();
        if parsed.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::Id.is_in(parsed))
            .all(self.connection)
            .await
    }

    pub async fn list_active(
        &self,
        tenant: &str,
        after: Option<&str>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::RemovedAt.is_null());
        if let Some(after) = after {
            query = query.filter(Column::Username.gt(after));
        }
        query
            .order_by_asc(Column::Username)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn share_ids(&self, tenant: &str, ids: &[String]) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(
                Column::Id.is_in(
                    ids.iter()
                        .filter_map(|id| stored_id(id))
                        .collect::<BTreeSet<_>>(),
                ),
            )
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            // SHARE conflicts with removal's NO KEY UPDATE, unlike KEY SHARE.
            query = query.lock(LockType::Share);
        }
        query.all(self.connection).await
    }

    pub async fn lock_by_id(&self, tenant: &str, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        let mut query = Entity::find_by_id(id).filter(Column::TenantId.eq(stored_id(tenant)));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    pub async fn lock_active_by_id(&self, tenant: &str, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        self.lock_active(Entity::find_by_id(id).filter(Column::TenantId.eq(stored_id(tenant))))
            .await
    }

    pub async fn lock_active_by_username(
        &self,
        tenant: &str,
        username: &str,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_active(
            Entity::find()
                .filter(Column::TenantId.eq(stored_id(tenant)))
                .filter(Column::Username.eq(username)),
        )
        .await
    }

    async fn lock_active(&self, query: Select<Entity>) -> Result<Option<Model>, DbErr> {
        let mut query = query.filter(Column::RemovedAt.is_null());
        if self.connection.get_database_backend() == DbBackend::Postgres {
            // `FOR NO KEY UPDATE` serializes with removal without blocking foreign-key checks.
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<u64, DbErr> {
        Entity::insert(model)
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .exec_without_returning(self.connection)
            .await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }
}
