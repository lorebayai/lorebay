use sea_orm::sea_query::{LockType, OnConflict, Query, SelectStatement};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;

use crate::domain::stored::stored_id;
use crate::entity::space_tenant::{ActiveModel, Column, Entity, Model};

pub(super) fn live_tenant_ids() -> SelectStatement {
    Query::select()
        .column(Column::Id)
        .from(Entity)
        .and_where(Column::DeletedAt.is_null())
        .to_owned()
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TenantRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TenantRepository<'_, C> {
    pub async fn by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        Entity::find_by_id(id)
            .filter(Column::DeletedAt.is_null())
            .one(self.connection)
            .await
    }

    pub async fn by_id_including_deleted(&self, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_ids(&self, ids: &[String]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().filter_map(|id| stored_id(id))))
            .filter(Column::DeletedAt.is_null())
            .all(self.connection)
            .await
    }

    pub async fn without_creator(&self) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::CreatorPersonId.is_null())
            .filter(Column::DeletedAt.is_null())
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn lock_by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        self.lock_live(id, LockType::Update).await
    }

    pub async fn lock_for_person_change(&self, id: &str) -> Result<Option<Model>, DbErr> {
        self.lock_live(id, LockType::NoKeyUpdate).await
    }

    pub async fn lock_for_write(&self, id: &str) -> Result<Option<Model>, DbErr> {
        self.lock_live(id, LockType::KeyShare).await
    }

    async fn lock_live(&self, id: &str, mode: LockType) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        let mut query = Entity::find_by_id(id).filter(Column::DeletedAt.is_null());
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(mode);
        }
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<u64, DbErr> {
        Entity::insert(model)
            .on_conflict(OnConflict::column(Column::Id).do_nothing().to_owned())
            .exec_without_returning(self.connection)
            .await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }
}
