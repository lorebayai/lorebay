use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::RESULT_BATCH;
use crate::entity::space_agent_file_report::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentFileReportRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentFileReportRepository<'_, C> {
    pub async fn insert_if_absent(
        &self,
        (tenant_id, space_id): (Uuid, Uuid),
        (file_id, person_id): (Uuid, Uuid),
        now: DateTimeWithTimeZone,
    ) -> Result<bool, DbErr> {
        let existing = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::FileId.eq(file_id))
            .filter(Column::PersonId.eq(person_id))
            .one(self.connection)
            .await?;
        if existing.is_some() {
            return Ok(false);
        }
        ActiveModel {
            id: Set(Uuid::now_v7()),
            tenant_id: Set(tenant_id),
            space_id: Set(space_id),
            file_id: Set(file_id),
            person_id: Set(person_id),
            created_at: Set(now),
        }
        .insert(self.connection)
        .await?;
        Ok(true)
    }

    pub async fn delete_one(
        &self,
        tenant_id: Uuid,
        file_id: Uuid,
        person_id: Uuid,
    ) -> Result<bool, DbErr> {
        let result = Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::FileId.eq(file_id))
            .filter(Column::PersonId.eq(person_id))
            .exec(self.connection)
            .await?;
        Ok(result.rows_affected > 0)
    }

    pub async fn clear_for_file(&self, tenant_id: Uuid, file_id: Uuid) -> Result<u64, DbErr> {
        Ok(Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::FileId.eq(file_id))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn delete_for_files(&self, tenant_id: Uuid, file_ids: &[Uuid]) -> Result<(), DbErr> {
        for chunk in file_ids.chunks(RESULT_BATCH) {
            Entity::delete_many()
                .filter(Column::TenantId.eq(tenant_id))
                .filter(Column::FileId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn for_files(&self, tenant_id: Uuid, file_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in file_ids.chunks(RESULT_BATCH) {
            let mut batch = Entity::find()
                .filter(Column::TenantId.eq(tenant_id))
                .filter(Column::FileId.is_in(chunk.iter().copied()))
                .order_by_asc(Column::CreatedAt)
                .order_by_asc(Column::Id)
                .all(self.connection)
                .await?;
            rows.append(&mut batch);
        }
        rows.sort_by(|left, right| {
            left.created_at
                .cmp(&right.created_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(rows)
    }
}
