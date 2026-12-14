use std::collections::HashMap;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, CaseStatement, Expr, ExprTrait, Func, LikeExpr, LockType, Order, Query, WindowStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    JoinType, QueryFilter, QueryOrder, QuerySelect, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::member::{readable_spaces_subquery, reader_active_spaces};
use crate::domain::id::decode_task_id;
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::space;
use crate::entity::space_task::{ActiveModel, Column, Entity, Model, Relation};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceTaskAfter {
    pub last_activity_at: i64,
    pub id: Uuid,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceTaskQuery<'a> {
    pub tenant_id: &'a str,
    pub person_id: &'a str,
    pub agent_id: Option<Uuid>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskAfter {
    pub last_activity_at: i64,
    pub number: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskRepository<'a, C> {
    pub connection: &'a C,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskListFilter<'a> {
    pub person_id: Option<&'a str>,
    pub agent: Option<&'a str>,
    pub state: Option<&'a str>,
    pub own_open: bool,
    pub keyword: Option<&'a str>,
}

impl TaskListFilter<'_> {
    fn condition(&self, backend: DbBackend) -> Condition {
        let mut condition = Condition::all();
        if let Some(person_id) = self.person_id {
            condition = condition.add(Column::PersonId.eq(stored_id(person_id)));
        }
        if let Some(agent) = self.agent {
            condition = match stored_id(agent) {
                Some(id) => condition.add(Column::AgentId.eq(id)),
                None => condition.add(Expr::val(false)),
            };
        }
        if let Some(state) = self.state {
            condition = condition.add(Column::State.eq(state));
        }
        if self.own_open {
            condition = condition.add(Column::State.is_in(["working", "waiting"]));
        }
        if let Some(keyword) = self.keyword {
            condition = condition.add(keyword_match(backend, keyword));
        }
        condition
    }
}

impl<C: ConnectionTrait> TaskRepository<'_, C> {
    pub async fn count_by_spaces(&self, spaces: &[Uuid]) -> Result<HashMap<Uuid, u64>, DbErr> {
        super::count_by_space(
            self.connection,
            Entity::find(),
            Column::SpaceId,
            Column::Id,
            spaces,
        )
        .await
    }

    pub async fn open_for_agents(
        &self,
        agents: &[Uuid],
        spaces: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if agents.is_empty() || spaces.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(
                Condition::any()
                    .add(Column::AgentId.is_in(agents.iter().copied()))
                    .add(Column::Holder.is_in(agents.iter().copied())),
            )
            .filter(Column::State.is_in(["planned", "working", "waiting"]))
            .order_by_asc(Column::SpaceId)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn ended_for_agents(
        &self,
        agents: &[Uuid],
        spaces: &[Uuid],
    ) -> Result<Vec<(Uuid, String, DateTimeWithTimeZone)>, DbErr> {
        if agents.is_empty() || spaces.is_empty() {
            return Ok(Vec::new());
        }
        let ranked = Query::select()
            .column(Column::Id)
            .expr_window_as(
                Func::cust(Alias::new("row_number")),
                WindowStatement::partition_by(Column::AgentId)
                    .order_by(Column::EndedAt, Order::Desc)
                    .order_by(Column::Id, Order::Desc)
                    .take(),
                Alias::new("position"),
            )
            .from(Entity)
            .and_where(Expr::col(Column::SpaceId).is_in(spaces.iter().copied()))
            .and_where(Expr::col(Column::AgentId).is_in(agents.iter().copied()))
            .and_where(Expr::col(Column::EndedAt).is_not_null())
            .to_owned();
        let latest = Query::select()
            .column(Column::Id)
            .from_subquery(ranked, Alias::new("ranked"))
            .and_where(Expr::col(Alias::new("position")).eq(1))
            .to_owned();
        Entity::find()
            .select_only()
            .columns([Column::AgentId, Column::State, Column::EndedAt])
            .filter(Column::Id.in_subquery(latest))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn lock_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut query = Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await?;
        Ok(())
    }

    pub async fn by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        Entity::find_by_id(id).one(self.connection).await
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

    pub async fn by_random_ids(&self, space: &str, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(Column::RandomId.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn by_random_id(&self, task_id: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::RandomId.eq(decode_task_id(task_id)))
            .one(self.connection)
            .await
    }

    pub async fn by_number(&self, space_id: &str, number: i64) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space_id)))
            .filter(Column::Number.eq(number))
            .one(self.connection)
            .await
    }

    pub async fn list_namespace(
        &self,
        query: &NamespaceTaskQuery<'_>,
        after: Option<&NamespaceTaskAfter>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(stored_id(query.tenant_id)))
            .filter(
                Column::SpaceId
                    .in_subquery(readable_spaces_subquery(query.person_id, query.agent_id)),
            )
            .filter(Column::PersonId.eq(stored_id(query.person_id)))
            .filter(Column::State.is_in(["working", "waiting"]));
        if let Some(after) = after {
            query = query.filter(
                Condition::any()
                    .add(Column::LastActivityAt.lt(stored_time(after.last_activity_at)?))
                    .add(
                        Condition::all()
                            .add(Column::LastActivityAt.eq(stored_time(after.last_activity_at)?))
                            .add(Column::Id.lt(after.id)),
                    ),
            );
        }
        query
            .order_by_desc(Column::LastActivityAt)
            .order_by_desc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn list(
        &self,
        space_id: &str,
        filter: &TaskListFilter<'_>,
        after: Option<&TaskAfter>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space_id)))
            .filter(filter.condition(self.connection.get_database_backend()));
        if let Some(after) = after {
            query = query.filter(
                Condition::any()
                    .add(Column::LastActivityAt.lt(stored_time(after.last_activity_at)?))
                    .add(
                        Condition::all()
                            .add(Column::LastActivityAt.eq(stored_time(after.last_activity_at)?))
                            .add(Column::Number.lt(after.number)),
                    ),
            );
        }
        query
            .order_by_desc(Column::LastActivityAt)
            .order_by_desc(Column::Number)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn lock_by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        let query = Entity::find_by_id(id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update_ids(&self, ids: &[Uuid], model: ActiveModel) -> Result<(), DbErr> {
        Entity::update_many()
            .set(model)
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn delete(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_by_id(id).exec(self.connection).await?;
        Ok(())
    }

    pub async fn visible_by_random_id(
        &self,
        tenant: Uuid,
        reader: Uuid,
        task_id: &str,
    ) -> Result<Option<(Model, space::Model)>, DbErr> {
        let Some(random_id) = decode_task_id(task_id) else {
            return Ok(None);
        };
        let row = visible_task_query(tenant, reader)
            .filter(Column::RandomId.eq(random_id))
            .one(self.connection)
            .await?;
        Ok(row.and_then(|(task, space)| space.map(|space| (task, space))))
    }

    pub async fn visible_by_key_number(
        &self,
        tenant: Uuid,
        reader: Uuid,
        number: i64,
    ) -> Result<Vec<(Model, space::Model)>, DbErr> {
        let rows = visible_task_query(tenant, reader)
            .filter(Column::Number.eq(number))
            .limit(2)
            .all(self.connection)
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(task, space)| space.map(|space| (task, space)))
            .collect())
    }

    pub async fn latest_live_for_agent(
        &self,
        tenant: Uuid,
        reader: Uuid,
        agent: Uuid,
    ) -> Result<Option<(Model, space::Model)>, DbErr> {
        let row = visible_task_query(tenant, reader)
            .filter(agent_task_condition(agent))
            .filter(Column::State.is_in(["working", "waiting"]))
            .order_by_desc(Column::LastActivityAt)
            .order_by_desc(Column::Id)
            .limit(1)
            .one(self.connection)
            .await?;
        Ok(row.and_then(|(task, space)| space.map(|space| (task, space))))
    }

    pub async fn latest_for_follow_up(
        &self,
        tenant: Uuid,
        reader: Uuid,
        agent: Uuid,
    ) -> Result<Option<(Model, space::Model)>, DbErr> {
        let live_rank = CaseStatement::new()
            .case(
                Expr::col((Entity, Column::State)).is_in(["working", "waiting"]),
                1,
            )
            .finally(0);
        let row = visible_task_query(tenant, reader)
            .filter(agent_task_condition(agent))
            .filter(Column::State.is_in(["working", "waiting", "done", "failed", "canceled"]))
            .order_by(
                Func::coalesce([
                    Expr::col((Entity, Column::EndedAt)),
                    Expr::col((Entity, Column::LastActivityAt)),
                ]),
                Order::Desc,
            )
            .order_by(Expr::expr(live_rank), Order::Desc)
            .order_by_desc(Column::Id)
            .limit(1)
            .one(self.connection)
            .await?;
        Ok(row.and_then(|(task, space)| space.map(|space| (task, space))))
    }
}

