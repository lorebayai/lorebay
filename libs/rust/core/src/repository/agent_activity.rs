use crate::entity::agent_activity::{ActiveModel, Column, Entity};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, LockType, OnConflict};
use sea_orm::{ConnectionTrait, EntityTrait, QuerySelect, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentActivityRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentActivityRepository<'_, C> {
    pub async fn record(
        &self,
        tenant: Uuid,
        agent: Uuid,
        at: DateTimeWithTimeZone,
    ) -> anyhow::Result<()> {
        Entity::insert(ActiveModel {
            tenant_id: Set(tenant),
            agent_id: Set(agent),
            last_called_at: Set(at),
            created_at: Set(at),
            updated_at: Set(at),
        })
        .on_conflict(
            OnConflict::columns([Column::TenantId, Column::AgentId])
                .update_columns([Column::LastCalledAt, Column::UpdatedAt])
                .action_and_where(Expr::col((Entity, Column::LastCalledAt)).lt(at))
                .to_owned(),
        )
        .exec_without_returning(self.connection)
        .await?;
        Ok(())
    }
    pub async fn last_call(
        &self,
        tenant: Uuid,
        agent: Uuid,
    ) -> anyhow::Result<Option<DateTimeWithTimeZone>> {
        let query = Entity::find_by_id((tenant, agent));
        let query = if self.connection.get_database_backend() == sea_orm::DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        };
        Ok(query
            .one(self.connection)
            .await?
            .map(|row| row.last_called_at))
    }
}
