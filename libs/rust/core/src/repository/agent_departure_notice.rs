use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::agent_departure_notice::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentDepartureNoticeRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentDepartureNoticeRepository<'_, C> {
    pub async fn upsert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        if models.is_empty() {
            return Ok(());
        }
        Entity::insert_many(models)
            .on_conflict(
                OnConflict::column(Column::AgentId)
                    .update_columns([
                        Column::TenantId,
                        Column::SpaceId,
                        Column::SpaceName,
                        Column::AgentName,
                        Column::SponsorName,
                        Column::Cause,
                        Column::ActorName,
                        Column::OccurredAt,
                    ])
                    .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn by_agent(&self, agent: Uuid, tenant: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(agent)
            .filter(Column::TenantId.eq(tenant))
            .one(self.connection)
            .await
    }

    pub async fn delete_by_agent(&self, agent: Uuid) -> Result<(), DbErr> {
        Entity::delete_by_id(agent).exec(self.connection).await?;
        Ok(())
    }

    pub async fn delete_for_space(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::SpaceId.eq(id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_for_tenant(&self, tenant: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
