use std::collections::BTreeSet;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, LockType, OnConflict, Query, SelectStatement};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    IntoActiveModel, QueryFilter, QueryOrder, QuerySelect, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::agent_arrival::{ActiveModel, Column, Entity, Model};
use crate::entity::{
    agent_arrival_ack, agent_arrival_counter, space, space_agent_approval, space_person_request,
    space_task,
};

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AckSessionKey<'a> {
    pub tenant_id: Uuid,
    pub agent_id: Uuid,
    pub sign_in_id: Uuid,
    pub session_key: &'a str,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentArrivalRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentArrivalRepository<'_, C> {
    pub async fn allocate_seq(&self, tenant_id: Uuid, count: i64) -> Result<i64, DbErr> {
        if count <= 0 {
            return Ok(0);
        }
        agent_arrival_counter::Entity::insert(agent_arrival_counter::ActiveModel {
            tenant_id: Set(tenant_id),
            last_seq: Set(0),
        })
        .on_conflict(
            OnConflict::column(agent_arrival_counter::Column::TenantId)
                .do_nothing()
                .to_owned(),
        )
        .exec_without_returning(self.connection)
        .await?;
        let mut query = agent_arrival_counter::Entity::find_by_id(tenant_id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        let counter = query
            .one(self.connection)
            .await?
            .ok_or_else(|| DbErr::RecordNotFound("Arrival sequence counter is missing".into()))?;
        let start = counter
            .last_seq
            .checked_add(1)
            .ok_or_else(|| DbErr::Custom("Arrival sequence overflow".into()))?;
        let next = counter
            .last_seq
            .checked_add(count)
            .ok_or_else(|| DbErr::Custom("Arrival sequence overflow".into()))?;
        let mut active = counter.into_active_model();
        active.last_seq = Set(next);
        active.update(self.connection).await?;
        Ok(start)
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

    pub async fn lock_and_ack_unacked_for_tasks(
        &self,
        targets: &[(Uuid, Uuid, Uuid)],
    ) -> Result<Vec<Model>, DbErr> {
        if targets.is_empty() {
            return Ok(Vec::new());
        }
        let mut scope = Condition::any();
        for &(tenant_id, agent_id, task_id) in targets {
            scope = scope.add(
                Condition::all()
                    .add(Column::TenantId.eq(tenant_id))
                    .add(Column::AgentId.eq(agent_id))
                    .add(Column::TaskId.eq(task_id)),
            );
        }
        let mut query = Entity::find()
            .filter(scope)
            .filter(Column::Acknowledged.eq(false))
            .order_by_asc(Column::Seq);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        let rows = query.all(self.connection).await?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let old_ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        Entity::update_many()
            .col_expr(Column::Acknowledged, Expr::value(true))
            .filter(Column::Id.is_in(old_ids))
            .exec(self.connection)
            .await?;
        Ok(rows)
    }

    pub async fn mark_acknowledged_for_session(
        &self,
        tenant_id: Uuid,
        agent_id: Uuid,
        (sign_in_id, session_key): (Uuid, &str),
        max_seq: i64,
    ) -> Result<(), DbErr> {
        let mut query = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::AgentId.eq(agent_id))
            .filter(Column::Acknowledged.eq(false))
            .filter(Column::Seq.lte(max_seq))
            .filter(session_arrival_scope(
                tenant_id,
                agent_id,
                sign_in_id,
                session_key,
            ))
            .order_by_asc(Column::Seq);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        let ids: Vec<Uuid> = query.into_tuple().all(self.connection).await?;
        if ids.is_empty() {
            return Ok(());
        }
        Entity::update_many()
            .col_expr(Column::Acknowledged, Expr::value(true))
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::Id.is_in(ids))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn max_seq(&self, tenant_id: Uuid) -> Result<i64, DbErr> {
        Ok(Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .select_only()
            .column_as(Column::Seq.max(), "max_seq")
            .into_tuple::<Option<i64>>()
            .one(self.connection)
            .await?
            .flatten()
            .unwrap_or(0))
    }

    pub async fn min_unacked_seq_for_session(
        &self,
        tenant_id: Uuid,
        agent_id: Uuid,
        (sign_in_id, session_key): (Uuid, &str),
    ) -> Result<Option<i64>, DbErr> {
        Ok(Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::AgentId.eq(agent_id))
            .filter(Column::Acknowledged.eq(false))
            .filter(session_arrival_scope(
                tenant_id,
                agent_id,
                sign_in_id,
                session_key,
            ))
            .select_only()
            .column_as(Column::Seq.min(), "min_seq")
            .into_tuple::<Option<i64>>()
            .one(self.connection)
            .await?
            .flatten())
    }

    pub async fn list_after(
        &self,
        tenant_id: Uuid,
        agent_id: Uuid,
        person_id: Uuid,
        (seen_seq, request_floor_seq): (i64, i64),
    ) -> Result<Vec<Model>, DbErr> {
        let request_floor = Ord::max(seen_seq, request_floor_seq);
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::Acknowledged.eq(false))
            .filter(
                Condition::any()
                    .add(
                        Condition::all()
                            .add(Column::AgentId.eq(agent_id))
                            .add(Column::Seq.gt(seen_seq)),
                    )
                    .add(
                        Condition::all()
                            .add(Column::AgentId.is_null())
                            .add(Column::PersonId.eq(person_id))
                            .add(Column::Kind.eq("request"))
                            .add(Column::Seq.gt(request_floor)),
                    ),
            )
            .order_by_asc(Column::Seq)
            .all(self.connection)
            .await
    }

    pub async fn by_id_in_tenant(
        &self,
        tenant_id: Uuid,
        id: Uuid,
        agent_id: Uuid,
        person_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id)
            .filter(Column::TenantId.eq(tenant_id))
            .filter(
                Condition::any().add(Column::AgentId.eq(agent_id)).add(
                    Condition::all()
                        .add(Column::AgentId.is_null())
                        .add(Column::PersonId.eq(person_id))
                        .add(Column::Kind.eq("request")),
                ),
            )
            .one(self.connection)
            .await
    }

    pub async fn ensure_and_lock_ack(
        &self,
        key: AckSessionKey<'_>,
        now: DateTimeWithTimeZone,
    ) -> Result<agent_arrival_ack::Model, DbErr> {
        self.ensure_and_lock_ack_at(key, None, now).await
    }

    pub async fn ensure_and_lock_ack_at(
        &self,
        key: AckSessionKey<'_>,
        floor_seq: Option<i64>,
        now: DateTimeWithTimeZone,
    ) -> Result<agent_arrival_ack::Model, DbErr> {
        if let Some(existing) = self.lock_ack(key).await? {
            return Ok(existing);
        }
        let floor = match floor_seq {
            Some(floor) => floor,
            None => self.max_seq(key.tenant_id).await?,
        };
        self.insert_initial_ack(key, floor, now).await
    }

    pub async fn upsert_request_floor(
        &self,
        key: AckSessionKey<'_>,
        floor_seq: i64,
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        let existing = self
            .ensure_and_lock_ack_at(key, Some(floor_seq), now)
            .await?;
        if floor_seq > existing.request_floor_seq {
            let mut active = existing.into_active_model();
            active.request_floor_seq = Set(floor_seq);
            active.updated_at = Set(now);
            active.update(self.connection).await?;
        }
        Ok(())
    }

    async fn insert_initial_ack(
        &self,
        key: AckSessionKey<'_>,
        floor_seq: i64,
        now: DateTimeWithTimeZone,
    ) -> Result<agent_arrival_ack::Model, DbErr> {
        let min_session = self
            .min_unacked_seq_for_session(
                key.tenant_id,
                key.agent_id,
                (key.sign_in_id, key.session_key),
            )
            .await?;
        let initial_seen =
            min_session.map_or(floor_seq, |seq| Ord::min(seq.saturating_sub(1), floor_seq));
        self.insert_ack_if_absent(key, (initial_seen, floor_seq), now)
            .await?;
        self.lock_ack(key)
            .await?
            .ok_or_else(|| DbErr::RecordNotFound("Arrival ack row is missing".into()))
    }

    pub async fn advance_ack(
        &self,
        ack: agent_arrival_ack::Model,
        new_seen_seq: i64,
        now: DateTimeWithTimeZone,
    ) -> Result<agent_arrival_ack::Model, DbErr> {
        if new_seen_seq <= ack.seen_seq {
            return Ok(ack);
        }
        let mut active = ack.into_active_model();
        active.seen_seq = Set(new_seen_seq);
        active.updated_at = Set(now);
        active.update(self.connection).await
    }

    pub async fn lock_for_task_and_requests(
        &self,
        tenant_id: Uuid,
        task_id: Uuid,
        request_ids: &[Uuid],
    ) -> Result<(), DbErr> {
        let ids = unique_ids(request_ids);
        let scope = if ids.is_empty() {
            Condition::all().add(Column::TaskId.eq(task_id))
        } else {
            Condition::any()
                .add(Column::TaskId.eq(task_id))
                .add(Column::RequestId.is_in(ids))
        };
        self.lock_matching(tenant_id, scope).await
    }

    pub async fn clear_or_delete_for_task(
        &self,
        tenant_id: Uuid,
        task_id: Uuid,
    ) -> Result<(), DbErr> {
        self.lock_matching(tenant_id, Condition::all().add(Column::TaskId.eq(task_id)))
            .await?;
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::TaskId.eq(task_id))
            .filter(Column::RequestId.is_null())
            .exec(self.connection)
            .await?;
        Entity::update_many()
            .col_expr(Column::TaskId, Expr::value(Option::<Uuid>::None))
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::TaskId.eq(task_id))
            .filter(Column::RequestId.is_not_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_for_requests(
        &self,
        tenant_id: Uuid,
        request_ids: &[Uuid],
    ) -> Result<(), DbErr> {
        let ids = unique_ids(request_ids);
        if ids.is_empty() {
            return Ok(());
        }
        self.lock_matching(
            tenant_id,
            Condition::all().add(Column::RequestId.is_in(ids.clone())),
        )
        .await?;
        for chunk in ids.chunks(500) {
            Entity::delete_many()
                .filter(Column::TenantId.eq(tenant_id))
                .filter(Column::RequestId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    async fn lock_matching(&self, tenant_id: Uuid, scope: Condition) -> Result<(), DbErr> {
        if self.connection.get_database_backend() != DbBackend::Postgres {
            return Ok(());
        }
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant_id))
            .filter(scope)
            .order_by_asc(Column::Seq)
            .lock(LockType::Update)
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_for_tenant(&self, tenant_id: Uuid) -> Result<(), DbErr> {
        agent_arrival_ack::Entity::delete_many()
            .filter(agent_arrival_ack::Column::TenantId.eq(tenant_id))
            .exec(self.connection)
            .await?;
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .exec(self.connection)
            .await?;
        agent_arrival_counter::Entity::delete_many()
            .filter(agent_arrival_counter::Column::TenantId.eq(tenant_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    async fn lock_ack(
        &self,
        key: AckSessionKey<'_>,
    ) -> Result<Option<agent_arrival_ack::Model>, DbErr> {
        let mut query = agent_arrival_ack::Entity::find()
            .filter(agent_arrival_ack::Column::TenantId.eq(key.tenant_id))
            .filter(agent_arrival_ack::Column::AgentId.eq(key.agent_id))
            .filter(agent_arrival_ack::Column::SignInId.eq(key.sign_in_id))
            .filter(agent_arrival_ack::Column::SessionKey.eq(key.session_key));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        query.one(self.connection).await
    }

    async fn insert_ack_if_absent(
        &self,
        key: AckSessionKey<'_>,
        (seen_seq, request_floor_seq): (i64, i64),
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        agent_arrival_ack::Entity::insert(agent_arrival_ack::ActiveModel {
            id: Set(Uuid::now_v7()),
            tenant_id: Set(key.tenant_id),
            agent_id: Set(key.agent_id),
            sign_in_id: Set(key.sign_in_id),
            session_key: Set(key.session_key.to_owned()),
            seen_seq: Set(seen_seq),
            request_floor_seq: Set(request_floor_seq),
            updated_at: Set(now),
            created_at: Set(now),
        })
        .on_conflict(
            OnConflict::columns([
                agent_arrival_ack::Column::TenantId,
                agent_arrival_ack::Column::AgentId,
                agent_arrival_ack::Column::SignInId,
                agent_arrival_ack::Column::SessionKey,
            ])
            .do_nothing()
            .to_owned(),
        )
        .exec_without_returning(self.connection)
        .await?;
        Ok(())
    }
}

fn unique_ids(ids: &[Uuid]) -> Vec<Uuid> {
    ids.iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn session_arrival_scope(
    tenant_id: Uuid,
    agent_id: Uuid,
    sign_in_id: Uuid,
    session_key: &str,
) -> Condition {
    Condition::any()
        .add(
            Condition::all()
                .add(Column::TaskId.is_not_null())
                .add(Column::TaskId.in_subquery(held_tasks_subquery(
                    tenant_id,
                    agent_id,
                    sign_in_id,
                    session_key,
                ))),
        )
        .add(
            Condition::all()
                .add(Column::TargetSignInId.eq(sign_in_id))
                .add(Column::TargetSessionKey.eq(session_key)),
        )
        .add(
            Condition::all()
                .add(Column::Kind.eq("answer"))
                .add(Column::RequestId.is_not_null())
                .add(Column::RequestId.in_subquery(join_answer_requests_subquery(tenant_id))),
        )
}

fn join_answer_requests_subquery(tenant_id: Uuid) -> SelectStatement {
    Query::select()
        .column(space_person_request::Column::Id)
        .from(space_person_request::Entity)
        .and_where(space_person_request::Column::TenantId.eq(tenant_id))
        .cond_where(
            Condition::any()
                .add(space_person_request::Column::Kind.eq("agent_join"))
                .add(
                    space_person_request::Column::Id.in_subquery(
                        Query::select()
                            .column(space_agent_approval::Column::RequestId)
                            .from(space_agent_approval::Entity)
                            .to_owned(),
                    ),
                ),
        )
        .to_owned()
}

fn held_tasks_subquery(
    tenant_id: Uuid,
    agent_id: Uuid,
    sign_in_id: Uuid,
    session_key: &str,
) -> SelectStatement {
    Query::select()
        .column((space_task::Entity, space_task::Column::Id))
        .from(space_task::Entity)
        .inner_join(
            space::Entity,
            Expr::col((space_task::Entity, space_task::Column::SpaceId))
                .equals((space::Entity, space::Column::Id)),
        )
        .and_where(Expr::col((space::Entity, space::Column::TenantId)).eq(tenant_id))
        .and_where(Expr::col((space_task::Entity, space_task::Column::Holder)).eq(agent_id))
        .and_where(
            Expr::col((space_task::Entity, space_task::Column::HoldingSignInId)).eq(sign_in_id),
        )
        .and_where(
            Expr::col((space_task::Entity, space_task::Column::HoldingSessionKey)).eq(session_key),
        )
        .to_owned()
}
