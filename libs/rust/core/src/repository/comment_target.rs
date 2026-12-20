use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::TenantSlugRepository;
use super::comment::CommentRecordKey;
use crate::entity::space_comment_target::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CommentTargetRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> CommentTargetRepository<'_, C> {
    pub async fn lock(&self, key: CommentRecordKey) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id((key.kind.to_owned(), key.record_id))
            .filter(Column::TenantId.eq(key.tenant_id))
            .lock_exclusive()
            .one(self.connection)
            .await
    }

    pub async fn ensure(&self, row: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(row)
            .on_conflict(
                OnConflict::columns([Column::RecordKind, Column::RecordId])
                    .do_nothing()
                    .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn update(&self, key: CommentRecordKey, row: ActiveModel) -> Result<(), DbErr> {
        Entity::update_many()
            .set(row)
            .filter(Column::TenantId.eq(key.tenant_id))
            .filter(Column::RecordKind.eq(key.kind))
            .filter(Column::RecordId.eq(key.record_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_record(&self, key: CommentRecordKey) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(key.tenant_id))
            .filter(Column::RecordKind.eq(key.kind))
            .filter(Column::RecordId.eq(key.record_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_outer(&self, tenant_id: Uuid, outer_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::OuterId.eq(outer_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}

pub(crate) async fn lock_comments<C: ConnectionTrait>(
    connection: &C,
    tenant_id: Uuid,
    outer_id: Uuid,
) -> Result<(), DbErr> {
    TenantSlugRepository::builder()
        .connection(connection)
        .build()
        .lock(&format!("comments:{tenant_id}:{outer_id}"))
        .await
}
