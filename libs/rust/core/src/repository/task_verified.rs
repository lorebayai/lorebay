use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::{
    space_task_result as result, space_task_verified_item as item,
    space_task_verified_outcome as outcome,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskVerifiedRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TaskVerifiedRepository<'_, C> {
    pub async fn insert_items(&self, models: Vec<item::ActiveModel>) -> Result<(), DbErr> {
        if models.is_empty() {
            return Ok(());
        }
        item::Entity::insert_many(models)
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn insert_outcome(
        &self,
        model: outcome::ActiveModel,
    ) -> Result<outcome::Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn items_for_results(&self, result_ids: &[Uuid]) -> Result<Vec<item::Model>, DbErr> {
        if result_ids.is_empty() {
            return Ok(Vec::new());
        }
        item::Entity::find()
            .filter(item::Column::TaskResultId.is_in(result_ids.iter().copied()))
            .order_by_asc(item::Column::TaskResultId)
            .order_by_asc(item::Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn item_by_id(&self, id: Uuid) -> Result<Option<item::Model>, DbErr> {
        item::Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn outcomes_for_items(
        &self,
        item_ids: &[Uuid],
    ) -> Result<Vec<outcome::Model>, DbErr> {
        if item_ids.is_empty() {
            return Ok(Vec::new());
        }
        outcome::Entity::find()
            .filter(outcome::Column::VerifiedItemId.is_in(item_ids.iter().copied()))
            .order_by_asc(outcome::Column::VerifiedItemId)
            .order_by_asc(outcome::Column::Sequence)
            .all(self.connection)
            .await
    }

    pub async fn delete_for_task(&self, task_id: Uuid) -> Result<(), DbErr> {
        let result_ids: Vec<Uuid> = result::Entity::find()
            .select_only()
            .column(result::Column::Id)
            .filter(result::Column::TaskId.eq(task_id))
            .into_tuple()
            .all(self.connection)
            .await?;
        if result_ids.is_empty() {
            return Ok(());
        }
        let item_ids: Vec<Uuid> = item::Entity::find()
            .select_only()
            .column(item::Column::Id)
            .filter(item::Column::TaskResultId.is_in(result_ids.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await?;
        if !item_ids.is_empty() {
            outcome::Entity::delete_many()
                .filter(outcome::Column::VerifiedItemId.is_in(item_ids))
                .exec(self.connection)
                .await?;
        }
        item::Entity::delete_many()
            .filter(item::Column::TaskResultId.is_in(result_ids))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
