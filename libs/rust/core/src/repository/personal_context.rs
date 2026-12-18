use sea_orm::sea_query::{LockType, OnConflict};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, TryInsertResult,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::{space_personal_context as doc, space_personal_context_proposal as proposal};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonalContextRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> PersonalContextRepository<'_, C> {
    /// Reads the saved document strictly scoped to `(tenant_id, space_id, person_id, context_owner, revision)`.
    pub async fn doc_for_revision(
        &self,
        (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
        (context_owner, revision): (Uuid, Uuid),
    ) -> Result<Option<doc::Model>, DbErr> {
        doc::Entity::find()
            .filter(doc::Column::TenantId.eq(tenant_id))
            .filter(doc::Column::SpaceId.eq(space_id))
            .filter(doc::Column::PersonId.eq(person_id))
            .filter(doc::Column::ContextOwner.eq(context_owner))
            .filter(doc::Column::Revision.eq(revision))
            .one(self.connection)
            .await
    }

    /// Locks the person's document row (`FOR UPDATE`) in `(tenant_id, space_id, person_id)` before upsert or deletion.
    pub async fn lock_doc_by_person(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        person_id: Uuid,
    ) -> Result<Option<doc::Model>, DbErr> {
        let mut query = doc::Entity::find()
            .filter(doc::Column::TenantId.eq(tenant_id))
            .filter(doc::Column::SpaceId.eq(space_id))
            .filter(doc::Column::PersonId.eq(person_id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        query.one(self.connection).await
    }

    /// Atomically inserts or replaces every non-key column on `(tenant_id, space_id, person_id)` conflict.
    pub async fn upsert_doc(&self, model: doc::ActiveModel) -> Result<(), DbErr> {
        doc::Entity::insert(model)
            .on_conflict(
                OnConflict::columns([
                    doc::Column::TenantId,
                    doc::Column::SpaceId,
                    doc::Column::PersonId,
                ])
                .update_columns([
                    doc::Column::Id,
                    doc::Column::ContextOwner,
                    doc::Column::Revision,
                    doc::Column::Text,
                    doc::Column::WriterAgentId,
                    doc::Column::ApprovedByPersonId,
                    doc::Column::CreatedAt,
                    doc::Column::UpdatedAt,
                ])
                .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_doc_for_revision(
        &self,
        (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
        (context_owner, revision): (Uuid, Uuid),
    ) -> Result<(), DbErr> {
        doc::Entity::delete_many()
            .filter(doc::Column::TenantId.eq(tenant_id))
            .filter(doc::Column::SpaceId.eq(space_id))
            .filter(doc::Column::PersonId.eq(person_id))
            .filter(doc::Column::ContextOwner.eq(context_owner))
            .filter(doc::Column::Revision.eq(revision))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    /// Locks proposal rows for `(tenant_id, space_id, person_id)` in ID order (`FOR UPDATE`).
    pub async fn lock_proposals_for_person(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        person_id: Uuid,
    ) -> Result<Vec<proposal::Model>, DbErr> {
        let mut query = proposal::Entity::find()
            .filter(proposal::Column::TenantId.eq(tenant_id))
            .filter(proposal::Column::SpaceId.eq(space_id))
            .filter(proposal::Column::PersonId.eq(person_id))
            .order_by_asc(proposal::Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        query.all(self.connection).await
    }

    /// Lists pending proposals for one active membership `(context_owner, revision)` in creation order.
    pub async fn proposals_for_revision(
        &self,
        (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
        (context_owner, revision): (Uuid, Uuid),
    ) -> Result<Vec<proposal::Model>, DbErr> {
        proposal::Entity::find()
            .filter(proposal::Column::TenantId.eq(tenant_id))
            .filter(proposal::Column::SpaceId.eq(space_id))
            .filter(proposal::Column::PersonId.eq(person_id))
            .filter(proposal::Column::ContextOwner.eq(context_owner))
            .filter(proposal::Column::Revision.eq(revision))
            .order_by_asc(proposal::Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn insert_proposal(&self, model: proposal::ActiveModel) -> Result<bool, DbErr> {
        let result = proposal::Entity::insert(model)
            .on_conflict(
                OnConflict::columns([
                    proposal::Column::TenantId,
                    proposal::Column::SpaceId,
                    proposal::Column::PersonId,
                    proposal::Column::Revision,
                ])
                .do_nothing()
                .to_owned(),
            )
            .try_insert()
            .exec(self.connection)
            .await?;
        Ok(matches!(result, TryInsertResult::Inserted(_)))
    }

    pub async fn delete_proposals_for_revision(
        &self,
        (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
        (context_owner, revision): (Uuid, Uuid),
    ) -> Result<(), DbErr> {
        proposal::Entity::delete_many()
            .filter(proposal::Column::TenantId.eq(tenant_id))
            .filter(proposal::Column::SpaceId.eq(space_id))
            .filter(proposal::Column::PersonId.eq(person_id))
            .filter(proposal::Column::ContextOwner.eq(context_owner))
            .filter(proposal::Column::Revision.eq(revision))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
