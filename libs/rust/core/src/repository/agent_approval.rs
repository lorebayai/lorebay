use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{NullOrdering, Order};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_agent_approval::{ActiveModel, Column, Entity, Model};
use crate::entity::space_person_request;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentApprovalRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentApprovalRepository<'_, C> {
    pub async fn in_request(&self, request: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::RequestId.eq(request))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn earliest_in_request(&self, request: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::RequestId.eq(request))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn for_requests(&self, requests: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::RequestId.is_in(requests.iter().copied()))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn for_members(&self, members: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        // Request numbers are allocated under their space lock; UUID order is not chronology.
        Ok(Entity::find()
            .filter(Column::MemberId.is_in(members.iter().copied()))
            .order_by_with_nulls(
                space_person_request::Column::Number,
                Order::Desc,
                NullOrdering::Last,
            )
            .order_by_desc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .find_also_related(space_person_request::Entity)
            .all(self.connection)
            .await?
            .into_iter()
            .map(|(row, _)| row)
            .collect())
    }

    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        Entity::insert_many(models)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn withdraw_pending(
        &self,
        members: &[Uuid],
        actor: Option<Uuid>,
        at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .set(ActiveModel {
                state: sea_orm::Set("withdrawn".into()),
                decided_by: sea_orm::Set(actor),
                decided_at: sea_orm::Set(Some(at)),
                updated_at: sea_orm::Set(at),
                ..Default::default()
            })
            .filter(Column::MemberId.is_in(members.iter().copied()))
            .filter(Column::State.eq("pending"))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_by_id(id).exec(self.connection).await?;
        Ok(())
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }
}
