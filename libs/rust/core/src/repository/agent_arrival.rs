use std::collections::BTreeSet;

use sea_orm::prelude::{DateTimeWithTimeZone, Json};
use sea_orm::sea_query::{Expr, LockType, OnConflict};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    IntoActiveModel, QueryFilter, QueryOrder, QuerySelect, QueryTrait, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::insert_batched;
use crate::entity::agent_arrival::{ActiveModel, Column, Entity, Model};
use crate::entity::{agent_arrival_ack, agent_arrival_counter, space_person_request as request};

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
        insert_batched::<Entity, _>(self.connection, models).await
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

    pub async fn open_ack(
        &self,
        key: AckSessionKey<'_>,
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        if !self.has_ack(key).await? {
            let floor = self.max_seq(key.tenant_id).await?;
            self.insert_ack_if_absent(key, (floor, floor), now).await?;
        }
        Ok(())
    }

    pub async fn has_ack(&self, key: AckSessionKey<'_>) -> Result<bool, DbErr> {
        let row = agent_arrival_ack::Entity::find()
            .filter(agent_arrival_ack::Column::TenantId.eq(key.tenant_id))
            .filter(agent_arrival_ack::Column::AgentId.eq(key.agent_id))
            .filter(agent_arrival_ack::Column::SignInId.eq(key.sign_in_id))
            .filter(agent_arrival_ack::Column::SessionKey.eq(key.session_key))
            .one(self.connection)
            .await?;
        Ok(row.is_some())
    }

    /// Return and decline rows the agent isn't known to have been told of, oldest first.
    pub async fn unnamed_sent_back(
        &self,
        tenant_id: Uuid,
        agent_id: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(sent_back_scope(tenant_id, agent_id))
            .filter(Column::Acknowledged.eq(false))
            .order_by_asc(Column::Seq)
            .all(self.connection)
            .await
    }

    /// Flags those of `ids` that are the agent's own returns and declines, ignoring the others.
    pub async fn mark_sent_back_named(
        &self,
        tenant_id: Uuid,
        agent_id: Uuid,
        ids: &[Uuid],
    ) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        // Delivery never acknowledges agent-route rows, so the flag is free to record the telling.
        let rows = self
            .lock_rows(
                sent_back_scope(tenant_id, agent_id)
                    .add(Column::Route.eq("agent"))
                    .add(Column::Acknowledged.eq(false))
                    .add(Column::Id.is_in(ids.iter().copied())),
            )
            .await?;
        if !rows.is_empty() {
            // Only the locked rows: one already flagged, outside the `seq` order, could deadlock.
            Entity::update_many()
                .col_expr(Column::Acknowledged, Expr::value(true))
                .filter(Column::Id.is_in(rows.iter().map(|row| row.id)))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn resolve_seen(
        &self,
        key: AckSessionKey<'_>,
        person_id: Uuid,
        id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id)
            .filter(Column::TenantId.eq(key.tenant_id))
            .filter(
                Condition::any()
                    .add(session_scope(key))
                    .add(audience_scope(key.agent_id, person_id)),
            )
            .one(self.connection)
            .await
    }

    pub async fn lock_delivery_rows(
        &self,
        key: AckSessionKey<'_>,
        (seen_seq, upper_seq): (i64, i64),
    ) -> Result<Vec<Model>, DbErr> {
        self.lock_rows(
            Condition::all()
                .add(
                    Condition::any()
                        .add(session_scope(key).add(Column::Seq.gt(seen_seq)))
                        .add(pending_archive_scope(key)),
                )
                .add(Column::Acknowledged.eq(false))
                .add(Column::Seq.lte(upper_seq)),
        )
        .await
    }

    pub async fn is_pending_archive(
        &self,
        key: AckSessionKey<'_>,
        id: Uuid,
    ) -> Result<bool, DbErr> {
        Ok(Entity::find_by_id(id)
            .filter(pending_archive_scope(key))
            .filter(Column::Acknowledged.eq(false))
            .one(self.connection)
            .await?
            .is_some())
    }

    pub async fn audience_rows(
        &self,
        key: AckSessionKey<'_>,
        person_id: Uuid,
        (seen_seq, upper_seq): (i64, i64),
        request_floor_seq: i64,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(key.tenant_id))
            .filter(Column::Seq.gt(seen_seq))
            .filter(Column::Seq.lte(upper_seq))
            .filter(
                Condition::any()
                    .add(
                        Condition::all()
                            .add(Column::Route.eq("agent"))
                            .add(Column::AgentId.eq(key.agent_id))
                            .add(archive_answers(key).not())
                            .add(
                                Condition::any()
                                    .add(Column::Kind.ne("cancellation"))
                                    .add(Column::SourceId.is_null()),
                            )
                            .add(Column::Kind.ne("link_reported")),
                    )
                    .add(
                        Condition::all()
                            .add(Column::Route.eq("person"))
                            .add(Column::PersonId.eq(person_id))
                            .add(Column::Seq.gt(request_floor_seq)),
                    ),
            )
            .order_by_asc(Column::Seq)
            .all(self.connection)
            .await
    }

    pub async fn acknowledge_upto(
        &self,
        key: AckSessionKey<'_>,
        bounds: (i64, i64),
        skip_suggestions: bool,
    ) -> Result<(), DbErr> {
        let rows = self.lock_delivery_rows(key, bounds).await?;
        let ids: Vec<_> = rows
            .iter()
            .filter(|row| !skip_suggestions || row.kind != "suggestion")
            .map(|row| row.id)
            .collect();
        self.acknowledge_ids(key, &ids).await
    }

    pub async fn acknowledge_ids(&self, key: AckSessionKey<'_>, ids: &[Uuid]) -> Result<(), DbErr> {
        if !ids.is_empty() {
            // Archive notices are untargeted until the session that receives them.
            Entity::update_many()
                .col_expr(Column::Acknowledged, Expr::value(true))
                .col_expr(Column::Route, Expr::value("session"))
                .col_expr(Column::TargetSignInId, Expr::value(key.sign_in_id))
                .col_expr(Column::TargetSessionKey, Expr::value(key.session_key))
                .filter(
                    Condition::any()
                        .add(session_scope(key))
                        .add(pending_archive_scope(key)),
                )
                .filter(Column::Id.is_in(ids.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn lock_movable(
        &self,
        scopes: &[(Uuid, Uuid, Uuid, Uuid, String)],
    ) -> Result<Vec<Model>, DbErr> {
        if scopes.is_empty() {
            return Ok(Vec::new());
        }
        let mut scope = Condition::any();
        for (tenant, agent, task, sign_in, session) in scopes {
            scope = scope.add(
                Condition::all()
                    .add(Column::TenantId.eq(*tenant))
                    .add(Column::AgentId.eq(*agent))
                    .add(
                        Condition::any()
                            .add(
                                Condition::all()
                                    .add(Column::Kind.ne("upstream_canceled"))
                                    .add(Column::TaskId.eq(*task)),
                            )
                            .add(
                                Condition::all()
                                    .add(Column::Kind.eq("upstream_canceled"))
                                    .add(Column::SourceId.eq(*task)),
                            ),
                    )
                    .add(Column::Route.is_in(["session", "task"]))
                    .add(
                        Condition::any()
                            .add(Column::Route.eq("task"))
                            .add(Column::TargetSignInId.ne(*sign_in))
                            .add(Column::TargetSessionKey.ne(session.clone())),
                    ),
            );
        }
        self.lock_rows(
            Condition::all()
                .add(scope)
                .add(Column::Acknowledged.eq(false)),
        )
        .await
    }

    async fn lock_rows(&self, scope: Condition) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find().filter(scope).order_by_asc(Column::Seq);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        query.all(self.connection).await
    }

    pub async fn move_rows(
        &self,
        row: &Model,
        seq: i64,
        target: (Uuid, &str),
    ) -> Result<(), DbErr> {
        // A moved row takes a fresh id: its old id must not acknowledge unseen rows after a bounce.
        Entity::update_many()
            .col_expr(Column::Id, Expr::value(Uuid::now_v7()))
            .col_expr(Column::Route, Expr::value("session"))
            .col_expr(Column::TargetSignInId, Expr::value(target.0))
            .col_expr(Column::TargetSessionKey, Expr::value(target.1))
            .col_expr(Column::Seq, Expr::value(seq))
            .filter(Column::Id.eq(row.id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    /// Raises the request floor, never lowering it, and, given `named`, replaces the arrivals
    /// the Session's last start named.
    pub async fn advance_request_floor(
        &self,
        ack: agent_arrival_ack::Model,
        (floor_seq, named): (i64, Option<&[Uuid]>),
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        let floor = (floor_seq > ack.request_floor_seq).then_some(floor_seq);
        let named = named
            .map(start_named_value)
            .filter(|named| *named != ack.start_named);
        if floor.is_none() && named.is_none() {
            return Ok(());
        }
        let mut active = ack.into_active_model();
        if let Some(floor) = floor {
            active.request_floor_seq = Set(floor);
        }
        if let Some(named) = named {
            active.start_named = Set(named);
        }
        active.updated_at = Set(now);
        active.update(self.connection).await?;
        Ok(())
    }

    /// Drops the list the Session's last start named, unless a later start has replaced `told`.
    pub async fn clear_start_named(
        &self,
        ack: agent_arrival_ack::Model,
        told: &[Uuid],
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        if ack.start_named.is_none() || ack.start_named != start_named_value(told) {
            return Ok(());
        }
        let mut active = ack.into_active_model();
        active.start_named = Set(None);
        active.updated_at = Set(now);
        active.update(self.connection).await?;
        Ok(())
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

    /// Saves what a Session was told of others' work: the space read and when it began, and the
    /// Session's last call. The call never moves back, nor the read's time within one space.
    pub async fn save_news(
        &self,
        ack: agent_arrival_ack::Model,
        read: Option<(Uuid, DateTimeWithTimeZone)>,
        called: Option<DateTimeWithTimeZone>,
    ) -> Result<(), DbErr> {
        let Some(changed) = read.map(|(_, at)| at).max(called) else {
            return Ok(());
        };
        let (space, marked) = (ack.news_space_id, ack.news_read_at);
        let (last_called, saved) = (ack.called_at, ack.updated_at);
        let mut active = ack.into_active_model();
        if let Some((space_id, at)) = read {
            let same = space == Some(space_id);
            active.news_space_id = Set(Some(space_id));
            active.news_read_at = Set(if same { at.max(marked) } else { at });
        }
        if let Some(at) = called {
            active.called_at = Set(at.max(last_called));
        }
        active.updated_at = Set(changed.max(saved));
        active.update(self.connection).await?;
        Ok(())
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
        let scope = Condition::all()
            .add(Column::TenantId.eq(tenant_id))
            .add(scope);
        self.lock_matching(scope).await
    }

    pub async fn clear_or_delete_for_task(
        &self,
        tenant_id: Uuid,
        task_id: Uuid,
    ) -> Result<(), DbErr> {
        let scope = Condition::all()
            .add(Column::TenantId.eq(tenant_id))
            .add(Column::TaskId.eq(task_id));
        self.lock_matching(scope).await?;
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::TaskId.eq(task_id))
            .filter(
                Condition::any()
                    .add(Column::RequestId.is_null())
                    .add(Column::Route.eq("task")),
            )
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
        let scope = Condition::all()
            .add(Column::TenantId.eq(tenant_id))
            .add(Column::RequestId.is_in(ids.clone()));
        self.lock_matching(scope).await?;
        for chunk in ids.chunks(500) {
            Entity::delete_many()
                .filter(Column::TenantId.eq(tenant_id))
                .filter(Column::RequestId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    async fn lock_matching(&self, scope: Condition) -> Result<(), DbErr> {
        if self.connection.get_database_backend() != DbBackend::Postgres {
            return Ok(());
        }
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(scope)
            .order_by_asc(Column::Seq)
            .lock(LockType::Update)
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_unacknowledged_link_reports(
        &self,
        tenant_id: Uuid,
        agent_id: Uuid,
        file_id: Uuid,
        actor_person_id: Option<Uuid>,
    ) -> Result<(), DbErr> {
        let mut scope = Condition::all()
            .add(Column::TenantId.eq(tenant_id))
            .add(Column::AgentId.eq(agent_id))
            .add(Column::Route.eq("agent"))
            .add(Column::Kind.eq("link_reported"))
            .add(Column::SourceId.is_not_null())
            .add(Column::SourceId.eq(file_id))
            .add(Column::Acknowledged.eq(false));
        if let Some(person_id) = actor_person_id {
            scope = scope.add(Column::ActorPersonId.eq(person_id));
        }
        self.lock_matching(scope.clone()).await?;
        Entity::delete_many()
            .filter(scope)
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_for_space(&self, tenant: Uuid, id: Uuid) -> Result<(), DbErr> {
        let scope = Condition::all()
            .add(Column::TenantId.eq(tenant))
            .add(Column::SpaceId.eq(id));
        // Delivery can lock the same arrivals and always takes them in sequence order.
        self.lock_matching(scope.clone()).await?;
        Entity::delete_many()
            .filter(scope)
            .exec(self.connection)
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

    pub async fn lock_ack(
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
            news_space_id: Set(None),
            news_read_at: Set(now),
            called_at: Set(now),
            start_named: Set(None),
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

// An empty list is stored as NULL, so that later answers find nothing to confirm.
fn start_named_value(ids: &[Uuid]) -> Option<Json> {
    (!ids.is_empty()).then(|| ids.iter().map(Uuid::to_string).collect())
}

fn session_scope(key: AckSessionKey<'_>) -> Condition {
    Condition::all()
        .add(Column::TenantId.eq(key.tenant_id))
        .add(Column::AgentId.eq(key.agent_id))
        .add(Column::Route.eq("session"))
        .add(Column::TargetSignInId.eq(key.sign_in_id))
        .add(Column::TargetSessionKey.eq(key.session_key))
}

fn pending_archive_scope(key: AckSessionKey<'_>) -> Condition {
    Condition::all()
        .add(Column::TenantId.eq(key.tenant_id))
        .add(Column::AgentId.eq(key.agent_id))
        .add(Column::Route.eq("agent"))
        .add(
            Condition::any()
                .add(
                    Condition::all()
                        .add(Column::Kind.eq("cancellation"))
                        .add(Column::SourceId.is_not_null()),
                )
                .add(
                    Condition::all()
                        .add(Column::Kind.eq("link_reported"))
                        .add(Column::SourceId.is_not_null()),
                )
                .add(archive_answers(key)),
        )
}

fn archive_answers(key: AckSessionKey<'_>) -> Condition {
    use sea_orm::ExprTrait;

    let requests = request::Entity::find()
        .select_only()
        .column(request::Column::Id)
        .filter(
            Expr::col((request::Entity, request::Column::Id))
                .eq(Expr::col((Entity, Column::RequestId))),
        )
        .filter(request::Column::TenantId.eq(key.tenant_id))
        .filter(request::Column::RequesterAgentId.eq(key.agent_id))
        .filter(request::Column::Operation.eq("archive_space"))
        .filter(request::Column::ResolutionDecision.eq("approve_request"));
    Condition::all()
        .add(Column::Kind.eq("answer"))
        .add(Expr::exists(requests.into_query()))
}

fn sent_back_scope(tenant_id: Uuid, agent_id: Uuid) -> Condition {
    Condition::all()
        .add(Column::TenantId.eq(tenant_id))
        .add(Column::AgentId.eq(agent_id))
        .add(Column::Kind.is_in(["return", "decline"]))
}

fn audience_scope(agent: Uuid, person: Uuid) -> Condition {
    Condition::any()
        .add(
            Condition::all()
                .add(Column::Route.eq("agent"))
                .add(Column::AgentId.eq(agent)),
        )
        .add(
            Condition::all()
                .add(Column::Route.eq("person"))
                .add(Column::PersonId.eq(person)),
        )
}
