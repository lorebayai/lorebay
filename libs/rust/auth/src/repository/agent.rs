use std::collections::HashMap;

use lorebay_core::fold_letters;
use sea_orm::sea_query::{Expr, Func, Query, SelectStatement};
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::agent_ending::AgentEnding;
use crate::domain::stored::stored_time;
use crate::entity::agent::{ActiveModel, Column, Entity, Model};
use crate::entity::{agent_sign_in as sign_in, agent_sign_in_agent as link};
use crate::repository::account_person::live_member_ids;
use crate::repository::agent_sign_in::SignInKind;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentRepository<'a, C> {
    pub connection: &'a C,
}

/// Which of a person's connected tools a read keeps.
#[derive(Clone, Copy)]
enum Tools {
    All,
    /// Those that don't post, so the person's chat carries a notice to them.
    Relaying,
}

impl<C: ConnectionTrait> AgentRepository<'_, C> {
    pub async fn connected_for(
        &self,
        tenant: Uuid,
        person: Uuid,
        now: i64,
    ) -> Result<Vec<Model>, DbErr> {
        self.connected_with(tenant, person, now, Tools::All).await
    }

    /// Lists the sponsor's non-refused, non-disconnected agents with a live tool sign-in.
    pub async fn connected_tools_for(
        &self,
        tenant: Uuid,
        person: Uuid,
        now: i64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut connections = live_connections(tenant);
        connections
            .and_where(sign_in::Column::Kind.eq(SignInKind::Tool.to_value()))
            .and_where(sign_in::Column::RefreshExpiresAt.gt(stored_time(now)?));
        connected_agents(tenant, connections)
            .filter(Column::SponsorPersonId.eq(person))
            .filter(Column::RefusalCode.is_null())
            .order_by_asc(Column::NameKey)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn relaying_for(
        &self,
        tenant: Uuid,
        person: Uuid,
        now: i64,
    ) -> Result<Vec<Model>, DbErr> {
        self.connected_with(tenant, person, now, Tools::Relaying)
            .await
    }

    pub async fn count_live_in_tenant(&self, tenant: Uuid, now: i64) -> Result<u64, DbErr> {
        let mut connections = live_connections(tenant);
        connections.and_where(sign_in::Column::RefreshExpiresAt.gt(stored_time(now)?));
        connected_agents(tenant, connections)
            .filter(Column::SponsorPersonId.in_subquery(live_member_ids(tenant)))
            .count(self.connection)
            .await
    }

    async fn connected_with(
        &self,
        tenant: Uuid,
        person: Uuid,
        now: i64,
        tools: Tools,
    ) -> Result<Vec<Model>, DbErr> {
        let mut connections = live_connections(tenant);
        connections
            .and_where(sign_in::Column::Kind.eq(SignInKind::Tool.to_value()))
            .and_where(sign_in::Column::RefreshExpiresAt.gt(stored_time(now)?));
        if matches!(tools, Tools::Relaying) {
            connections.and_where(sign_in::Column::Posts.eq(false));
        }
        connected_agents(tenant, connections)
            .filter(Column::SponsorPersonId.eq(person))
            .all(self.connection)
            .await
    }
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
        // Postgres can't bind a NUL, so no stored name holds one.
        if name_key.contains('\0') {
            return Ok(None);
        }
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
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn by_ids_by_name(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = self.by_ids(tenant, ids).await?;
        rows.sort_by_cached_key(|row| (fold_letters(&row.name), row.id));
        Ok(rows)
    }

    pub async fn names_by_ids(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, String)>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::Name])
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await
    }

    /// Each agent's `(id, sponsor_person_id)`.
    pub async fn sponsors_by_ids(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::SponsorPersonId])
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn sponsored_counts(
        &self,
        tenant: Uuid,
        sponsors: &[Uuid],
    ) -> Result<HashMap<Uuid, u64>, DbErr> {
        if sponsors.is_empty() {
            return Ok(HashMap::new());
        }
        let rows = Entity::find()
            .select_only()
            .column(Column::SponsorPersonId)
            .column_as(Expr::from(Func::count(Expr::col(Column::Id))), "count")
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SponsorPersonId.is_in(sponsors.iter().copied()))
            .filter(Column::DisconnectedAt.is_null())
            .group_by(Column::SponsorPersonId)
            .into_tuple::<(Uuid, i64)>()
            .all(self.connection)
            .await?;
        rows.into_iter()
            .map(|(sponsor, count)| {
                u64::try_from(count)
                    .map(|count| (sponsor, count))
                    .map_err(|error| DbErr::Custom(error.to_string()))
            })
            .collect()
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

fn live_connections(tenant: Uuid) -> SelectStatement {
    Query::select()
        .column(sign_in::Column::Id)
        .from(sign_in::Entity)
        .and_where(sign_in::Column::TenantId.eq(tenant))
        .and_where(sign_in::Column::EndedAt.is_null())
        // A waiting run holds no credential, so it connects no agent.
        .and_where(sign_in::Column::RefreshTokenHash.is_not_null())
        .to_owned()
}

fn connected_agents(tenant: Uuid, connections: SelectStatement) -> Select<Entity> {
    let agents = Query::select()
        .column(link::Column::AgentId)
        .from(link::Entity)
        .and_where(link::Column::TenantId.eq(tenant))
        .and_where(link::Column::EndedAt.is_null())
        .and_where(link::Column::AgentSignInId.in_subquery(connections))
        .to_owned();
    Entity::find()
        .filter(Column::TenantId.eq(tenant))
        .filter(Column::DisconnectedAt.is_null())
        .filter(Column::Id.in_subquery(agents))
}
