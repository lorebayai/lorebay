use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, LockType};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::key::ItemRef;
use crate::domain::stored::stored_id;
use crate::entity::space_member_suggestion::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MemberSuggestionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> MemberSuggestionRepository<'_, C> {
    pub async fn delete_for_task(
        &self,
        tenant: Uuid,
        space: Uuid,
        task: Uuid,
    ) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.eq(task))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn for_task(
        &self,
        tenant: Uuid,
        space: Uuid,
        task: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.eq(task))
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn addressed_for_tasks(
        &self,
        tenant: Uuid,
        space: Uuid,
        tasks: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if tasks.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.is_in(tasks.iter().copied()))
            .filter(Column::AddressedAt.is_not_null())
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn for_goal(
        &self,
        tenant: Uuid,
        space: Uuid,
        goal: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::GoalId.eq(goal))
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn lock_for_update(&self, tenant: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        query.one(self.connection).await
    }

    pub async fn by_link_token(&self, token: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::LinkToken.eq(token))
            .one(self.connection)
            .await
    }

    pub async fn space_of(&self, tenant: &str, id: &str) -> Result<Option<Uuid>, DbErr> {
        let Some((tenant, id)) = stored_id(tenant).zip(stored_id(id)) else {
            return Ok(None);
        };
        Entity::find()
            .select_only()
            .column(Column::SpaceId)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(id))
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await
    }

    pub async fn find_in_space(
        &self,
        tenant: Uuid,
        space: Uuid,
        item: ItemRef<'_>,
    ) -> Result<Option<Model>, DbErr> {
        let Some(condition) = item.condition(Column::Number, Column::Id) else {
            return Ok(None);
        };
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(condition)
            .one(self.connection)
            .await
    }

    pub async fn find_by_id(&self, tenant: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(id))
            .one(self.connection)
            .await
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn pick_up(
        &self,
        ids: &[Uuid],
        now: DateTimeWithTimeZone,
        agent: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::update_many()
            .col_expr(Column::PickedUpAt, Expr::value(now))
            .col_expr(Column::RecipientAgentId, Expr::value(agent))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::PickedUpAt.is_null())
            .filter(Column::WithdrawnAt.is_null())
            .exec_with_returning(self.connection)
            .await
    }

    pub async fn withdraw(
        &self,
        tenant: Uuid,
        id: Uuid,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::WithdrawnAt, Expr::value(now))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(id))
            .filter(Column::PickedUpAt.is_null())
            .filter(Column::WithdrawnAt.is_null())
            .exec_with_returning(self.connection)
            .await?
            .into_iter()
            .next())
    }

    pub async fn read_back(
        &self,
        tenant: Uuid,
        id: Uuid,
        line: String,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::ReadBackAt, Expr::value(now))
            .col_expr(Column::ReadBackLine, Expr::value(line))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(id))
            .filter(Column::GoalId.is_not_null())
            .filter(Column::PickedUpAt.is_not_null())
            .filter(Column::WithdrawnAt.is_null())
            .filter(Column::ReadBackAt.is_null())
            .filter(Column::AddressedAt.is_null())
            .filter(Column::DeclinedAt.is_null())
            .exec_with_returning(self.connection)
            .await?
            .into_iter()
            .next())
    }

    pub async fn address(
        &self,
        (tenant, id): (Uuid, Uuid),
        (kind, by_id, by_number): (&str, Option<Uuid>, Option<i64>),
        answering_agent: Option<Uuid>,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::AddressedAt, Expr::value(now))
            .col_expr(Column::AnsweringAgentId, Expr::value(answering_agent))
            .col_expr(Column::AddressedByKind, Expr::value(kind))
            .col_expr(Column::AddressedById, Expr::value(by_id))
            .col_expr(Column::AddressedByNumber, Expr::value(by_number))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(id))
            .filter(Column::PickedUpAt.is_not_null())
            .filter(Column::WithdrawnAt.is_null())
            .filter(Column::AddressedAt.is_null())
            .filter(Column::DeclinedAt.is_null())
            .exec_with_returning(self.connection)
            .await?
            .into_iter()
            .next())
    }

    pub async fn decline(
        &self,
        tenant: Uuid,
        id: Uuid,
        reason: String,
        answering_agent: Option<Uuid>,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::DeclinedAt, Expr::value(now))
            .col_expr(Column::DeclineReason, Expr::value(reason))
            .col_expr(Column::AnsweringAgentId, Expr::value(answering_agent))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(id))
            .filter(Column::PickedUpAt.is_not_null())
            .filter(Column::WithdrawnAt.is_null())
            .filter(Column::AddressedAt.is_null())
            .filter(Column::DeclinedAt.is_null())
            .exec_with_returning(self.connection)
            .await?
            .into_iter()
            .next())
    }

    pub async fn oldest_unread_back_for_pursuit(
        &self,
        goal: (Uuid, Uuid, Uuid),
        pursuit: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(goal.0))
            .filter(Column::SpaceId.eq(goal.1))
            .filter(Column::GoalId.eq(goal.2))
            .filter(Column::RecipientPursuitId.eq(pursuit))
            .filter(Column::PickedUpAt.is_not_null())
            .filter(Column::WithdrawnAt.is_null())
            .filter(Column::ReadBackAt.is_null())
            .filter(Column::AddressedAt.is_null())
            .filter(Column::DeclinedAt.is_null())
            .order_by_asc(Column::Number)
            .one(self.connection)
            .await
    }

    pub async fn oldest_unanswered_for_task(
        &self,
        tenant: Uuid,
        space: Uuid,
        task: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.eq(task))
            .filter(Column::PickedUpAt.is_not_null())
            .filter(Column::WithdrawnAt.is_null())
            .filter(Column::AddressedAt.is_null())
            .filter(Column::DeclinedAt.is_null())
            .order_by_asc(Column::PickedUpAt)
            .order_by_asc(Column::Number)
            .one(self.connection)
            .await
    }
}
