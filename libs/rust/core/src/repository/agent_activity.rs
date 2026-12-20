use std::collections::{BTreeSet, HashMap};

use crate::entity::agent_activity::{ActiveModel, Column, Entity};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, LockType, OnConflict};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter, QuerySelect, Set,
};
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
        self.read_last_call(tenant, agent, None).await
    }

    pub async fn last_calls(
        &self,
        tenant: Uuid,
        agents: BTreeSet<Uuid>,
    ) -> Result<HashMap<Uuid, DateTimeWithTimeZone>, DbErr> {
        if agents.is_empty() {
            return Ok(HashMap::new());
        }
        Entity::find()
            .select_only()
            .columns([Column::AgentId, Column::LastCalledAt])
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentId.is_in(agents))
            .into_tuple()
            .all(self.connection)
            .await
            .map(|rows| rows.into_iter().collect())
    }

    pub async fn lock_last_call(
        &self,
        tenant: Uuid,
        agent: Uuid,
    ) -> anyhow::Result<Option<DateTimeWithTimeZone>> {
        self.read_last_call(tenant, agent, Some(LockType::NoKeyUpdate))
            .await
    }

    async fn read_last_call(
        &self,
        tenant: Uuid,
        agent: Uuid,
        lock: Option<LockType>,
    ) -> anyhow::Result<Option<DateTimeWithTimeZone>> {
        let mut query = Entity::find_by_id((tenant, agent));
        if let Some(mode) = lock
            && self.connection.get_database_backend() == DbBackend::Postgres
        {
            query = query.lock(mode);
        }
        Ok(query
            .one(self.connection)
            .await?
            .map(|row| row.last_called_at))
    }
}