fn visible_task_query(tenant: Uuid, reader: Uuid) -> sea_orm::SelectTwo<Entity, space::Entity> {
    Entity::find()
        .find_also_related(space::Entity)
        .filter(space::Column::TenantId.eq(tenant))
        .filter(Column::SpaceId.in_subquery(reader_active_spaces(reader)))
}

fn agent_task_condition(agent: Uuid) -> Condition {
    Condition::any()
        .add(Column::Holder.eq(agent))
        .add(Column::AgentId.eq(agent))
}

fn keyword_match(backend: DbBackend, keyword: &str) -> Condition {
    let keyword = if backend == DbBackend::Postgres {
        keyword.to_ascii_lowercase()
    } else {
        keyword.to_owned()
    };
    let escaped = keyword
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let pattern = LikeExpr::new(format!("%{escaped}%")).escape('\\');
    let title = keyword_column(backend, Column::Title);
    let result = keyword_column(backend, Column::Result);
    Condition::any()
        .add(title.like(pattern.clone()))
        .add(result.like(pattern))
}

#[expect(
    clippy::disallowed_methods,
    reason = "sea-query has no expression-level collation builder"
)]
fn keyword_column(backend: DbBackend, column: Column) -> Expr {
    let column = Expr::col((Entity, column));
    if backend != DbBackend::Postgres {
        return column;
    }
    let folded = Func::cust(Alias::new("translate")).args([
        column,
        Expr::value("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        Expr::value("abcdefghijklmnopqrstuvwxyz"),
    ]);
    Expr::cust_with_expr("$1 COLLATE \"C\"", folded)
}
