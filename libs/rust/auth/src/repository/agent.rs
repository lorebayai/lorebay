use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::agent_ending::AgentEnding;
use crate::domain::stored::stored_time;
use crate::entity::agent::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn by_name(
        &self,
        tenant: Uuid,
        sponsor: Uuid,
        name_key: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SponsorPersonId.eq(sponsor))
            .filter(Column::NameKey.eq(name_key))
            .one(self.connection)
            .await
    }
    pub async fn in_sponsor(&self, tenant: Uuid, sponsor: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SponsorPersonId.eq(sponsor))
            .order_by_asc(Column::NameKey)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }
    pub async fn in_tenant(&self, tenant: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .order_by_asc(Column::NameKey)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }
    pub async fn by_ids(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.query_by_ids(tenant, ids, false).await
    }

    pub async fn by_ids_by_name(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.query_by_ids(tenant, ids, true).await
    }

    async fn query_by_ids(
        &self,
        tenant: Uuid,
        ids: &[Uuid],
        by_name: bool,
    ) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids.iter().copied()));
        if by_name {
            query = query.order_by_asc(Column::NameKey);
        }
        query.order_by_asc(Column::Id).all(self.connection).await
    }
    pub async fn disconnect_in_tenant(
        &self,
        tenant: Uuid,
        account: Option<Uuid>,
        ending: &AgentEnding,
    ) -> Result<Vec<Model>, DbErr> {
        let at = stored_time(ending.at)?;
        let mut query = Entity::update_many()
            .col_expr(Column::UpdatedAt, Expr::value(at))
            .col_expr(Column::DisconnectedAt, Expr::value(at))
            .col_expr(Column::DisconnectedBy, Expr::value(ending.actor))
            .col_expr(Column::DisconnectCause, Expr::value(ending.reason.as_str()))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::DisconnectedAt.is_null());
        if let Some(account) = account {
            query = query.filter(Column::AccountId.eq(account));
        }
        query.exec_with_returning(self.connection).await
    }

    pub async fn delete_tenant(&self, tenant: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
