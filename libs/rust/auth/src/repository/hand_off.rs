use chrono::{DateTime, FixedOffset};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{delete_matching_ids, expired_owner_page};
use crate::domain::stored::stored_time;
use crate::entity::hand_off::{ActiveModel, Column, Entity, Model};

pub(crate) const CONSENT_HAND_OFF_KIND: &str = "consent";
pub(crate) const STEP_UP_HAND_OFF_KIND: &str = "step_up";
pub(crate) const DELETE_ACCOUNT_HAND_OFF_DECISION: &str = "delete_account";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct HandOffRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> HandOffRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn lock_by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let query = Entity::find_by_id(id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn expired_page(
        &self,
        now: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        expired_owner_page::<Entity, Uuid>(
            self.connection,
            (Column::Id, Column::AccountId),
            Column::ExpiresAt.lte(stored_time(now)?),
            after,
            limit,
        )
        .await
    }

    pub async fn delete_expired(&self, ids: &[Uuid], now: i64) -> Result<Vec<Uuid>, DbErr> {
        delete_matching_ids::<Entity>(
            self.connection,
            Column::Id,
            ids,
            Condition::all().add(Column::ExpiresAt.lte(stored_time(now)?)),
            |row| row.id,
        )
        .await
    }

    pub async fn by_token(&self, token: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::Token.eq(token))
            .one(self.connection)
            .await
    }

    pub async fn open_hand_off(
        &self,
        (tenant, sign_in): (Uuid, Uuid),
        (agent, name, decision): (Option<Uuid>, &str, &str),
        space: Option<(Uuid, &str)>,
        now: i64,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::Kind.eq(CONSENT_HAND_OFF_KIND))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentSignInId.eq(sign_in))
            .filter(Column::Decision.eq(decision))
            .filter(Column::TakenAt.is_null())
            .filter(Column::ExpiresAt.gt(stored_time(now)?));
        query = match agent {
            Some(agent_id) => query.filter(Column::AgentId.eq(agent_id)),
            None => query.filter(Column::AgentId.is_null()),
        };
        if decision != "second_sign_in" {
            query = query.filter(Column::Name.eq(name));
        }
        query = match space {
            Some((space_id, join_code)) => query
                .filter(Column::SpaceId.eq(space_id))
                .filter(Column::JoinCode.eq(join_code)),
            None => query
                .filter(Column::SpaceId.is_null())
                .filter(Column::JoinCode.is_null()),
        };
        query.one(self.connection).await
    }
    pub async fn cancel_agent(&self, tenant: Uuid, agent: Uuid, now: i64) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::Answer, Expr::value("cancel"))
            .col_expr(Column::TakenAt, Expr::value(stored_time(now)?))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(now)?))
            .filter(Column::Kind.eq(CONSENT_HAND_OFF_KIND))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentId.eq(agent))
            .filter(Column::TakenAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn cancel_connections(&self, ids: &[Uuid], now: i64) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::Answer, Expr::value("cancel"))
            .col_expr(Column::TakenAt, Expr::value(stored_time(now)?))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(now)?))
            .filter(Column::Kind.eq(CONSENT_HAND_OFF_KIND))
            .filter(Column::AgentSignInId.is_in(ids.iter().copied()))
            .filter(Column::TakenAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn take_open_for_account(
        &self,
        account: Uuid,
        decision: &str,
        now: DateTime<FixedOffset>,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::TakenAt, Expr::value(now))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::AccountId.eq(account))
            .filter(Column::Kind.eq(STEP_UP_HAND_OFF_KIND))
            .filter(Column::Decision.eq(decision))
            .filter(Column::TakenAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_by_account(&self, account: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_tenant(&self, tenant: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
