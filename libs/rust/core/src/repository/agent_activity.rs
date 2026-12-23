use std::collections::{BTreeSet, HashMap};

use crate::entity::agent_activity::{ActiveModel, Column, Entity, Model};
use lorebay_database::one_unless_held;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{LockType, OnConflict};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, IntoActiveModel,
    QueryFilter, QuerySelect, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentActivityRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentActivityRepository<'_, C> {
    /// Adds the agent's first row; a row another call added first stays.
    pub async fn insert_if_absent(
        &self,
        tenant: Uuid,
        agent: Uuid,
        at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::insert(ActiveModel {
            tenant_id: Set(tenant),
            agent_id: Set(agent),
            last_called_at: Set(at),
            created_at: Set(at),
            updated_at: Set(at),
        })
        .on_conflict(
            OnConflict::columns([Column::TenantId, Column::AgentId])
                .do_nothing()
                .to_owned(),
        )
        .exec_without_returning(self.connection)
        .await?;
        Ok(())
    }

    /// The agent's row, locked for a write; none when there is none or another write holds it.
    pub async fn lock_unless_held(
        &self,
        tenant: Uuid,
        agent: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        one_unless_held(self.connection, Entity::find_by_id((tenant, agent))).await
    }

    pub async fn set_last_call(&self, row: Model, at: DateTimeWithTimeZone) -> Result<(), DbErr> {
        let mut active = row.into_active_model();
        active.last_called_at = Set(at);
        active.updated_at = Set(at);
        active.update(self.connection).await?;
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
