use std::collections::BTreeSet;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, LockType, SimpleExpr};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    ExprTrait, IntoActiveModel, QueryFilter, QueryOrder, QuerySelect, QueryTrait, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::member::reader_spaces_within;
use crate::domain::stored::stored_time;
use crate::entity::space_request_relay::{ActiveModel, Column, Entity, Model};
use crate::entity::{space_person_request as request, space_task_verdict};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestRelayRepository<'a, C> {
    #[builder(default = None)]
    pub token_space: Option<Uuid>,
    pub connection: &'a C,
}

impl<C: ConnectionTrait> RequestRelayRepository<'_, C> {
    pub async fn person_page(
        &self,
        (tenant, person): (Uuid, Uuid),
        (space, agents): (Option<Uuid>, Option<&[Uuid]>),
        after: Option<(DateTimeWithTimeZone, Uuid)>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::PersonId.eq(person));
        if let Some(space) = space {
            query = query.filter(Column::SpaceId.eq(space));
        }
        if let Some(agents) = agents {
            query = query.filter(Column::AgentId.is_in(agents.iter().copied()));
        }
        if let Some((at, id)) = after {
            query = query.filter(
                Expr::tuple([Expr::col(Column::CreatedAt), Expr::col(Column::Id)])
                    .lt(Expr::tuple([Expr::val(at), Expr::val(id)])),
            );
        }
        query
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .limit(super::RESULT_BATCH as u64)
            .all(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        if models.is_empty() {
            return Ok(());
        }
        Entity::insert_many(models)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn peek(&self, request: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id)
            .filter(Column::RequestId.eq(request))
            .one(self.connection)
            .await
    }

    pub async fn latest_for_person(
        &self,
        (tenant, request): (Uuid, Uuid),
        person: Uuid,
        fallback: Option<&str>,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::RequestId.eq(request))
            .filter(Column::PersonId.eq(person))
            .filter(Column::VoidedAt.is_null());
        if let Some(operation) = fallback {
            let rank: SimpleExpr = Expr::case(Column::Operation.eq(operation), 1)
                .finally(0)
                .into();
            query = query.order_by_asc(rank);
        }
        query
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn voided_by_person(
        &self,
        (tenant, request): (Uuid, Uuid),
        person: Uuid,
    ) -> Result<bool, DbErr> {
        let row = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::RequestId.eq(request))
            .filter(Column::VoidedBy.eq(person))
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await?;
        Ok(row.is_some())
    }

    pub async fn locked(&self, request: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id).filter(Column::RequestId.eq(request));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        query.one(self.connection).await
    }

    pub async fn locked_by_id(&self, tenant: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id).filter(Column::TenantId.eq(tenant));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        query.one(self.connection).await
    }

    pub async fn by_ids(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::Id.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn voided_for_requests(
        &self,
        tenant: Uuid,
        requests: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in requests.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::RequestId.is_in(chunk.iter().copied()))
                    .filter(Column::VoidedAt.is_not_null())
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn for_reader(
        &self,
        reader: Uuid,
        targets: &[(Uuid, Uuid)],
    ) -> Result<Vec<Model>, DbErr> {
        let visible = request::Entity::find()
            .select_only()
            .column(request::Column::Id)
            .filter(
                request::Column::SpaceId
                    .in_subquery(reader_spaces_within(reader, self.token_space)),
            )
            .into_query();
        let mut rows = Vec::new();
        for chunk in targets.chunks(super::RESULT_BATCH) {
            let mut exact = Condition::any();
            for &(request, id) in chunk {
                exact = exact.add(
                    Condition::all()
                        .add(Column::RequestId.eq(request))
                        .add(Column::Id.eq(id)),
                );
            }
            rows.extend(
                Entity::find()
                    .filter(exact)
                    .filter(Column::RequestId.in_subquery(visible.clone()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn by_knowledge_pairs(&self, pairs: &[(Uuid, i64)]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in pairs.chunks(super::RESULT_BATCH) {
            let mut exact = Condition::any();
            for &(entry, version) in chunk {
                exact = exact.add(
                    Condition::all()
                        .add(Column::KnowledgeId.eq(entry))
                        .add(Column::Version.eq(version)),
                );
            }
            rows.extend(
                Entity::find()
                    .filter(Column::Operation.eq("approve_knowledge"))
                    .filter(exact)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn void(&self, row: Model, person: Uuid, now: i64) -> Result<(), DbErr> {
        let mut model = row.into_active_model();
        let at = stored_time(now)?;
        model.voided_by = Set(Some(person));
        model.voided_at = Set(Some(at));
        model.updated_at = Set(at);
        model.update(self.connection).await?;
        Ok(())
    }

    pub async fn delete_for_results(&self, result_ids: &[Uuid]) -> Result<(), DbErr> {
        let ids: Vec<_> = result_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            let verdicts = space_task_verdict::Entity::find()
                .select_only()
                .column(space_task_verdict::Column::Id)
                .filter(space_task_verdict::Column::TaskResultId.is_in(chunk.iter().copied()))
                .into_query();
            Entity::delete_many()
                .filter(Column::Id.in_subquery(verdicts))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }
}
