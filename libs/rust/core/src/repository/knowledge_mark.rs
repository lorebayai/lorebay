use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_knowledge_mark as mark;
use crate::entity::space_knowledge_mark_outcome as outcome;
use crate::entity::space_request_relay as relay;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeMarkRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> KnowledgeMarkRepository<'_, C> {
    pub async fn insert_many(&self, models: Vec<mark::ActiveModel>) -> Result<(), DbErr> {
        if models.is_empty() {
            return Ok(());
        }
        mark::Entity::insert_many(models)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn for_entries(
        &self,
        tenant_id: Uuid,
        entry_ids: &[Uuid],
    ) -> Result<Vec<mark::Model>, DbErr> {
        let voided = Query::select()
            .expr(Expr::val(1))
            .from(relay::Entity)
            .and_where(Expr::col((relay::Entity, relay::Column::TenantId)).eq(tenant_id))
            .and_where(
                Expr::col((relay::Entity, relay::Column::Id))
                    .equals((mark::Entity, mark::Column::Id)),
            )
            .and_where(Expr::col((relay::Entity, relay::Column::VoidedAt)).is_not_null())
            .to_owned();
        let mut rows = Vec::new();
        for chunk in super::unique_uuids(entry_ids).chunks(super::RESULT_BATCH) {
            rows.extend(
                mark::Entity::find()
                    .filter(mark::Column::TenantId.eq(tenant_id))
                    .filter(mark::Column::KnowledgeId.is_in(chunk.iter().copied()))
                    .filter(Expr::exists(voided.clone()).not())
                    .order_by_asc(mark::Column::CreatedAt)
                    .order_by_asc(mark::Column::Id)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn by_ids(&self, tenant_id: Uuid, ids: &[Uuid]) -> Result<Vec<mark::Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in super::unique_uuids(ids).chunks(super::RESULT_BATCH) {
            rows.extend(
                mark::Entity::find()
                    .filter(mark::Column::TenantId.eq(tenant_id))
                    .filter(mark::Column::Id.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn insert_outcomes(&self, models: Vec<outcome::ActiveModel>) -> Result<(), DbErr> {
        if models.is_empty() {
            return Ok(());
        }
        outcome::Entity::insert_many(models)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn outcomes_for_run(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        run_id: Uuid,
    ) -> Result<Vec<outcome::Model>, DbErr> {
        outcome::Entity::find()
            .filter(outcome::Column::TenantId.eq(tenant_id))
            .filter(outcome::Column::SpaceId.eq(space_id))
            .filter(outcome::Column::RunId.eq(run_id))
            .order_by_asc(outcome::Column::Position)
            .all(self.connection)
            .await
    }
}
